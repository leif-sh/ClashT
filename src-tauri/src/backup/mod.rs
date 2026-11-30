use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::{Component, Path, PathBuf},
};

use argon2::{Algorithm, Argon2, Params, Version};
use chrono::{DateTime, Utc};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{
    error::AppError,
    paths::AppPaths,
    profile::{generate_config, storage::atomic_write, ProfileService},
    proxy::SelectionRepository,
    routing_overrides::RoutingOverrideRepository,
    runtime::NetworkSettingsRepository,
    settings::SettingsRepository,
    tun::TunSettingsRepository,
};

pub(crate) mod jobs;
pub(crate) mod webdav;

const MAGIC: &[u8; 13] = b"CLASHT-BACKUP";
const ENVELOPE_VERSION: u16 = 1;
const MANIFEST_VERSION: u16 = 1;
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const HEADER_BYTES: usize = 13 + 2 + 4 + 4 + 4 + SALT_BYTES + NONCE_BYTES + 8;
const KDF_MEMORY_KIB: u32 = 19_456;
const KDF_ITERATIONS: u32 = 2;
const KDF_LANES: u32 = 1;
const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 512;
const MAX_PASSWORD_BYTES: usize = 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BackupManifest {
    pub schema_version: u16,
    pub app_version: String,
    pub created_at: DateTime<Utc>,
    pub platform: String,
    pub entries: Vec<BackupEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BackupEntry {
    pub path: String,
    pub logical_type: String,
    pub schema_version: u16,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct BackupRestorePreview {
    pub schema_version: u16,
    pub app_version: String,
    pub created_at: DateTime<Utc>,
    pub profile_count: usize,
    pub rule_count: usize,
    pub setting_file_count: usize,
    pub compatible: bool,
    pub replaces: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct DecryptedBackup {
    pub manifest: BackupManifest,
    pub files: HashMap<String, Vec<u8>>,
}

pub(crate) struct PreparedRestore {
    root: PathBuf,
    candidate: PathBuf,
    previous: PathBuf,
    committed: bool,
}

impl PreparedRestore {
    pub(crate) fn generated_configs(&self) -> Result<Vec<PathBuf>, AppError> {
        let profiles = self.candidate.join("profiles");
        let mut configs = Vec::new();
        for entry in fs::read_dir(profiles)? {
            let entry = entry?;
            let path = entry.path().join("generated.yaml");
            if entry.file_type()?.is_dir() && path.is_file() {
                configs.push(path);
            }
        }
        Ok(configs)
    }
}

pub(crate) fn prepare_restore(
    paths: &AppPaths,
    backup: DecryptedBackup,
    controller_secret: &str,
) -> Result<PreparedRestore, AppError> {
    let root = paths.backup_work_dir().join(Uuid::new_v4().to_string());
    let candidate = root.join("candidate");
    let previous = root.join("previous");
    fs::create_dir_all(&candidate)?;
    fs::create_dir_all(&previous)?;
    for (logical, bytes) in backup.files {
        let destination = candidate.join(logical.replace('/', std::path::MAIN_SEPARATOR_STR));
        atomic_write(&destination, &bytes)?;
    }
    let profiles = candidate.join("profiles");
    for entry in fs::read_dir(&profiles)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let source = entry.path().join("source.yaml");
        if source.is_file() {
            let generated = generate_config(&fs::read(source)?, controller_secret)?;
            atomic_write(&entry.path().join("generated.yaml"), &generated.bytes)?;
        }
    }
    validate_candidate(&candidate)?;
    atomic_write(
        &root.join("restore-journal.json"),
        br#"{"schema_version":1,"phase":"prepared"}"#,
    )?;
    Ok(PreparedRestore {
        root,
        candidate,
        previous,
        committed: false,
    })
}

pub(crate) fn commit_prepared(
    paths: &AppPaths,
    prepared: &mut PreparedRestore,
) -> Result<(), AppError> {
    let targets = restore_targets(paths, &prepared.candidate, &prepared.previous);
    let mut moved = Vec::new();
    for (current, candidate, previous) in &targets {
        if !candidate.exists() {
            rollback_moves(&moved)?;
            return Err(AppError::BackupRestoreFailed);
        }
        if let Some(parent) = previous.parent() {
            fs::create_dir_all(parent)?;
        }
        if current.exists() {
            fs::rename(current, previous)?;
        }
        if let Err(error) = fs::rename(candidate, current) {
            if previous.exists() {
                let _ = fs::rename(previous, current);
            }
            rollback_moves(&moved)?;
            return Err(AppError::FileAccess(error));
        }
        moved.push((current.clone(), previous.clone()));
    }
    prepared.committed = true;
    atomic_write(
        &prepared.root.join("restore-journal.json"),
        br#"{"schema_version":1,"phase":"committed"}"#,
    )?;
    Ok(())
}

pub(crate) fn rollback_prepared(
    paths: &AppPaths,
    prepared: &mut PreparedRestore,
) -> Result<(), AppError> {
    if !prepared.committed {
        return Ok(());
    }
    let targets = restore_targets(paths, &prepared.candidate, &prepared.previous);
    for (current, _, previous) in targets.into_iter().rev() {
        if current.exists() {
            if current.is_dir() {
                fs::remove_dir_all(&current)?;
            } else {
                fs::remove_file(&current)?;
            }
        }
        if previous.exists() {
            fs::rename(previous, current)?;
        }
    }
    prepared.committed = false;
    Ok(())
}

pub(crate) fn finish_restore(prepared: PreparedRestore) {
    let _ = fs::remove_dir_all(prepared.root);
}

fn validate_candidate(candidate: &Path) -> Result<(), AppError> {
    SettingsRepository::load_with_profiles(
        candidate.join("config/settings.json"),
        &candidate.join("profiles"),
    )?;
    NetworkSettingsRepository::load(candidate.join("runtime-control/network-settings.json"))?;
    TunSettingsRepository::load(candidate.join("runtime-control/tun-settings.json"))?;
    SelectionRepository::load(candidate.join("runtime-control/selections.json"))?;
    RoutingOverrideRepository::load(candidate.join("runtime-control/routing-overrides.json"))?;
    ProfileService::load(candidate.join("profiles"))?;
    Ok(())
}

fn restore_targets(
    paths: &AppPaths,
    candidate: &Path,
    previous: &Path,
) -> Vec<(PathBuf, PathBuf, PathBuf)> {
    vec![
        (
            paths.settings_file(),
            candidate.join("config/settings.json"),
            previous.join("config/settings.json"),
        ),
        (
            paths.network_settings_file(),
            candidate.join("runtime-control/network-settings.json"),
            previous.join("runtime-control/network-settings.json"),
        ),
        (
            paths.tun_settings_file(),
            candidate.join("runtime-control/tun-settings.json"),
            previous.join("runtime-control/tun-settings.json"),
        ),
        (
            paths.proxy_selections_file(),
            candidate.join("runtime-control/selections.json"),
            previous.join("runtime-control/selections.json"),
        ),
        (
            paths.routing_overrides_file(),
            candidate.join("runtime-control/routing-overrides.json"),
            previous.join("runtime-control/routing-overrides.json"),
        ),
        (
            paths.profiles_dir(),
            candidate.join("profiles"),
            previous.join("profiles"),
        ),
    ]
}

fn rollback_moves(moved: &[(PathBuf, PathBuf)]) -> Result<(), AppError> {
    for (current, previous) in moved.iter().rev() {
        if current.is_dir() {
            fs::remove_dir_all(current)?;
        } else if current.exists() {
            fs::remove_file(current)?;
        }
        if previous.exists() {
            fs::rename(previous, current)?;
        }
    }
    Ok(())
}

pub(crate) fn export_encrypted(
    paths: &AppPaths,
    destination: &Path,
    password: Zeroizing<String>,
) -> Result<BackupRestorePreview, AppError> {
    validate_password(&password)?;
    validate_destination(destination)?;
    let files = collect_files(paths)?;
    let manifest = build_manifest(&files)?;
    let payload = build_zip(&manifest, &files)?;
    let encrypted = encrypt(&payload, password.as_bytes())?;
    if encrypted.len() as u64 > MAX_BACKUP_BYTES {
        return Err(AppError::BackupTooLarge);
    }
    let temporary = destination.with_extension(format!("cltbak.{}.part", Uuid::new_v4()));
    let result = (|| {
        let mut output = File::create(&temporary)?;
        output.write_all(&encrypted)?;
        output.sync_all()?;
        fs::rename(&temporary, destination)?;
        Ok::<_, AppError>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    preview_from(&manifest, &files)
}

pub(crate) fn preview_encrypted(
    source: &Path,
    password: Zeroizing<String>,
) -> Result<(BackupRestorePreview, DecryptedBackup), AppError> {
    validate_password(&password)?;
    let metadata = fs::metadata(source).map_err(|_| AppError::BackupInvalid)?;
    if !metadata.is_file() || metadata.len() > MAX_BACKUP_BYTES {
        return Err(AppError::BackupTooLarge);
    }
    let encrypted = fs::read(source).map_err(|_| AppError::BackupInvalid)?;
    let payload = decrypt(&encrypted, password.as_bytes())?;
    let backup = parse_zip(&payload)?;
    let preview = preview_from(&backup.manifest, &backup.files)?;
    Ok((preview, backup))
}

fn collect_files(paths: &AppPaths) -> Result<HashMap<String, Vec<u8>>, AppError> {
    let mut files = HashMap::new();
    for (logical, path) in [
        ("config/settings.json", paths.settings_file()),
        (
            "runtime-control/network-settings.json",
            paths.network_settings_file(),
        ),
        (
            "runtime-control/tun-settings.json",
            paths.tun_settings_file(),
        ),
        (
            "runtime-control/selections.json",
            paths.proxy_selections_file(),
        ),
        (
            "runtime-control/routing-overrides.json",
            paths.routing_overrides_file(),
        ),
        ("profiles/index.json", paths.profile_index_file()),
    ] {
        insert_file(&mut files, logical, &path, true)?;
    }

    let profiles = paths.profiles_dir();
    for entry in fs::read_dir(&profiles)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if Uuid::parse_str(&id).is_err() {
            continue;
        }
        for name in ["private.json", "source.yaml", "composite.json"] {
            insert_file(
                &mut files,
                &format!("profiles/{id}/{name}"),
                &entry.path().join(name),
                false,
            )?;
        }
    }
    if files.len() > MAX_ENTRIES {
        return Err(AppError::BackupTooLarge);
    }
    Ok(files)
}

fn insert_file(
    files: &mut HashMap<String, Vec<u8>>,
    logical: &str,
    path: &Path,
    required: bool,
) -> Result<(), AppError> {
    match fs::read(path) {
        Ok(bytes) if bytes.len() as u64 <= MAX_ENTRY_BYTES => {
            files.insert(logical.to_owned(), bytes);
            Ok(())
        }
        Ok(_) => Err(AppError::BackupTooLarge),
        Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn build_manifest(files: &HashMap<String, Vec<u8>>) -> Result<BackupManifest, AppError> {
    let mut paths = files.keys().cloned().collect::<Vec<_>>();
    paths.sort();
    let entries = paths
        .into_iter()
        .map(|path| {
            let bytes = &files[&path];
            BackupEntry {
                logical_type: logical_type(&path).to_owned(),
                schema_version: 1,
                size: bytes.len() as u64,
                sha256: format!("{:x}", Sha256::digest(bytes)),
                path,
            }
        })
        .collect();
    Ok(BackupManifest {
        schema_version: MANIFEST_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        created_at: Utc::now(),
        platform: std::env::consts::OS.to_owned(),
        entries,
    })
}

fn logical_type(path: &str) -> &'static str {
    if path == "profiles/index.json" {
        "profile_index"
    } else if path.starts_with("profiles/") {
        "profile_content"
    } else if path.contains("routing-overrides") {
        "routing_overrides"
    } else if path.contains("proxy-chains") {
        "proxy_chains"
    } else if path.contains("selections") {
        "proxy_selections"
    } else {
        "settings"
    }
}

fn build_zip(
    manifest: &BackupManifest,
    files: &HashMap<String, Vec<u8>>,
) -> Result<Vec<u8>, AppError> {
    let manifest_bytes =
        serde_json::to_vec_pretty(manifest).map_err(|_| AppError::BackupInvalid)?;
    if manifest_bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(AppError::BackupTooLarge);
    }
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o600);
        zip.start_file("manifest.json", options)
            .map_err(|_| AppError::BackupInvalid)?;
        zip.write_all(&manifest_bytes)?;
        for entry in &manifest.entries {
            zip.start_file(&entry.path, options)
                .map_err(|_| AppError::BackupInvalid)?;
            zip.write_all(&files[&entry.path])?;
        }
        zip.finish().map_err(|_| AppError::BackupInvalid)?;
    }
    if cursor.get_ref().len() as u64 > MAX_BACKUP_BYTES {
        return Err(AppError::BackupTooLarge);
    }
    Ok(cursor.into_inner())
}

fn encrypt(payload: &[u8], password: &[u8]) -> Result<Vec<u8>, AppError> {
    let mut salt = [0_u8; SALT_BYTES];
    let mut nonce = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut salt).map_err(|_| AppError::BackupInvalid)?;
    getrandom::fill(&mut nonce).map_err(|_| AppError::BackupInvalid)?;
    let mut key = Zeroizing::new([0_u8; 32]);
    derive_key(password, &salt, &mut key)?;
    let cipher_len = payload
        .len()
        .checked_add(TAG_BYTES)
        .ok_or(AppError::BackupTooLarge)? as u64;
    let header = encode_header(&salt, &nonce, cipher_len);
    let unbound =
        UnboundKey::new(&AES_256_GCM, key.as_ref()).map_err(|_| AppError::BackupInvalid)?;
    let mut ciphertext = payload.to_vec();
    LessSafeKey::new(unbound)
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&header),
            &mut ciphertext,
        )
        .map_err(|_| AppError::BackupInvalid)?;
    let mut output = header;
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

