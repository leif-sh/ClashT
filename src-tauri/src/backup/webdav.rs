use std::{fs, io::Read, path::Path, time::Duration};

use chrono::{DateTime, Utc};
use regex::Regex;
use reqwest::{blocking::Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{error::AppError, profile::storage::atomic_write};

const SETTINGS_SCHEMA: u16 = 1;
const MAX_TRANSFER: u64 = 64 * 1024 * 1024;
const MAX_LIST: usize = 100;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebDavSettings {
    pub schema_version: u16,
    pub service_url: String,
    pub username: String,
    pub remote_directory: String,
    pub credential_target_id: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct WebDavSnapshot {
    pub name: String,
    pub size: Option<u64>,
    pub created_at: Option<DateTime<Utc>>,
}

pub(crate) fn load(path: &Path) -> Result<Option<WebDavSettings>, AppError> {
    match fs::read(path) {
        Ok(bytes) => {
            let settings: WebDavSettings =
                serde_json::from_slice(&bytes).map_err(|_| AppError::BackupInvalid)?;
            validate(&settings)?;
            Ok(Some(settings))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn save(
    path: &Path,
    mut settings: WebDavSettings,
    password: Option<Zeroizing<String>>,
) -> Result<WebDavSettings, AppError> {
    settings.schema_version = SETTINGS_SCHEMA;
    if settings.credential_target_id.is_empty() {
        settings.credential_target_id = format!("clashT-webdav-{}", Uuid::new_v4());
    }
    validate(&settings)?;
    if let Some(password) = password {
        write_credential(
            &settings.credential_target_id,
            &settings.username,
            &password,
        )?;
    }
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|_| AppError::BackupInvalid)?;
    atomic_write(path, &bytes)?;
    Ok(settings)
}

pub(crate) fn test(settings: &WebDavSettings) -> Result<(), AppError> {
    let (client, password) = client(settings)?;
    let response = request(
        &client,
        settings,
        &password,
        Method::from_bytes(b"PROPFIND").unwrap(),
        None,
        None,
    )?
    .header("Depth", "0")
    .send()
    .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(response.status())
}

pub(crate) fn list(settings: &WebDavSettings) -> Result<Vec<WebDavSnapshot>, AppError> {
    let (client, password) = client(settings)?;
    let response = request(
        &client,
        settings,
        &password,
        Method::from_bytes(b"PROPFIND").unwrap(),
        None,
        None,
    )?
    .header("Depth", "1")
    .send()
    .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(response.status())?;
    let body = bounded_body(response)?;
    let text = String::from_utf8(body).map_err(|_| AppError::BackupInvalid)?;
    let pattern = Regex::new(
        r"(?i)<(?:[^:>]+:)?href>[^<]*/(clasht-[0-9TZ-]+-[0-9a-f-]+\.cltbak)</(?:[^:>]+:)?href>",
    )
    .map_err(|_| AppError::BackupInvalid)?;
    let mut names = pattern
        .captures_iter(&text)
        .filter_map(|capture| capture.get(1).map(|value| value.as_str().to_owned()))
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    names.reverse();
    names.truncate(MAX_LIST);
    Ok(names
        .into_iter()
        .map(|name| WebDavSnapshot {
            name,
            size: None,
            created_at: None,
        })
        .collect())
}

pub(crate) fn upload(settings: &WebDavSettings, source: &Path) -> Result<WebDavSnapshot, AppError> {
    let bytes = fs::read(source)?;
    if bytes.len() as u64 > MAX_TRANSFER || !bytes.starts_with(super::MAGIC) {
        return Err(AppError::BackupInvalid);
    }
    let name = format!(
        "clasht-{}-{}.cltbak",
        Utc::now().format("%Y-%m-%dT%H%M%SZ"),
        Uuid::new_v4()
    );
    let temporary = format!("{name}.part");
    let (client, password) = client(settings)?;
    let response = request(
        &client,
        settings,
        &password,
        Method::PUT,
        Some(&temporary),
        Some(bytes),
    )?
    .send()
    .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(response.status())?;
    let destination = remote_url(settings, Some(&name))?;
    let moved = request(
        &client,
        settings,
        &password,
        Method::from_bytes(b"MOVE").unwrap(),
        Some(&temporary),
        None,
    )?
    .header("Destination", destination.as_str())
    .send()
    .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(moved.status())?;
    for expired in list(settings)?.into_iter().skip(10) {
        delete(settings, &expired.name)?;
    }
    Ok(WebDavSnapshot {
        name,
        size: Some(fs::metadata(source)?.len()),
        created_at: Some(Utc::now()),
    })
}

pub(crate) fn download(
    settings: &WebDavSettings,
    name: &str,
    destination: &Path,
) -> Result<(), AppError> {
    validate_name(name)?;
    if destination.exists() || destination.parent().is_none_or(|parent| !parent.is_dir()) {
        return Err(AppError::BackupDestinationInvalid);
    }
    let (client, password) = client(settings)?;
    let response = request(&client, settings, &password, Method::GET, Some(name), None)?
        .send()
        .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(response.status())?;
    let bytes = bounded_body(response)?;
    if !bytes.starts_with(super::MAGIC) {
        return Err(AppError::BackupInvalid);
    }
    atomic_write(destination, &bytes)
}

pub(crate) fn delete(settings: &WebDavSettings, name: &str) -> Result<(), AppError> {
    validate_name(name)?;
    let (client, password) = client(settings)?;
    let response = request(
        &client,
        settings,
        &password,
        Method::DELETE,
        Some(name),
        None,
    )?
    .send()
    .map_err(|_| AppError::BackupRestoreFailed)?;
    accepted(response.status())
}

fn client(settings: &WebDavSettings) -> Result<(Client, Zeroizing<String>), AppError> {
    validate(settings)?;
    let password = Zeroizing::new(read_credential(&settings.credential_target_id)?);
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| AppError::BackupRestoreFailed)?;
    Ok((client, password))
}

fn request(
    client: &Client,
    settings: &WebDavSettings,
    password: &str,
    method: Method,
    name: Option<&str>,
    body: Option<Vec<u8>>,
) -> Result<reqwest::blocking::RequestBuilder, AppError> {
    let url = remote_url(settings, name)?;
    let mut request = client
        .request(method, url)
        .basic_auth(&settings.username, Some(password));
    if let Some(body) = body {
        request = request.body(body);
    }
    Ok(request)
}

fn remote_url(settings: &WebDavSettings, name: Option<&str>) -> Result<Url, AppError> {
    if let Some(name) = name {
        validate_name(name)?;
    }
    let mut url = Url::parse(&settings.service_url).map_err(|_| AppError::BackupInvalid)?;
    let mut path = url.path().trim_end_matches('/').to_owned();
    path.push('/');
    path.push_str(settings.remote_directory.trim_matches('/'));
    path.push('/');
    if let Some(name) = name {
        path.push_str(name);
    }
    url.set_path(&path);
    Ok(url)
}

fn validate(settings: &WebDavSettings) -> Result<(), AppError> {
    let url = Url::parse(&settings.service_url).map_err(|_| AppError::BackupInvalid)?;
    if settings.schema_version != SETTINGS_SCHEMA
        || url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || settings.username.is_empty()
        || settings.username.len() > 256
        || settings.remote_directory.is_empty()
        || settings.remote_directory.len() > 128
        || settings.remote_directory.contains("..")
        || settings.remote_directory.contains('%')
    {
        return Err(AppError::BackupInvalid);
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if name.len() > 128
        || !name.starts_with("clasht-")
        || !name.ends_with(".cltbak")
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains('%')
    {
        Err(AppError::BackupInvalid)
    } else {
        Ok(())
    }
}

fn accepted(status: StatusCode) -> Result<(), AppError> {
    if status.is_success() || status == StatusCode::MULTI_STATUS {
        Ok(())
    } else {
        Err(AppError::BackupRestoreFailed)
    }
}

fn bounded_body(response: reqwest::blocking::Response) -> Result<Vec<u8>, AppError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_TRANSFER)
    {
        return Err(AppError::BackupTooLarge);
    }
    let mut bytes = Vec::new();
    response.take(MAX_TRANSFER + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_TRANSFER {
        Err(AppError::BackupTooLarge)
    } else {
        Ok(bytes)
    }
}

#[cfg(windows)]
fn write_credential(target: &str, username: &str, password: &str) -> Result<(), AppError> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let mut target = target.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut username = username.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut blob = password
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
    credential.Type = CRED_TYPE_GENERIC;
    credential.TargetName = target.as_mut_ptr();
    credential.UserName = username.as_mut_ptr();
    credential.CredentialBlobSize = blob.len() as u32;
    credential.CredentialBlob = blob.as_mut_ptr();
    credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
    let result = unsafe { CredWriteW(&credential, 0) };
    blob.fill(0);
    if result == 0 {
        Err(AppError::BackupRestoreFailed)
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn read_credential(target: &str) -> Result<String, AppError> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let target = target.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut pointer: *mut CREDENTIALW = std::ptr::null_mut();
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pointer) } == 0
        || pointer.is_null()
    {
        return Err(AppError::BackupRestoreFailed);
    }
    let credential = unsafe { &*pointer };
    let bytes = unsafe {
        std::slice::from_raw_parts(
            credential.CredentialBlob,
            credential.CredentialBlobSize as usize,
        )
    };
    let words = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let password = String::from_utf16(&words).map_err(|_| AppError::BackupRestoreFailed);
    unsafe { CredFree(pointer.cast()) };
    password
}

#[cfg(not(windows))]
fn write_credential(_: &str, _: &str, _: &str) -> Result<(), AppError> {
    Err(AppError::BackupRestoreFailed)
}
#[cfg(not(windows))]
fn read_credential(_: &str) -> Result<String, AppError> {
    Err(AppError::BackupRestoreFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_insecure_or_credentialed_urls_and_unsafe_names() {
        let base = WebDavSettings {
            schema_version: 1,
            service_url: "https://dav.example.com/base".into(),
            username: "user".into(),
            remote_directory: "clasht".into(),
            credential_target_id: "target".into(),
        };
        assert!(validate(&base).is_ok());
        let mut invalid = base.clone();
        invalid.service_url = "http://dav.example.com".into();
        assert!(validate(&invalid).is_err());
        assert!(validate_name("../secret.cltbak").is_err());
    }
}
