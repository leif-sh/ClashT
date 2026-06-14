use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::error::AppError;

// 写入始终发生在目标文件同一目录，确保最终 rename 保持原子性；替换失败时恢复旧文件。
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::PathUnavailable(path.display().to_string()))?;
    fs::create_dir_all(parent)?;

    let temporary = append_suffix(path, ".tmp")?;
    let previous = append_suffix(path, ".previous")?;
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }

    if path.exists() {
        if previous.exists() {
            if let Err(error) = fs::remove_file(&previous) {
                let _ = fs::remove_file(&temporary);
                return Err(error.into());
            }
        }
        if let Err(error) = fs::rename(path, &previous) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
    }

    if let Err(error) = fs::rename(&temporary, path) {
        if previous.exists() {
            let _ = fs::rename(&previous, path);
        }
        return Err(error.into());
    }

    if previous.exists() {
        let _ = fs::remove_file(previous);
    }
    Ok(())
}

pub(crate) fn backup_corrupt_file(path: &Path) -> Result<PathBuf, AppError> {
    let backup = append_suffix(path, ".corrupt")?;
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    fs::rename(path, &backup)?;
    Ok(backup)
}

pub(crate) fn recover_interrupted_write(path: &Path) -> Result<(), AppError> {
    let temporary = append_suffix(path, ".tmp")?;
    let previous = append_suffix(path, ".previous")?;

    if path.exists() {
        if temporary.exists() {
            fs::remove_file(&temporary)?;
        }
        if previous.exists() {
            fs::remove_file(&previous)?;
        }
        return Ok(());
    }

    if previous.exists() {
        fs::rename(&previous, path)?;
        if temporary.exists() {
            fs::remove_file(temporary)?;
        }
    } else if temporary.exists() {
        fs::rename(temporary, path)?;
    }
    Ok(())
}

fn append_suffix(path: &Path, suffix: &str) -> Result<PathBuf, AppError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::PathUnavailable(path.display().to_string()))?;
    Ok(path.with_file_name(format!("{name}{suffix}")))
}

#[cfg(test)]
mod tests {
    use super::{atomic_write, recover_interrupted_write};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn atomically_replaces_existing_content() {
        let root = tempdir().unwrap();
        let path = root.path().join("index.json");
        fs::write(&path, "old").unwrap();

        atomic_write(&path, b"new").unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), "new");
        assert!(!root.path().join("index.json.previous").exists());
        assert!(!root.path().join("index.json.tmp").exists());
    }

    #[test]
    fn preserves_old_content_when_precommit_cleanup_fails() {
        let root = tempdir().unwrap();
        let path = root.path().join("index.json");
        fs::write(&path, "old").unwrap();
        fs::create_dir(root.path().join("index.json.previous")).unwrap();

        assert!(atomic_write(&path, b"new").is_err());

        assert_eq!(fs::read_to_string(path).unwrap(), "old");
        assert!(!root.path().join("index.json.tmp").exists());
    }

    #[test]
    fn restores_previous_content_after_an_interrupted_replace() {
        let root = tempdir().unwrap();
        let path = root.path().join("index.json");
        fs::write(root.path().join("index.json.previous"), "old").unwrap();
        fs::write(root.path().join("index.json.tmp"), "new").unwrap();

        recover_interrupted_write(&path).unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), "old");
        assert!(!root.path().join("index.json.previous").exists());
        assert!(!root.path().join("index.json.tmp").exists());
    }

    #[test]
    fn promotes_a_complete_first_write_after_interruption() {
        let root = tempdir().unwrap();
        let path = root.path().join("index.json");
        fs::write(root.path().join("index.json.tmp"), "new").unwrap();

        recover_interrupted_write(&path).unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), "new");
    }
}