fn decrypt(encrypted: &[u8], password: &[u8]) -> Result<Vec<u8>, AppError> {
    if encrypted.len() < HEADER_BYTES + TAG_BYTES {
        return Err(AppError::BackupInvalid);
    }
    let header = &encrypted[..HEADER_BYTES];
    let parsed = parse_header(header)?;
    if parsed.cipher_len > MAX_BACKUP_BYTES
        || parsed.cipher_len as usize != encrypted.len() - HEADER_BYTES
    {
        return Err(AppError::BackupInvalid);
    }
    let mut key = Zeroizing::new([0_u8; 32]);
    derive_key(password, &parsed.salt, &mut key)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, key.as_ref()).map_err(|_| AppError::BackupInvalid)?;
    let mut ciphertext = encrypted[HEADER_BYTES..].to_vec();
    let plaintext = LessSafeKey::new(unbound)
        .open_in_place(
            Nonce::assume_unique_for_key(parsed.nonce),
            Aad::from(header),
            &mut ciphertext,
        )
        .map_err(|_| AppError::BackupAuthenticationFailed)?;
    Ok(plaintext.to_vec())
}

fn derive_key(
    password: &[u8],
    salt: &[u8; SALT_BYTES],
    output: &mut [u8; 32],
) -> Result<(), AppError> {
    let params = Params::new(KDF_MEMORY_KIB, KDF_ITERATIONS, KDF_LANES, Some(32))
        .map_err(|_| AppError::BackupInvalid)?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, output)
        .map_err(|_| AppError::BackupInvalid)
}

