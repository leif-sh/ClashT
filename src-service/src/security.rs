use thiserror::Error;

use clasht_tun_protocol::PIPE_NAME;

pub const PIPE_REJECT_REMOTE_CLIENTS_FLAG: u32 = 0x0000_0008;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum SecurityError {
    #[error("user SID is not a canonical numeric SID")]
    InvalidUserSid,
    #[error("Windows security operation failed with code {0}")]
    Windows(u32),
}

pub fn validate_user_sid(user_sid: &str) -> Result<(), SecurityError> {
    let segments: Vec<_> = user_sid.split('-').collect();
    if segments.len() < 4
        || segments[0] != "S"
        || segments[1] != "1"
        || segments[2..]
            .iter()
            .any(|segment| segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(SecurityError::InvalidUserSid);
    }
    Ok(())
}

pub fn pipe_sddl(user_sid: &str) -> Result<String, SecurityError> {
    validate_user_sid(user_sid)?;
    Ok(format!(
        "D:P(D;;GA;;;AN)(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{user_sid})"
    ))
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
    use super::{pipe_sddl, validate_user_sid, PIPE_REJECT_REMOTE_CLIENTS_FLAG};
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
    fn sid_validation_rejects_sddl_injection_and_non_numeric_segments() {
        assert!(validate_user_sid("S-1-5-21-100-200-300-1001").is_ok());
        assert!(validate_user_sid("S-1-5-21-100)(A;;GA;;;WD").is_err());
        assert!(validate_user_sid("S-1-five-21").is_err());
        assert!(validate_user_sid("S-1-5").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn secure_server_pipe_can_be_created_for_builtin_users() {
        let handle = super::create_server_pipe("S-1-5-32-545").unwrap();
        drop(handle);
    }
}
