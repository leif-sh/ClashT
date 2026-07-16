#[cfg(windows)]
mod platform {
    use std::ptr;

    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        Networking::WinInet::{
            InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
        },
        System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_SZ,
        },
    };

    use crate::{
        error::AppError,
        system_proxy::{WindowsProxyBackend, WindowsProxySnapshot},
    };

    const INTERNET_SETTINGS: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";

    pub(crate) struct RegistryProxyBackend {
        key_path: Vec<u16>,
    }

    impl RegistryProxyBackend {
        pub(crate) fn current_user() -> Self {
            Self {
                key_path: wide(INTERNET_SETTINGS),
            }
        }

        fn open(&self, access: u32) -> Result<RegistryKey, ()> {
            let mut key = ptr::null_mut();
            let status = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    self.key_path.as_ptr(),
                    0,
                    access,
                    &mut key,
                )
            };
            if status == ERROR_SUCCESS {
                Ok(RegistryKey(key))
            } else {
                Err(())
            }
        }
    }

    impl WindowsProxyBackend for RegistryProxyBackend {
        fn read(&self) -> Result<WindowsProxySnapshot, AppError> {
            let key = self
                .open(KEY_QUERY_VALUE)
                .map_err(|_| AppError::SystemProxyReadFailed)?;
            Ok(WindowsProxySnapshot {
                proxy_enable: read_dword(key.0, "ProxyEnable")
                    .map_err(|_| AppError::SystemProxyReadFailed)?
                    .unwrap_or(0)
                    != 0,
                proxy_server: read_string(key.0, "ProxyServer")
                    .map_err(|_| AppError::SystemProxyReadFailed)?,
                proxy_override: read_string(key.0, "ProxyOverride")
                    .map_err(|_| AppError::SystemProxyReadFailed)?,
                auto_config_url: read_string(key.0, "AutoConfigURL")
                    .map_err(|_| AppError::SystemProxyReadFailed)?,
                auto_detect: read_dword(key.0, "AutoDetect")
                    .map_err(|_| AppError::SystemProxyReadFailed)?
                    .map(|value| value != 0),
            })
        }

        fn write(&self, snapshot: &WindowsProxySnapshot) -> Result<(), AppError> {
            let key = self
                .open(KEY_SET_VALUE)
                .map_err(|_| AppError::SystemProxyWriteFailed)?;
            write_dword(key.0, "ProxyEnable", u32::from(snapshot.proxy_enable))?;
            write_optional_string(key.0, "ProxyServer", snapshot.proxy_server.as_deref())?;
            write_optional_string(key.0, "ProxyOverride", snapshot.proxy_override.as_deref())?;
            write_optional_string(key.0, "AutoConfigURL", snapshot.auto_config_url.as_deref())?;
            match snapshot.auto_detect {
                Some(value) => write_dword(key.0, "AutoDetect", u32::from(value))?,
                None => delete_value(key.0, "AutoDetect")?,
            }
            Ok(())
        }

        fn refresh(&self) -> Result<(), AppError> {
            for option in [INTERNET_OPTION_SETTINGS_CHANGED, INTERNET_OPTION_REFRESH] {
                let success =
                    unsafe { InternetSetOptionW(ptr::null_mut(), option, ptr::null_mut(), 0) };
                if success == 0 {
                    return Err(AppError::SystemProxyRefreshFailed);
                }
            }
            Ok(())
        }
    }

    struct RegistryKey(HKEY);
    impl Drop for RegistryKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn read_dword(key: HKEY, name: &str) -> Result<Option<u32>, ()> {
        let name = wide(name);
        let mut kind = 0;
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                ptr::null_mut(),
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS || kind != REG_DWORD || size != size_of::<u32>() as u32 {
            return Err(());
        }
        Ok(Some(value))
    }

    fn read_string(key: HKEY, name: &str) -> Result<Option<String>, ()> {
        let name = wide(name);
        let mut kind = 0;
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                ptr::null_mut(),
                &mut kind,
                ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS || kind != REG_SZ || !size.is_multiple_of(2) {
            return Err(());
        }
        let mut buffer = vec![0u16; size as usize / 2];
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                ptr::null_mut(),
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(());
        }
        if buffer.last() == Some(&0) {
            buffer.pop();
        }
        String::from_utf16(&buffer).map(Some).map_err(|_| ())
    }

    fn write_dword(key: HKEY, name: &str, value: u32) -> Result<(), AppError> {
        let name = wide(name);
        let status = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_DWORD,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(AppError::SystemProxyWriteFailed)
        }
    }

    fn write_optional_string(key: HKEY, name: &str, value: Option<&str>) -> Result<(), AppError> {
        let Some(value) = value else {
            return delete_value(key, name);
        };
        let name = wide(name);
        let value = wide(value);
        let status = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(AppError::SystemProxyWriteFailed)
        }
    }

    fn delete_value(key: HKEY, name: &str) -> Result<(), AppError> {
        let name = wide(name);
        let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(AppError::SystemProxyWriteFailed)
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    #[cfg(test)]
    mod tests {
        use std::ptr;

        use uuid::Uuid;
        use windows_sys::Win32::System::Registry::{
            RegCreateKeyExW, RegDeleteTreeW, KEY_ALL_ACCESS, REG_OPTION_NON_VOLATILE,
        };

        use crate::system_proxy::{WindowsProxyBackend, WindowsProxySnapshot};

        use super::{wide, RegistryKey, RegistryProxyBackend, HKEY_CURRENT_USER};

        struct TemporaryKey(Vec<u16>);

        impl Drop for TemporaryKey {
            fn drop(&mut self) {
                unsafe {
                    RegDeleteTreeW(HKEY_CURRENT_USER, self.0.as_ptr());
                }
            }
        }

        fn isolated_backend() -> (RegistryProxyBackend, TemporaryKey) {
            let path = wide(&format!("Software\\clashT\\Tests\\{}", Uuid::new_v4()));
            let mut key = ptr::null_mut();
            let mut disposition = 0;
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    ptr::null_mut(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_ALL_ACCESS,
                    ptr::null(),
                    &mut key,
                    &mut disposition,
                )
            };
            assert_eq!(status, 0);
            drop(RegistryKey(key));
            (
                RegistryProxyBackend {
                    key_path: path.clone(),
                },
                TemporaryKey(path),
            )
        }

        #[test]
        fn round_trips_snapshot_in_isolated_current_user_key() {
            let (backend, _key) = isolated_backend();
            let expected = WindowsProxySnapshot {
                proxy_enable: true,
                proxy_server: Some("127.0.0.1:7890".into()),
                proxy_override: Some("本地.example;<local>;127.*".into()),
                auto_config_url: Some("https://配置.example/proxy.pac".into()),
                auto_detect: Some(true),
            };

            backend.write(&expected).unwrap();
            assert_eq!(backend.read().unwrap(), expected);

            let cleared = WindowsProxySnapshot::default();
            backend.write(&cleared).unwrap();
            assert_eq!(backend.read().unwrap(), cleared);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use crate::{
        error::AppError,
        system_proxy::{WindowsProxyBackend, WindowsProxySnapshot},
    };
    pub(crate) struct RegistryProxyBackend;
    impl RegistryProxyBackend {
        pub(crate) fn current_user() -> Self {
            Self
        }
    }
    impl WindowsProxyBackend for RegistryProxyBackend {
        fn read(&self) -> Result<WindowsProxySnapshot, AppError> {
            Err(AppError::SystemProxyReadFailed)
        }
        fn write(&self, _: &WindowsProxySnapshot) -> Result<(), AppError> {
            Err(AppError::SystemProxyWriteFailed)
        }
        fn refresh(&self) -> Result<(), AppError> {
            Err(AppError::SystemProxyRefreshFailed)
        }
    }
}

pub(crate) use platform::RegistryProxyBackend;
