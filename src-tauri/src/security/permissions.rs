use std::path::Path;

use crate::error::AppError;

#[cfg(target_os = "windows")]
pub(crate) fn restrict_sensitive_file(path: &Path) -> Result<(), AppError> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let identity_output = Command::new("whoami.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| AppError::SensitiveFilePermissions)?;
    if !identity_output.status.success() {
        return Err(AppError::SensitiveFilePermissions);
    }
    let identity = String::from_utf8(identity_output.stdout)
        .map_err(|_| AppError::SensitiveFilePermissions)?
        .trim()
        .to_owned();
    if identity.is_empty() {
        return Err(AppError::SensitiveFilePermissions);
    }

    let status = Command::new("icacls.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .arg(path)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{identity}:(F)"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| AppError::SensitiveFilePermissions)?;

    status
        .success()
        .then_some(())
        .ok_or(AppError::SensitiveFilePermissions)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn restrict_sensitive_file(_path: &Path) -> Result<(), AppError> {
    Ok(())
}
