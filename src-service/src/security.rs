use thiserror::Error;

use clasht_tun_protocol::PIPE_NAME;

pub const PIPE_REJECT_REMOTE_CLIENTS_FLAG: u32 = 0x0000_0008;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum SecurityError {
    #[error("user SID is not a canonical numeric SID")]
    InvalidUserSid,
    #[error("service SID is not a canonical clashT service SID")]
    InvalidServiceSid,
    #[error("Windows security operation failed with code {0}")]
    Windows(u32),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceDataSddl {
    pub root_directory: String,
    pub private_directory: String,
    pub identity_file: String,
    pub secret_file: String,
}

pub fn validate_user_sid(user_sid: &str) -> Result<(), SecurityError> {
    let segments: Vec<_> = user_sid.split('-').collect();
    if segments.len() < 4
        || segments[0] != "S"
        || segments[1] != "1"
        || segments[2..].iter().any(|segment| {
            segment.is_empty()
                || (segment.len() > 1 && segment.starts_with('0'))
                || segment.parse::<u32>().is_err()
        })
    {
        return Err(SecurityError::InvalidUserSid);
    }
    Ok(())
}

pub fn validate_registered_user_sid(user_sid: &str) -> Result<(), SecurityError> {
    validate_user_sid(user_sid)?;
    let segments: Vec<_> = user_sid.split('-').collect();
    let is_local_or_domain_account = segments.len() == 8 && segments[0..4] == ["S", "1", "5", "21"];
    let is_cloud_account = segments.len() == 8 && segments[0..4] == ["S", "1", "12", "1"];
    if !is_local_or_domain_account && !is_cloud_account {
        return Err(SecurityError::InvalidUserSid);
    }
    Ok(())
}

pub fn validate_service_sid(service_sid: &str) -> Result<(), SecurityError> {
    validate_user_sid(service_sid).map_err(|_| SecurityError::InvalidServiceSid)?;
    let segments: Vec<_> = service_sid.split('-').collect();
    if segments.len() != 9 || segments[0..4] != ["S", "1", "5", "80"] {
        return Err(SecurityError::InvalidServiceSid);
    }
    Ok(())
}

pub fn pipe_sddl(user_sid: &str) -> Result<String, SecurityError> {
    validate_registered_user_sid(user_sid)?;
    Ok(format!(
        "D:P(D;;GA;;;AN)(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{user_sid})"
    ))
}

pub fn service_data_sddl(
    user_sid: &str,
    service_sid: &str,
) -> Result<ServiceDataSddl, SecurityError> {
    validate_registered_user_sid(user_sid)?;
    validate_service_sid(service_sid)?;
    let trusted_full_control =
        format!("(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{service_sid})");
    let private_file_control = format!("(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;{service_sid})");
    Ok(ServiceDataSddl {
        root_directory: format!("D:P{trusted_full_control}(A;;GX;;;{user_sid})"),
        private_directory: format!("D:P{trusted_full_control}"),
        identity_file: format!("D:P{private_file_control}"),
        secret_file: format!("D:P{private_file_control}(A;;GR;;;{user_sid})"),
    })
}

#[cfg(windows)]
pub fn create_server_pipe(
    user_sid: &str,
) -> Result<std::os::windows::io::OwnedHandle, SecurityError> {
    use std::{
        mem::size_of,
        os::windows::io::{FromRawHandle, RawHandle},
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{GetLastError, INVALID_HANDLE_VALUE},
        Security::{Authorization, SECURITY_ATTRIBUTES},
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE,
            PIPE_WAIT,
        },
    };

    let sddl = pipe_sddl(user_sid)?;
    let sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
    let mut descriptor = ptr::null_mut();
    // Windows 分配的安全描述符只在创建句柄期间借用；无论后续创建成功与否都必须由 LocalFree 释放。
    let converted = unsafe {
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            Authorization::SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(SecurityError::Windows(unsafe { GetLastError() }));
    }
    let descriptor_guard = LocalDescriptor(descriptor);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor_guard.0,
        bInheritHandle: 0,
    };
    let pipe_name: Vec<u16> = PIPE_NAME.encode_utf16().chain(Some(0)).collect();
    let handle = unsafe {
        CreateNamedPipeW(
            pipe_name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64 * 1024,
            64 * 1024,
            5_000,
            &attributes,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(SecurityError::Windows(unsafe { GetLastError() }));
    }
    Ok(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle as RawHandle) })
}

#[cfg(windows)]
struct LocalDescriptor(*mut std::ffi::c_void);

#[cfg(windows)]
impl Drop for LocalDescriptor {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::LocalFree(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        pipe_sddl, service_data_sddl, validate_registered_user_sid, validate_service_sid,
        validate_user_sid, PIPE_REJECT_REMOTE_CLIENTS_FLAG,
    };
    use clasht_tun_protocol::PIPE_NAME;

