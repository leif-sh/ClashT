use serde::Serialize;

use crate::error::AppError;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct UrlSchemeStatus {
    pub clasht_owned: bool,
    pub clash_owner: &'static str,
}

#[cfg(windows)]
mod platform {
    use std::{path::Path, ptr};

    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW,
            RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE,
            REG_OPTION_NON_VOLATILE, REG_SZ,
        },
    };

    use super::{AppError, UrlSchemeStatus};

    const CLASSES: &str = "Software\\Classes";

    pub(crate) fn ensure_clasht_scheme(executable: &Path) -> Result<(), AppError> {
        match owner("clasht", executable)? {
            Owner::Other => Err(AppError::UrlSchemeConflict),
            Owner::Missing | Owner::Ours => register("clasht", executable),
        }
    }

    pub(crate) fn status(executable: &Path) -> Result<UrlSchemeStatus, AppError> {
        Ok(UrlSchemeStatus {
            clasht_owned: owner("clasht", executable)? == Owner::Ours,
            clash_owner: match owner("clash", executable)? {
                Owner::Ours => "clasht",
                Owner::Other => "other",
                Owner::Missing => "unregistered",
            },
        })
    }

    pub(crate) fn set_clash(
        executable: &Path,
        enabled: bool,
        confirmed: bool,
    ) -> Result<(), AppError> {
        let current = owner("clash", executable)?;
        if enabled {
            if current == Owner::Other && !confirmed {
                return Err(AppError::UrlSchemeConflict);
            }
            register("clash", executable)
        } else if current == Owner::Ours {
            delete("clash")
        } else {
            Ok(())
        }
    }

    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Owner {
        Missing,
        Ours,
        Other,
    }

    fn owner(scheme: &str, executable: &Path) -> Result<Owner, AppError> {
        let root = format!("{CLASSES}\\{scheme}");
        if !key_exists(&root)? {
            return Ok(Owner::Missing);
        }
        let command = read_default(&format!("{root}\\shell\\open\\command"))?;
        Ok(if command.as_deref() == Some(&command_value(executable)) {
            Owner::Ours
        } else {
            Owner::Other
        })
    }

    fn key_exists(path: &str) -> Result<bool, AppError> {
        let path = wide(path);
        let mut key = ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut key,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(AppError::UrlSchemeRegistrationFailed);
        }
        drop(RegistryKey(key));
        Ok(true)
    }

    fn register(scheme: &str, executable: &Path) -> Result<(), AppError> {
        let root = format!("{CLASSES}\\{scheme}");
        write_default(&root, &format!("URL:clashT {scheme} Protocol"))?;
        write_value(&root, "URL Protocol", "")?;
        write_default(
            &format!("{root}\\shell\\open\\command"),
            &command_value(executable),
        )
    }

    fn delete(scheme: &str) -> Result<(), AppError> {
        let path = wide(&format!("{CLASSES}\\{scheme}"));
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(AppError::UrlSchemeRegistrationFailed)
        }
    }

    fn command_value(executable: &Path) -> String {
        format!("\"{}\" \"%1\"", executable.display())
    }

    fn read_default(path: &str) -> Result<Option<String>, AppError> {
        let path = wide(path);
        let mut key = ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut key,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(AppError::UrlSchemeRegistrationFailed);
        }
        let key = RegistryKey(key);
        read_string(key.0, None)
    }

    fn write_default(path: &str, value: &str) -> Result<(), AppError> {
        write_value(path, "", value)
    }

    fn write_value(path: &str, name: &str, value: &str) -> Result<(), AppError> {
        let path = wide(path);
        let mut key = ptr::null_mut();
        let mut disposition = 0;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                ptr::null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                ptr::null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AppError::UrlSchemeRegistrationFailed);
        }
        let key = RegistryKey(key);
        let name = wide(name);
        let value = wide(value);
        let status = unsafe {
            RegSetValueExW(
                key.0,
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
            Err(AppError::UrlSchemeRegistrationFailed)
        }
    }

    fn read_string(key: HKEY, name: Option<&str>) -> Result<Option<String>, AppError> {
        let name = name.map(wide);
        let name_ptr = name.as_ref().map_or(ptr::null(), |value| value.as_ptr());
        let mut kind = 0;
        let mut size = 0;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name_ptr,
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
            return Err(AppError::UrlSchemeRegistrationFailed);
        }
        let mut buffer = vec![0u16; size as usize / 2];
        let status = unsafe {
            RegQueryValueExW(
                key,
                name_ptr,
                ptr::null_mut(),
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AppError::UrlSchemeRegistrationFailed);
        }
        if buffer.last() == Some(&0) {
            buffer.pop();
        }
        String::from_utf16(&buffer)
            .map(Some)
            .map_err(|_| AppError::UrlSchemeRegistrationFailed)
    }

    struct RegistryKey(HKEY);

    impl Drop for RegistryKey {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }
}

#[cfg(windows)]
pub(crate) use platform::{
    ensure_clasht_scheme, set_clash as set_clash_scheme, status as url_scheme_status,
};

#[cfg(not(windows))]
pub(crate) fn ensure_clasht_scheme(_: &std::path::Path) -> Result<(), AppError> {
    Ok(())
}
#[cfg(not(windows))]
pub(crate) fn url_scheme_status(_: &std::path::Path) -> Result<UrlSchemeStatus, AppError> {
    Ok(UrlSchemeStatus {
        clasht_owned: false,
        clash_owner: "unavailable",
    })
}
#[cfg(not(windows))]
pub(crate) fn set_clash_scheme(_: &std::path::Path, _: bool, _: bool) -> Result<(), AppError> {
    Err(AppError::UrlSchemeRegistrationFailed)
}