fn encode_header(salt: &[u8; SALT_BYTES], nonce: &[u8; NONCE_BYTES], cipher_len: u64) -> Vec<u8> {
    let mut header = Vec::with_capacity(HEADER_BYTES);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&ENVELOPE_VERSION.to_le_bytes());
    header.extend_from_slice(&KDF_MEMORY_KIB.to_le_bytes());
    header.extend_from_slice(&KDF_ITERATIONS.to_le_bytes());
    header.extend_from_slice(&KDF_LANES.to_le_bytes());
    header.extend_from_slice(salt);
    header.extend_from_slice(nonce);
    header.extend_from_slice(&cipher_len.to_le_bytes());
    header
}

struct ParsedHeader {
    salt: [u8; SALT_BYTES],
    nonce: [u8; NONCE_BYTES],
    cipher_len: u64,
}

fn parse_header(header: &[u8]) -> Result<ParsedHeader, AppError> {
    if header.len() != HEADER_BYTES || &header[..MAGIC.len()] != MAGIC {
        return Err(AppError::BackupInvalid);
    }
    let mut offset = MAGIC.len();
    let version = read_u16(header, &mut offset)?;
    if version != ENVELOPE_VERSION {
        return Err(AppError::BackupSchemaUnsupported);
    }
    let memory = read_u32(header, &mut offset)?;
    let iterations = read_u32(header, &mut offset)?;
    let lanes = read_u32(header, &mut offset)?;
    if memory != KDF_MEMORY_KIB || iterations != KDF_ITERATIONS || lanes != KDF_LANES {
        return Err(AppError::BackupInvalid);
    }
    let mut salt = [0_u8; SALT_BYTES];
    salt.copy_from_slice(&header[offset..offset + SALT_BYTES]);
    offset += SALT_BYTES;
    let mut nonce = [0_u8; NONCE_BYTES];
    nonce.copy_from_slice(&header[offset..offset + NONCE_BYTES]);
    offset += NONCE_BYTES;
    let cipher_len = read_u64(header, &mut offset)?;
    Ok(ParsedHeader {
        salt,
        nonce,
        cipher_len,
    })
}