    #[test]
    fn pipe_policy_is_local_only_and_uses_explicit_deny_entries() {
        let sddl = pipe_sddl("S-1-5-21-100-200-300-1001").unwrap();

        assert_eq!(PIPE_NAME, r"\\.\pipe\clashT.tun.v1");
        assert_eq!(PIPE_REJECT_REMOTE_CLIENTS_FLAG, 0x0000_0008);
        assert!(sddl.starts_with("D:P(D;;GA;;;AN)(D;;GA;;;NU)"));
        assert!(sddl.contains("(A;;GA;;;SY)"));
        assert!(sddl.contains("(A;;GA;;;BA)"));
        assert!(sddl.ends_with("(A;;GRGW;;;S-1-5-21-100-200-300-1001)"));
    }

    #[test]
    fn registered_identity_rejects_services_groups_and_well_known_principals() {
        for sid in [
            "S-1-1-0",
            "S-1-5-2",
            "S-1-5-7",
            "S-1-5-18",
            "S-1-5-19",
            "S-1-5-20",
            "S-1-5-32-545",
            "S-1-5-80-1-2-3-4-5",
        ] {
            assert!(validate_registered_user_sid(sid).is_err(), "{sid}");
        }
        assert!(validate_registered_user_sid("S-1-5-21-100-200-300-1001").is_ok());
        assert!(validate_registered_user_sid("S-1-12-1-100-200-300-400").is_ok());
    }

    #[test]
    fn service_data_policy_never_grants_the_registered_user_write_access() {
        let user_sid = "S-1-5-21-100-200-300-1001";
        let service_sid = "S-1-5-80-1-2-3-4-5";
        let policy = service_data_sddl(user_sid, service_sid).unwrap();

        assert_eq!(
            policy.root_directory,
            "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;S-1-5-80-1-2-3-4-5)(A;;GX;;;S-1-5-21-100-200-300-1001)"
        );
        assert!(!policy.private_directory.contains(user_sid));
        assert!(!policy.identity_file.contains(user_sid));
        assert!(policy
            .secret_file
            .ends_with("(A;;GR;;;S-1-5-21-100-200-300-1001)"));
        for descriptor in [
            &policy.root_directory,
            &policy.private_directory,
            &policy.identity_file,
            &policy.secret_file,
        ] {
            assert!(descriptor.starts_with("D:P"));
            assert!(!descriptor.contains(";;;WD)"));
            assert!(!descriptor.contains(";;;BU)"));
            assert!(!descriptor.contains(&format!("GW;;;{user_sid}")));
            assert!(descriptor.contains(&format!("FA;;;{service_sid}")));
        }
    }

    #[test]
    fn service_identity_accepts_only_the_fixed_service_sid_authority() {
        assert!(validate_service_sid("S-1-5-80-1-2-3-4-5").is_ok());
        for sid in [
            "S-1-5-18",
            "S-1-5-21-100-200-300-1001",
            "S-1-5-80-1-2-3-4",
            "S-1-5-80-1-2-3-4-five",
        ] {
            assert!(validate_service_sid(sid).is_err(), "{sid}");
        }
    }

    #[test]
    fn sid_validation_rejects_sddl_injection_and_non_numeric_segments() {
        assert!(validate_user_sid("S-1-5-21-100-200-300-1001").is_ok());
        assert!(validate_user_sid("S-1-5-21-100)(A;;GA;;;WD").is_err());
        assert!(validate_user_sid("S-1-five-21").is_err());
        assert!(validate_user_sid("S-1-5").is_err());
        assert!(validate_user_sid("S-1-5-21-0100-200-300-1001").is_err());
        assert!(validate_user_sid("S-1-5-21-4294967296-200-300-1001").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn secure_server_pipe_can_be_created_for_a_registered_account_sid() {
        let handle = super::create_server_pipe("S-1-5-21-100-200-300-1001").unwrap();
        drop(handle);
    }

    #[cfg(windows)]
    #[test]
    fn every_service_data_descriptor_is_accepted_by_windows() {
        use std::ptr;
        use windows_sys::Win32::{Foundation::LocalFree, Security::Authorization};

        let policy = service_data_sddl("S-1-5-21-100-200-300-1001", "S-1-5-80-1-2-3-4-5").unwrap();
        for descriptor in [
            policy.root_directory,
            policy.private_directory,
            policy.identity_file,
            policy.secret_file,
        ] {
            let descriptor: Vec<u16> = descriptor.encode_utf16().chain(Some(0)).collect();
            let mut converted = ptr::null_mut();
            let result = unsafe {
                Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    descriptor.as_ptr(),
                    Authorization::SDDL_REVISION_1,
                    &mut converted,
                    ptr::null_mut(),
                )
            };
            assert_ne!(result, 0);
            unsafe {
                LocalFree(converted);
            }
        }
    }
}
