use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};

use clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

const ROUTING_PUBLIC_KEY: &str = "RWQEvAZqLs+H619GkI7N2KcmmHSU6iIbsSvn0vpNN7o0o3un9UQ/abTI";
const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 1024 * 1024;
const REQUIRED_FILES: [&str; 6] = [
    "manifest.json",
    "manifest.sig",
    "GeoSite.dat",
    "Country.mmdb",
    "LICENSES/geosite.txt",
    "LICENSES/country-mmdb.txt",
];

#[derive(Debug, Error)]
pub enum RoutingBundleError {
    #[error("routing bundle is invalid")]
    Invalid,
    #[error("routing bundle would downgrade the active version")]
    Downgrade,
    #[error("routing bundle storage failed")]
    Storage,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u16,
    version: String,
    source: Source,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    repository: String,
    release_id: u64,
    commit: String,
    published_at: String,
    license: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    filename: String,
    upstream_name: String,
    asset_id: u64,
    size: u64,
    sha256: String,
}

pub fn active_version(runtime: &Path) -> String {
    fs::read_to_string(runtime.join("routing-active").join("manifest.json"))
        .ok()
        .and_then(|value| serde_json::from_str::<Manifest>(&value).ok())
        .map(|manifest| manifest.version)
        .unwrap_or_else(|| crate::installer::ROUTING_ASSETS_VERSION.to_owned())
}

pub fn install_bundle(
    runtime: &Path,
    bundle: &[u8],
    expected_hash: [u8; 32],
    expected_version: &str,
    expected_signature: &str,
    allow_downgrade: bool,
) -> Result<String, RoutingBundleError> {
    if bundle.is_empty()
        || bundle.len() > MAX_ROUTING_BUNDLE_BYTES
        || Sha256::digest(bundle).as_slice() != expected_hash
    {
        return Err(RoutingBundleError::Invalid);
    }
    let files = read_bundle(bundle)?;
    let manifest_bytes = files
        .get("manifest.json")
        .ok_or(RoutingBundleError::Invalid)?;
    let signature_text = std::str::from_utf8(
        files
            .get("manifest.sig")
            .ok_or(RoutingBundleError::Invalid)?,
    )
    .map_err(|_| RoutingBundleError::Invalid)?;
    if signature_text.trim() != expected_signature.trim() {
        return Err(RoutingBundleError::Invalid);
    }
    let manifest: Manifest =
        serde_json::from_slice(manifest_bytes).map_err(|_| RoutingBundleError::Invalid)?;
    validate_manifest(&manifest, &files)?;
    if verify_signature(manifest_bytes, signature_text).is_err()
        && !(allow_downgrade && is_bundled_seed(&manifest))
    {
        return Err(RoutingBundleError::Invalid);
    }
    if manifest.version != expected_version || !valid_version(&manifest.version) {
        return Err(RoutingBundleError::Invalid);
    }
    if !allow_downgrade && manifest.version.as_str() <= active_version(runtime).as_str() {
        return Err(RoutingBundleError::Downgrade);
    }
    commit(runtime, &files)?;
    Ok(manifest.version)
}

fn read_bundle(bundle: &[u8]) -> Result<HashMap<String, Vec<u8>>, RoutingBundleError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bundle)).map_err(|_| RoutingBundleError::Invalid)?;
    let required = REQUIRED_FILES.into_iter().collect::<HashSet<_>>();
    let mut files = HashMap::with_capacity(required.len());
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| RoutingBundleError::Invalid)?;
        let name = entry.name().replace('\\', "/");
        if entry.is_dir() {
            if !matches!(
                name.as_str(),
                "LICENSES/" | "routing-bundle/" | "routing-bundle/LICENSES/"
            ) {
                return Err(RoutingBundleError::Invalid);
            }
            continue;
        }
        let name = name
            .strip_prefix("routing-bundle/")
            .unwrap_or(&name)
            .to_owned();
        if !required.contains(name.as_str())
            || files.contains_key(&name)
            || entry.enclosed_name().is_none()
            || entry.is_symlink()
        {
            return Err(RoutingBundleError::Invalid);
        }
        let limit = if matches!(name.as_str(), "GeoSite.dat" | "Country.mmdb") {
            MAX_ASSET_BYTES
        } else {
            MAX_METADATA_BYTES
        };
        let declared_size = entry.size();
        if declared_size == 0 || declared_size > limit {
            return Err(RoutingBundleError::Invalid);
        }
        let mut bytes = Vec::with_capacity(declared_size as usize);
        entry
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| RoutingBundleError::Invalid)?;
        if bytes.len() as u64 != declared_size {
            return Err(RoutingBundleError::Invalid);
        }
        files.insert(name, bytes);
    }
    if files.len() != required.len() {
        return Err(RoutingBundleError::Invalid);
    }
    Ok(files)
}