fn read_u16(bytes: &[u8], offset: &mut usize) -> Result<u16, AppError> {
    let value = bytes
        .get(*offset..*offset + 2)
        .ok_or(AppError::BackupInvalid)?;
    *offset += 2;
    Ok(u16::from_le_bytes(
        value.try_into().map_err(|_| AppError::BackupInvalid)?,
    ))
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, AppError> {
    let value = bytes
        .get(*offset..*offset + 4)
        .ok_or(AppError::BackupInvalid)?;
    *offset += 4;
    Ok(u32::from_le_bytes(
        value.try_into().map_err(|_| AppError::BackupInvalid)?,
    ))
}

fn read_u64(bytes: &[u8], offset: &mut usize) -> Result<u64, AppError> {
    let value = bytes
        .get(*offset..*offset + 8)
        .ok_or(AppError::BackupInvalid)?;
    *offset += 8;
    Ok(u64::from_le_bytes(
        value.try_into().map_err(|_| AppError::BackupInvalid)?,
    ))
}

fn parse_zip(payload: &[u8]) -> Result<DecryptedBackup, AppError> {
    if payload.len() as u64 > MAX_EXPANDED_BYTES {
        return Err(AppError::BackupTooLarge);
    }
    let mut archive = ZipArchive::new(Cursor::new(payload)).map_err(|_| AppError::BackupInvalid)?;
    if archive.is_empty() || archive.len() > MAX_ENTRIES + 1 {
        return Err(AppError::BackupInvalid);
    }
    let mut files = HashMap::new();
    let mut seen = HashSet::new();
    let mut manifest_bytes = None;
    let mut expanded = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| AppError::BackupInvalid)?;
        let name = entry.name().to_owned();
        validate_archive_path(&name)?;
        if !seen.insert(name.clone()) || entry.is_dir() || is_link(entry.unix_mode()) {
            return Err(AppError::BackupInvalid);
        }
        let limit = if name == "manifest.json" {
            MAX_MANIFEST_BYTES
        } else {
            MAX_ENTRY_BYTES
        };
        if entry.size() > limit {
            return Err(AppError::BackupTooLarge);
        }
        expanded = expanded
            .checked_add(entry.size())
            .ok_or(AppError::BackupTooLarge)?;
        if expanded > MAX_EXPANDED_BYTES {
            return Err(AppError::BackupTooLarge);
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        if name == "manifest.json" {
            manifest_bytes = Some(bytes);
        } else {
            files.insert(name, bytes);
        }
    }
    let manifest: BackupManifest =
        serde_json::from_slice(manifest_bytes.as_deref().ok_or(AppError::BackupInvalid)?)
            .map_err(|_| AppError::BackupInvalid)?;
    validate_manifest(&manifest, &files)?;
    Ok(DecryptedBackup { manifest, files })
}

