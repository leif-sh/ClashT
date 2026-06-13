use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::error::AppError;

const SECRET_BYTES: usize = 32;

#[derive(Debug)]
pub struct ControllerSecret {
    value: String,
}

impl ControllerSecret {
    pub fn load_or_create(path: PathBuf) -> Result<Self, AppError> {
        let value = match fs::read_to_string(&path) {
            Ok(value) if is_valid_secret(value.trim()) => value.trim().to_owned(),
            Ok(_) => {
                backup_invalid_secret(&path)?;
                create_secret(&path)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => create_secret(&path)?,
            Err(error) => return Err(error.into()),
        };
        restrict_permissions(&path)?;

        Ok(Self { value })
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

fn create_secret(path: &Path) -> Result<String, AppError> {
    let mut bytes = [0_u8; SECRET_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| AppError::SecretGeneration)?;
    let value = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();

    let parent = path
        .parent()
        .ok_or_else(|| AppError::PathUnavailable(path.display().to_string()))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("secret.tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(value.as_bytes())?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    restrict_permissions(path)?;
    Ok(value)
}

fn is_valid_secret(value: &str) -> bool {
    value.len() == SECRET_BYTES * 2 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn backup_invalid_secret(path: &Path) -> Result<(), AppError> {
    let backup = path.with_extension("secret.invalid");
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    fs::rename(path, backup)?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn restrict_permissions(path: &Path) -> Result<(), AppError> {
    use std::process::{Command, Stdio};

    let identity_output = Command::new("whoami.exe")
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
        .arg(path)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{identity}:(F)"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| AppError::SensitiveFilePermissions)?;

    if status.success() {
        Ok(())
    } else {
        Err(AppError::SensitiveFilePermissions)
    }
}

#[cfg(not(target_os = "windows"))]
fn restrict_permissions(_path: &Path) -> Result<(), AppError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ControllerSecret;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn secret_path() -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!(
                "clashz-secret-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .join("controller.secret")
    }

    #[test]
    fn creates_and_reuses_a_random_secret() {
        let path = secret_path();
        let first = ControllerSecret::load_or_create(path.clone()).unwrap();
        let second = ControllerSecret::load_or_create(path.clone()).unwrap();

        assert_eq!(first.value().len(), 64);
        assert_eq!(first.value(), second.value());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn replaces_and_backs_up_an_invalid_secret() {
        let path = secret_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "weak").unwrap();

        let secret = ControllerSecret::load_or_create(path.clone()).unwrap();

        assert_eq!(secret.value().len(), 64);
        assert!(path.with_extension("secret.invalid").is_file());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
