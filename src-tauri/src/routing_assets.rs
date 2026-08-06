use std::{fs::File, io::Read, path::Path};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::AppError;

const EMBEDDED_MANIFEST: &str = include_str!("../resources/routing/manifest.json");

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct RoutingManifest {
    schema_version: u16,
    version: String,
    source: RoutingSource,
    assets: Vec<RoutingAsset>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct RoutingSource {
    repository: String,
    release_id: u64,
    commit: String,
    published_at: String,
    license: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct RoutingAsset {
    filename: String,
    upstream_name: String,
    asset_id: u64,
    size: u64,
    sha256: String,
}

pub(crate) fn verify_routing_assets(directory: &Path) -> Result<String, AppError> {
    let expected: RoutingManifest =
        serde_json::from_str(EMBEDDED_MANIFEST).map_err(|_| AppError::RoutingAssetsInvalid)?;
    if expected.schema_version != 1 || expected.assets.len() != 2 {
        return Err(AppError::RoutingAssetsInvalid);
    }
    let installed: RoutingManifest = serde_json::from_slice(
        &std::fs::read(directory.join("manifest.json"))
            .map_err(|_| AppError::RoutingAssetsInvalid)?,
    )
    .map_err(|_| AppError::RoutingAssetsInvalid)?;
    if installed != expected {
        return Err(AppError::RoutingAssetsInvalid);
    }
    for asset in &expected.assets {
        verify_asset(&directory.join(&asset.filename), asset.size, &asset.sha256)?;
    }
    Ok(expected.version)
}

fn verify_asset(path: &Path, size: u64, expected_sha256: &str) -> Result<(), AppError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| AppError::RoutingAssetsInvalid)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() != size {
        return Err(AppError::RoutingAssetsInvalid);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(AppError::RoutingAssetsInvalid);
        }
    }
    let mut file = File::open(path).map_err(|_| AppError::RoutingAssetsInvalid)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    if format!("{:x}", hasher.finalize()).eq_ignore_ascii_case(expected_sha256) {
        Ok(())
    } else {
        Err(AppError::RoutingAssetsInvalid)
    }
}

#[cfg(test)]
mod tests {
    use super::verify_routing_assets;

    #[test]
    fn checked_in_routing_bundle_matches_the_embedded_manifest() {
        let directory = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("routing");
        assert_eq!(
            verify_routing_assets(&directory).unwrap(),
            "2026-08-06.0728"
        );
    }

    #[test]
    fn missing_routing_bundle_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        assert!(verify_routing_assets(root.path()).is_err());
    }
}