fn validate_manifest(
    manifest: &BackupManifest,
    files: &HashMap<String, Vec<u8>>,
) -> Result<(), AppError> {
    if manifest.schema_version != MANIFEST_VERSION {
        return Err(AppError::BackupSchemaUnsupported);
    }
    if manifest.entries.len() != files.len() || manifest.entries.len() > MAX_ENTRIES {
        return Err(AppError::BackupInvalid);
    }
    let mut seen = HashSet::new();
    for entry in &manifest.entries {
        if !seen.insert(&entry.path) || !is_allowed_path(&entry.path) {
            return Err(AppError::BackupInvalid);
        }
        let bytes = files.get(&entry.path).ok_or(AppError::BackupInvalid)?;
        if entry.size != bytes.len() as u64
            || entry.sha256 != format!("{:x}", Sha256::digest(bytes))
            || entry.logical_type != logical_type(&entry.path)
        {
            return Err(AppError::BackupInvalid);
        }
    }
    for required in [
        "config/settings.json",
        "runtime-control/network-settings.json",
        "runtime-control/tun-settings.json",
        "runtime-control/selections.json",
        "runtime-control/routing-overrides.json",
        "profiles/index.json",
    ] {
        if !files.contains_key(required) {
            return Err(AppError::BackupInvalid);
        }
    }
    Ok(())
}

