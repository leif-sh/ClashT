use std::{fs, path::Path};

use crate::{error::AppError, profile::subscription::MAX_SUBSCRIPTION_BYTES};

#[derive(Default)]
pub(crate) struct LocalImporter;

impl LocalImporter {
    pub(crate) fn read(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(extension.as_deref(), Some("yaml" | "yml")) {
            return Err(AppError::LocalProfileInvalid);
        }
        let link_metadata =
            fs::symlink_metadata(path).map_err(|_| AppError::LocalProfileInvalid)?;
        if link_metadata.file_type().is_symlink() || !link_metadata.is_file() {
            return Err(AppError::LocalProfileInvalid);
        }
        if link_metadata.len() > MAX_SUBSCRIPTION_BYTES {
            return Err(AppError::SubscriptionTooLarge);
        }

        let bytes = fs::read(path).map_err(|_| AppError::LocalProfileInvalid)?;
        if bytes.is_empty() {
            Err(AppError::SubscriptionEmpty)
        } else {
            Ok(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LocalImporter;
    use crate::error::AppError;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn reads_yaml_without_retaining_the_source_path() {
        let root = tempdir().unwrap();
        let source = root.path().join("profile.yaml");
        fs::write(&source, "proxies: []").unwrap();

        let imported = LocalImporter.read(&source).unwrap();
        fs::remove_file(source).unwrap();

        assert_eq!(imported, b"proxies: []");
    }

    #[test]
    fn rejects_wrong_extensions_empty_files_and_directories() {
        let root = tempdir().unwrap();
        let text = root.path().join("profile.txt");
        fs::write(&text, "proxies: []").unwrap();
        assert!(matches!(
            LocalImporter.read(&text).unwrap_err(),
            AppError::LocalProfileInvalid
        ));

        let empty = root.path().join("empty.yaml");
        fs::write(&empty, "").unwrap();
        assert!(matches!(
            LocalImporter.read(&empty).unwrap_err(),
            AppError::SubscriptionEmpty
        ));

        let directory = root.path().join("directory.yaml");
        fs::create_dir(&directory).unwrap();
        assert!(matches!(
            LocalImporter.read(&directory).unwrap_err(),
            AppError::LocalProfileInvalid
        ));
    }
}