fn verify_signature(manifest: &[u8], signature: &str) -> Result<(), RoutingBundleError> {
    let key =
        PublicKey::from_base64(ROUTING_PUBLIC_KEY).map_err(|_| RoutingBundleError::Invalid)?;
    let signature = Signature::decode(signature).map_err(|_| RoutingBundleError::Invalid)?;
    key.verify(manifest, &signature, false)
        .map_err(|_| RoutingBundleError::Invalid)
}

fn validate_manifest(
    manifest: &Manifest,
    files: &HashMap<String, Vec<u8>>,
) -> Result<(), RoutingBundleError> {
    if manifest.schema_version != 1
        || manifest.assets.len() != 2
        || manifest.source.repository != "https://github.com/MetaCubeX/meta-rules-dat"
        || manifest.source.release_id == 0
        || manifest.source.commit.trim().is_empty()
        || manifest.source.published_at.trim().is_empty()
        || manifest.source.license != "GPL-3.0-only"
    {
        return Err(RoutingBundleError::Invalid);
    }
    let mut names = HashSet::new();
    for asset in &manifest.assets {
        if !matches!(asset.filename.as_str(), "GeoSite.dat" | "Country.mmdb")
            || !matches!(asset.upstream_name.as_str(), "geosite.dat" | "country.mmdb")
            || asset.asset_id == 0
            || asset.size == 0
            || asset.size > MAX_ASSET_BYTES
            || !names.insert(asset.filename.as_str())
        {
            return Err(RoutingBundleError::Invalid);
        }
        let bytes = files
            .get(&asset.filename)
            .ok_or(RoutingBundleError::Invalid)?;
        if bytes.len() as u64 != asset.size
            || !format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&asset.sha256)
        {
            return Err(RoutingBundleError::Invalid);
        }
    }
    Ok(())
}

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 32
        && version
            .bytes()
            .all(|value| value.is_ascii_digit() || matches!(value, b'.' | b'-'))
}

fn is_bundled_seed(manifest: &Manifest) -> bool {
    if manifest.version != crate::installer::ROUTING_ASSETS_VERSION {
        return false;
    }
    crate::installer::ROUTING_ASSETS
        .iter()
        .all(|(name, size, hash)| {
            manifest.assets.iter().any(|asset| {
                asset.filename == *name
                    && asset.size == *size
                    && asset.sha256.eq_ignore_ascii_case(hash)
            })
        })
}

fn commit(runtime: &Path, files: &HashMap<String, Vec<u8>>) -> Result<(), RoutingBundleError> {
    let candidate = runtime.join("routing-candidate");
    let active = runtime.join("routing-active");
    let previous = runtime.join("routing-previous");
    remove_dir_if_present(&candidate)?;
    fs::create_dir_all(candidate.join("LICENSES")).map_err(|_| RoutingBundleError::Storage)?;
    for name in REQUIRED_FILES {
        write_synced(&candidate.join(name), &files[name])?;
    }
    remove_dir_if_present(&previous)?;
    if active.exists() {
        fs::rename(&active, &previous).map_err(|_| RoutingBundleError::Storage)?;
    }
    if fs::rename(&candidate, &active).is_err() {
        let _ = fs::rename(&previous, &active);
        return Err(RoutingBundleError::Storage);
    }
    if let Err(error) = activate_runtime_files(runtime, &active) {
        remove_dir_if_present(&active)?;
        if previous.exists() {
            fs::rename(&previous, &active).map_err(|_| RoutingBundleError::Storage)?;
            activate_runtime_files(runtime, &active)?;
        }
        return Err(error);
    }
    Ok(())
}