fn validate_archive_path(name: &str) -> Result<(), AppError> {
    if name.len() > 128 || name.contains('\\') || name.contains('%') {
        return Err(AppError::BackupInvalid);
    }
    let path = Path::new(name);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::BackupInvalid);
    }
    Ok(())
}

fn is_allowed_path(path: &str) -> bool {
    if matches!(
        path,
        "config/settings.json"
            | "runtime-control/network-settings.json"
            | "runtime-control/tun-settings.json"
            | "runtime-control/selections.json"
            | "runtime-control/routing-overrides.json"
            | "runtime-control/proxy-chains.json"
            | "profiles/index.json"
    ) {
        return true;
    }
    let parts = path.split('/').collect::<Vec<_>>();
    parts.len() == 3
        && parts[0] == "profiles"
        && Uuid::parse_str(parts[1]).is_ok()
        && matches!(parts[2], "private.json" | "source.yaml" | "composite.json")
}

fn is_link(mode: Option<u32>) -> bool {
    mode.is_some_and(|mode| mode & 0o170000 == 0o120000)
}

fn preview_from(
    manifest: &BackupManifest,
    files: &HashMap<String, Vec<u8>>,
) -> Result<BackupRestorePreview, AppError> {
    let profile_index: serde_json::Value = serde_json::from_slice(
        files
            .get("profiles/index.json")
            .ok_or(AppError::BackupInvalid)?,
    )
    .map_err(|_| AppError::BackupInvalid)?;
    let overrides: serde_json::Value = serde_json::from_slice(
        files
            .get("runtime-control/routing-overrides.json")
            .ok_or(AppError::BackupInvalid)?,
    )
    .map_err(|_| AppError::BackupInvalid)?;
    Ok(BackupRestorePreview {
        schema_version: manifest.schema_version,
        app_version: manifest.app_version.clone(),
        created_at: manifest.created_at,
        profile_count: profile_index["profiles"].as_array().map_or(0, Vec::len),
        rule_count: overrides["rules"].as_array().map_or(0, Vec::len),
        setting_file_count: manifest
            .entries
            .iter()
            .filter(|entry| entry.logical_type == "settings")
            .count(),
        compatible: manifest.schema_version == MANIFEST_VERSION,
        replaces: vec![
            "application_settings".into(),
            "network_and_dns".into(),
            "tun_intent".into(),
            "profiles".into(),
            "routing_overrides".into(),
            "proxy_selections".into(),
        ],
    })
}

fn validate_password(password: &str) -> Result<(), AppError> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        Err(AppError::BackupAuthenticationFailed)
    } else {
        Ok(())
    }
}

