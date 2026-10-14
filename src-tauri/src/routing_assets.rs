use std::{
    collections::HashSet,
    fs::File,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::{error::AppError, profile::storage::atomic_write};

const EMBEDDED_MANIFEST: &str = include_str!("../resources/routing/manifest.json");
const EMBEDDED_SIGNATURE: &str = include_str!("../resources/routing/manifest.sig");
const DEVELOPMENT_SEED_PUBLIC_KEY: &str = "FSqKAsc7phOhWe7BfG0SiXWV4DQreVMm/Tx3+8Jqw3s=";
const RELEASE_PUBLIC_KEY: &str = "RWQEvAZqLs+H619GkI7N2KcmmHSU6iIbsSvn0vpNN7o0o3un9UQ/abTI";
pub(crate) const ROUTING_UPDATE_URL: &str =
    "https://github.com/leif-sh/clashT/releases/download/routing-channel/routing-bundle.zip";
const MAX_ROUTING_ASSET_BYTES: u64 = 64 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 1024 * 1024;
const REQUIRED_FILES: [&str; 6] = [
    "manifest.json",
    "manifest.sig",
    "GeoSite.dat",
    "Country.mmdb",
    "LICENSES/geosite.txt",
    "LICENSES/country-mmdb.txt",
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoutingManifest {
    pub(crate) schema_version: u16,
    pub(crate) version: String,
    source: RoutingSource,
    assets: Vec<RoutingAsset>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RoutingSource {
    repository: String,
    release_id: u64,
    commit: String,
    published_at: String,
    license: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RoutingAsset {
    filename: String,
    upstream_name: String,
    asset_id: u64,
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug)]
pub(crate) struct VerifiedRoutingBundle {
    pub(crate) version: String,
    pub(crate) signature: String,
    manifest: RoutingManifest,
    manifest_bytes: Vec<u8>,
}

pub(crate) fn verify_routing_bundle(directory: &Path) -> Result<VerifiedRoutingBundle, AppError> {
    verify_directory(directory, SignaturePolicy::SeedOrRelease)
}

pub(crate) fn verify_routing_assets(directory: &Path) -> Result<String, AppError> {
    Ok(verify_directory(directory, SignaturePolicy::SeedOrRelease)?.version)
}

pub(crate) fn ensure_bundle_repository(
    app: &AppHandle,
    repository: &Path,
) -> Result<VerifiedRoutingBundle, AppError> {
    std::fs::create_dir_all(repository).map_err(AppError::FileAccess)?;
    let active = repository.join("active");
    if active.is_dir() {
        return verify_directory(&active, SignaturePolicy::SeedOrRelease);
    }
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    stage_directory(&resources.join("routing"), &repository.join("candidate"))?;
    activate_candidate(repository)?;
    verify_directory(&active, SignaturePolicy::SeedOrRelease)
}

pub(crate) fn active_bundle(
    app: &AppHandle,
    repository: &Path,
) -> Result<(PathBuf, VerifiedRoutingBundle), AppError> {
    let bundle = ensure_bundle_repository(app, repository)?;
    Ok((repository.join("active"), bundle))
}

pub(crate) fn stage_online_bundle(
    repository: &Path,
    bundle: &[u8],
) -> Result<VerifiedRoutingBundle, AppError> {
    if bundle.is_empty() || bundle.len() > clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES {
        return Err(AppError::RoutingAssetsInvalid);
    }
    let candidate = repository.join("candidate");
    remove_directory(&candidate)?;
    std::fs::create_dir_all(candidate.join("LICENSES")).map_err(AppError::FileAccess)?;
    extract_bundle(bundle, &candidate)?;
    let verified = verify_directory(&candidate, SignaturePolicy::ReleaseOnly)?;
    let active = verify_directory(&repository.join("active"), SignaturePolicy::SeedOrRelease)?;
    if verified.version <= active.version {
        remove_directory(&candidate)?;
        return Err(AppError::RoutingAssetsVersionNotNewer);
    }
    Ok(verified)
}

pub(crate) fn stage_seed_bundle(
    app: &AppHandle,
    repository: &Path,
) -> Result<VerifiedRoutingBundle, AppError> {
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    let candidate = repository.join("candidate");
    stage_directory(&resources.join("routing"), &candidate)?;
    verify_directory(&candidate, SignaturePolicy::SeedOrRelease)
}

pub(crate) fn activate_candidate(repository: &Path) -> Result<(), AppError> {
    let candidate = repository.join("candidate");
    verify_directory(&candidate, SignaturePolicy::SeedOrRelease)?;
    let active = repository.join("active");
    let previous = repository.join("previous");
    remove_directory(&previous)?;
    if active.exists() {
        std::fs::rename(&active, &previous).map_err(AppError::FileAccess)?;
    }
    if let Err(error) = std::fs::rename(&candidate, &active) {
        let _ = std::fs::rename(&previous, &active);
        return Err(AppError::FileAccess(error));
    }
    Ok(())
}

pub(crate) fn rollback_candidate(repository: &Path) -> Result<(), AppError> {
    let active = repository.join("active");
    let previous = repository.join("previous");
    if !previous.is_dir() {
        return Err(AppError::RoutingAssetsRollbackFailed);
    }
    remove_directory(&active)?;
    std::fs::rename(&previous, &active).map_err(AppError::FileAccess)
}

pub(crate) fn bundle_bytes(directory: &Path) -> Result<Vec<u8>, AppError> {
    let cursor = Cursor::new(Vec::new());
    let mut archive = zip::ZipWriter::new(cursor);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    for name in REQUIRED_FILES {
        archive
            .start_file(format!("routing-bundle/{name}"), options)
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
        let bytes = std::fs::read(directory.join(name)).map_err(AppError::FileAccess)?;
        archive
            .write_all(&bytes)
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
    }
    archive
        .finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|_| AppError::RoutingAssetsInvalid)
}

#[cfg(test)]
fn provision_routing_assets(
    source_directory: &Path,
    runtime_directory: &Path,
) -> Result<String, AppError> {
    let verified = verify_directory(source_directory, SignaturePolicy::SeedOrRelease)?;
    provision_verified_routing_assets(source_directory, runtime_directory, &verified)?;
    Ok(verified.version)
}

fn provision_verified_routing_assets(
    source_directory: &Path,
    runtime_directory: &Path,
    verified: &VerifiedRoutingBundle,
) -> Result<(), AppError> {
    let manifest = &verified.manifest;
    for asset in &manifest.assets {
        let destination = runtime_directory.join(&asset.filename);
        if verify_asset(&destination, asset.size, &asset.sha256).is_err() {
            let bytes = std::fs::read(source_directory.join(&asset.filename))
                .map_err(AppError::FileAccess)?;
            atomic_write(&destination, &bytes).map_err(|_| AppError::RoutingAssetsInvalid)?;
            verify_asset(&destination, asset.size, &asset.sha256)?;
        }
    }
    atomic_write(
        &runtime_directory.join("routing-manifest.json"),
        &verified.manifest_bytes,
    )
    .map_err(|_| AppError::RoutingAssetsInvalid)?;
    atomic_write(
        &runtime_directory.join("routing-manifest.sig"),
        verified.signature.as_bytes(),
    )
    .map_err(|_| AppError::RoutingAssetsInvalid)?;
    Ok(())
}

pub(crate) fn ensure_runtime_routing_assets(
    app: &AppHandle,
    runtime_directory: &Path,
) -> Result<String, AppError> {
    let repository = app.state::<crate::paths::AppPaths>().routing_assets_dir();
    let (active, bundle) = active_bundle(app, &repository)?;
    provision_verified_routing_assets(&active, runtime_directory, &bundle)?;
    Ok(bundle.version)
}

fn verify_directory(
    directory: &Path,
    policy: SignaturePolicy,
) -> Result<VerifiedRoutingBundle, AppError> {
    let manifest_bytes = std::fs::read(directory.join("manifest.json"))
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    if manifest_bytes.is_empty() || manifest_bytes.len() as u64 > MAX_METADATA_BYTES {
        return Err(AppError::RoutingAssetsInvalid);
    }
    let signature = std::fs::read_to_string(directory.join("manifest.sig"))
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    let manifest: RoutingManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|_| AppError::RoutingAssetsInvalid)?;
    validate_manifest(&manifest)?;
    let release_valid = verify_release_signature(&manifest_bytes, &signature).is_ok();
    let seed_valid = matches!(policy, SignaturePolicy::SeedOrRelease)
        && manifest_bytes == EMBEDDED_MANIFEST.as_bytes()
        && signature.trim() == EMBEDDED_SIGNATURE.trim()
        && verify_development_seed_signature(&manifest_bytes, signature.as_bytes()).is_ok();
    if !release_valid && !seed_valid {
        return Err(AppError::RoutingAssetsInvalid);
    }
    for asset in &manifest.assets {
        verify_asset(&directory.join(&asset.filename), asset.size, &asset.sha256)?;
    }
    for name in ["LICENSES/geosite.txt", "LICENSES/country-mmdb.txt"] {
        let metadata = std::fs::symlink_metadata(directory.join(name))
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() == 0 {
            return Err(AppError::RoutingAssetsInvalid);
        }
    }
    Ok(VerifiedRoutingBundle {
        version: manifest.version.clone(),
        signature: signature.trim().to_owned(),
        manifest,
        manifest_bytes,
    })
}

fn validate_manifest(manifest: &RoutingManifest) -> Result<(), AppError> {
    if manifest.schema_version != 1
        || !valid_version(&manifest.version)
        || manifest.assets.len() != 2
        || manifest.source.repository != "https://github.com/MetaCubeX/meta-rules-dat"
        || manifest.source.release_id == 0
        || manifest.source.commit.trim().is_empty()
        || manifest.source.published_at.trim().is_empty()
        || manifest.source.license != "GPL-3.0-only"
    {
        return Err(AppError::RoutingAssetsInvalid);
    }
    let mut names = HashSet::new();
    for asset in &manifest.assets {
        if !matches!(asset.filename.as_str(), "GeoSite.dat" | "Country.mmdb")
            || !matches!(asset.upstream_name.as_str(), "geosite.dat" | "country.mmdb")
            || asset.asset_id == 0
            || asset.size == 0
            || asset.size > MAX_ROUTING_ASSET_BYTES
            || asset.sha256.len() != 64
            || !asset.sha256.bytes().all(|value| value.is_ascii_hexdigit())
            || !names.insert(asset.filename.as_str())
        {
            return Err(AppError::RoutingAssetsInvalid);
        }
    }
    Ok(())
}

fn verify_release_signature(manifest: &[u8], signature: &str) -> Result<(), AppError> {
    let key =
        PublicKey::from_base64(RELEASE_PUBLIC_KEY).map_err(|_| AppError::RoutingAssetsInvalid)?;
    let signature = Signature::decode(signature).map_err(|_| AppError::RoutingAssetsInvalid)?;
    key.verify(manifest, &signature, false)
        .map_err(|_| AppError::RoutingAssetsInvalid)
}

fn verify_development_seed_signature(
    manifest: &[u8],
    encoded_signature: &[u8],
) -> Result<(), AppError> {
    let public_key = STANDARD
        .decode(DEVELOPMENT_SEED_PUBLIC_KEY)
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    let encoded_signature = std::str::from_utf8(encoded_signature)
        .map_err(|_| AppError::RoutingAssetsInvalid)?
        .trim();
    let signature = STANDARD
        .decode(encoded_signature)
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(manifest, &signature)
        .map_err(|_| AppError::RoutingAssetsInvalid)
}

fn stage_directory(source: &Path, candidate: &Path) -> Result<(), AppError> {
    remove_directory(candidate)?;
    std::fs::create_dir_all(candidate.join("LICENSES")).map_err(AppError::FileAccess)?;
    for name in REQUIRED_FILES {
        let bytes = std::fs::read(source.join(name)).map_err(AppError::FileAccess)?;
        atomic_write(&candidate.join(name), &bytes).map_err(|_| AppError::RoutingAssetsInvalid)?;
    }
    Ok(())
}

pub(crate) fn copy_bundle_directory(source: &Path, candidate: &Path) -> Result<(), AppError> {
    stage_directory(source, candidate)
}

pub(crate) fn remove_bundle_directory(path: &Path) -> Result<(), AppError> {
    remove_directory(path)
}

fn extract_bundle(bundle: &[u8], candidate: &Path) -> Result<(), AppError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bundle)).map_err(|_| AppError::RoutingAssetsInvalid)?;
    let required = REQUIRED_FILES.into_iter().collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
        let name = entry.name().replace('\\', "/");
        if entry.is_dir() {
            if !matches!(
                name.as_str(),
                "LICENSES/" | "routing-bundle/" | "routing-bundle/LICENSES/"
            ) {
                return Err(AppError::RoutingAssetsInvalid);
            }
            continue;
        }
        if entry.enclosed_name().is_none() || entry.is_symlink() {
            return Err(AppError::RoutingAssetsInvalid);
        }
        let name = name.strip_prefix("routing-bundle/").unwrap_or(&name);
        if !required.contains(name) || !seen.insert(name.to_owned()) {
            return Err(AppError::RoutingAssetsInvalid);
        }
        let limit = if matches!(name, "GeoSite.dat" | "Country.mmdb") {
            MAX_ROUTING_ASSET_BYTES
        } else {
            MAX_METADATA_BYTES
        };
        let declared_size = entry.size();
        if declared_size == 0 || declared_size > limit {
            return Err(AppError::RoutingAssetsInvalid);
        }
        let mut bytes = Vec::with_capacity(declared_size as usize);
        entry
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| AppError::RoutingAssetsInvalid)?;
        if bytes.len() as u64 != declared_size {
            return Err(AppError::RoutingAssetsInvalid);
        }
        atomic_write(&candidate.join(name), &bytes).map_err(|_| AppError::RoutingAssetsInvalid)?;
    }
    if seen.len() != required.len() {
        return Err(AppError::RoutingAssetsInvalid);
    }
    Ok(())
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