fn activate_runtime_files(runtime: &Path, active: &Path) -> Result<(), RoutingBundleError> {
    for name in ["GeoSite.dat", "Country.mmdb"] {
        let bytes = fs::read(active.join(name)).map_err(|_| RoutingBundleError::Storage)?;
        let candidate = runtime.join(format!("{name}.candidate"));
        let previous = runtime.join(format!("{name}.previous"));
        write_synced(&candidate, &bytes)?;
        if previous.exists() {
            fs::remove_file(&previous).map_err(|_| RoutingBundleError::Storage)?;
        }
        let destination = runtime.join(name);
        if destination.exists() {
            fs::rename(&destination, &previous).map_err(|_| RoutingBundleError::Storage)?;
        }
        if fs::rename(&candidate, &destination).is_err() {
            let _ = fs::rename(&previous, &destination);
            return Err(RoutingBundleError::Storage);
        }
    }
    fs::write(runtime.join("routing-version"), active_version(runtime))
        .map_err(|_| RoutingBundleError::Storage)
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), RoutingBundleError> {
    let mut file = fs::File::create(path).map_err(|_| RoutingBundleError::Storage)?;
    file.write_all(bytes)
        .map_err(|_| RoutingBundleError::Storage)?;
    file.sync_all().map_err(|_| RoutingBundleError::Storage)
}

fn remove_dir_if_present(path: &Path) -> Result<(), RoutingBundleError> {
    if path.exists() {
        let metadata = fs::symlink_metadata(path).map_err(|_| RoutingBundleError::Storage)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(RoutingBundleError::Storage);
        }
        fs::remove_dir_all(path).map_err(|_| RoutingBundleError::Storage)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{io::Write, path::PathBuf};

    use sha2::{Digest, Sha256};

    use super::{active_version, install_bundle, valid_version, REQUIRED_FILES};

    #[test]
    fn routing_versions_are_bounded_and_sortable() {
        assert!(valid_version("2026-08-07.0102"));
        assert!(!valid_version("../new"));
        assert!(!valid_version("latest"));
    }

    #[test]
    fn authenticated_restore_installs_only_the_fixed_bundled_seed() {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src-tauri")
            .join("resources")
            .join("routing");
        let cursor = std::io::Cursor::new(Vec::new());
        let mut archive = zip::ZipWriter::new(cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in REQUIRED_FILES {
            archive
                .start_file(format!("routing-bundle/{name}"), options)
                .unwrap();
            archive
                .write_all(&std::fs::read(source.join(name)).unwrap())
                .unwrap();
        }
        let bytes = archive.finish().unwrap().into_inner();
        let signature = std::fs::read_to_string(source.join("manifest.sig")).unwrap();
        let runtime = tempfile::tempdir().unwrap();

        assert_eq!(
            install_bundle(
                runtime.path(),
                &bytes,
                Sha256::digest(&bytes).into(),
                crate::installer::ROUTING_ASSETS_VERSION,
                &signature,
                true,
            )
            .unwrap(),
            crate::installer::ROUTING_ASSETS_VERSION
        );
        assert_eq!(
            active_version(runtime.path()),
            crate::installer::ROUTING_ASSETS_VERSION
        );
        assert!(runtime.path().join("GeoSite.dat").is_file());
        assert!(install_bundle(
            runtime.path(),
            &bytes,
            Sha256::digest(&bytes).into(),
            crate::installer::ROUTING_ASSETS_VERSION,
            &signature,
            false,
        )
        .is_err());
    }
}