fn validate_destination(path: &Path) -> Result<(), AppError> {
    if path.extension().and_then(|value| value.to_str()) != Some("cltbak")
        || path.file_name().is_none()
        || path.exists()
        || path.parent().is_none_or(|parent| !parent.is_dir())
    {
        Err(AppError::BackupDestinationInvalid)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_backup_candidate_migrates_global_agents_before_profiles_load() {
        let root = tempfile::tempdir().unwrap();
        let settings_path = root.path().join("config/settings.json");
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(&settings_path, br#"{"version":1,"language":"en"}"#).unwrap();
        let profile_root = root.path().join("profiles");
        let mut profiles = ProfileService::load(profile_root.clone()).unwrap();
        profiles
            .create_subscription("Legacy", "https://example.com/sub", 60, Utc::now())
            .unwrap();
        let index_path = profile_root.join("index.json");
        let mut index: serde_json::Value =
            serde_json::from_slice(&fs::read(&index_path).unwrap()).unwrap();
        index["profiles"][0]["subscription_user_agent"] = serde_json::json!("legacy-backup/1");
        fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();

        validate_candidate(root.path()).unwrap();
        let settings = SettingsRepository::load(settings_path).unwrap().get();
        assert_eq!(settings.version, 2);
        assert_eq!(settings.language, crate::settings::Language::En);
        assert_eq!(
            settings.subscription_user_agents.last().unwrap(),
            "legacy-backup/1"
        );
        assert!(!fs::read_to_string(index_path)
            .unwrap()
            .contains("subscription_user_agent"));
    }

    #[test]
    fn encryption_round_trip_is_randomized_and_authenticated() {
        let first = encrypt(b"private payload", b"correct horse").unwrap();
        let second = encrypt(b"private payload", b"correct horse").unwrap();
        assert_ne!(first, second);
        assert_eq!(
            decrypt(&first, b"correct horse").unwrap(),
            b"private payload"
        );
        assert!(matches!(
            decrypt(&first, b"wrong"),
            Err(AppError::BackupAuthenticationFailed)
        ));
        let mut tampered = first;
        *tampered.last_mut().unwrap() ^= 1;
        assert!(matches!(
            decrypt(&tampered, b"correct horse"),
            Err(AppError::BackupAuthenticationFailed)
        ));
    }

    #[test]
    fn header_rejects_unknown_or_expensive_parameters_before_kdf() {
        let mut encrypted = encrypt(b"payload", b"password").unwrap();
        encrypted[MAGIC.len()] = 2;
        assert!(matches!(
            decrypt(&encrypted, b"password"),
            Err(AppError::BackupSchemaUnsupported)
        ));
        let mut encrypted = encrypt(b"payload", b"password").unwrap();
        let memory_offset = MAGIC.len() + 2;
        encrypted[memory_offset..memory_offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decrypt(&encrypted, b"password"),
            Err(AppError::BackupInvalid)
        ));
    }

    #[test]
    fn allowlist_rejects_runtime_secrets_and_traversal() {
        assert!(is_allowed_path("config/settings.json"));
        assert!(!is_allowed_path("runtime/active.yaml"));
        assert!(!is_allowed_path("data/controller.secret"));
        assert!(validate_archive_path("../secret").is_err());
        assert!(validate_archive_path("profiles%2fsecret").is_err());
    }

    #[test]
    fn legacy_proxy_chains_file_remains_allowed_and_ignored_during_validation() {
        assert!(is_allowed_path("runtime-control/proxy-chains.json"));
        let root = tempfile::tempdir().unwrap();
        let settings_path = root.path().join("config/settings.json");
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(&settings_path, br#"{"version":2,"language":"en"}"#).unwrap();
        ProfileService::load(root.path().join("profiles")).unwrap();
        validate_candidate(root.path()).unwrap();

        let runtime_control = root.path().join("runtime-control");
        fs::create_dir_all(&runtime_control).unwrap();
        fs::write(
            runtime_control.join("proxy-chains.json"),
            br#"{"schema_version":1,"revision":1,"definitions":[]}"#,
        )
        .unwrap();
        validate_candidate(root.path()).unwrap();
    }
}