fn remove_directory(path: &Path) -> Result<(), AppError> {
    if path.exists() {
        let metadata = std::fs::symlink_metadata(path).map_err(AppError::FileAccess)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(AppError::RoutingAssetsInvalid);
        }
        std::fs::remove_dir_all(path).map_err(AppError::FileAccess)?;
    }
    Ok(())
}

fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|value| value.is_ascii_digit() || matches!(value, b'.' | b'-'))
}

#[derive(Clone, Copy)]
enum SignaturePolicy {
    SeedOrRelease,
    ReleaseOnly,
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, path::PathBuf};

    use super::{bundle_bytes, provision_routing_assets, verify_routing_assets};

    fn checked_in() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("routing")
    }

    #[test]
    fn checked_in_routing_bundle_matches_the_embedded_manifest() {
        assert_eq!(
            verify_routing_assets(&checked_in()).unwrap(),
            "2026-08-06.0728"
        );
    }

    #[test]
    fn missing_routing_bundle_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        assert!(verify_routing_assets(root.path()).is_err());
    }

    #[test]
    fn provisions_the_checked_bundle_into_a_clean_runtime_directory() {
        let runtime = tempfile::tempdir().unwrap();
        assert_eq!(
            provision_routing_assets(&checked_in(), runtime.path()).unwrap(),
            "2026-08-06.0728"
        );
        assert!(runtime.path().join("GeoSite.dat").is_file());
        assert!(runtime.path().join("Country.mmdb").is_file());
        assert!(runtime.path().join("routing-manifest.json").is_file());
    }

    #[test]
    fn provisioning_repairs_a_corrupted_destination_and_rejects_a_corrupted_source() {
        let source = tempfile::tempdir().unwrap();
        for name in super::REQUIRED_FILES {
            let destination = source.path().join(name);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::copy(checked_in().join(name), destination).unwrap();
        }
        let runtime = tempfile::tempdir().unwrap();
        provision_routing_assets(source.path(), runtime.path()).unwrap();
        std::fs::write(runtime.path().join("GeoSite.dat"), b"corrupt").unwrap();
        provision_routing_assets(source.path(), runtime.path()).unwrap();
        assert_eq!(
            std::fs::read(runtime.path().join("GeoSite.dat")).unwrap(),
            std::fs::read(checked_in().join("GeoSite.dat")).unwrap()
        );
        std::fs::write(source.path().join("GeoSite.dat"), b"corrupt").unwrap();
        assert!(provision_routing_assets(source.path(), runtime.path()).is_err());
    }

    #[test]
    fn packages_only_the_bounded_bundle_contract() {
        let bytes = bundle_bytes(&checked_in()).unwrap();
        assert!(bytes.len() < clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES);
        let archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), 6);
    }
}
