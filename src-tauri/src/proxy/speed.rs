use std::{
    io::Read,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use reqwest::{blocking::Client, redirect::Policy, Url};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::error::AppError;

pub(crate) const MIN_DOWNLOAD_BYTES: u64 = 1024 * 1024;
pub(crate) const MAX_DOWNLOAD_BYTES: u64 = 20 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: usize = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SpeedTestKind {
    Download,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SpeedTestPhase {
    Starting,
    Running,
    Completed,
    Cancelled,
    Failed,
    Invalidated,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SpeedTestJobDto {
    pub(crate) job_id: Uuid,
    pub(crate) kind: SpeedTestKind,
    pub(crate) phase: SpeedTestPhase,
    pub(crate) elapsed_ms: u64,
    pub(crate) transferred_bytes: u64,
    pub(crate) bytes_per_second: Option<u64>,
    pub(crate) error_code: Option<&'static str>,
}

pub(crate) struct ValidatedSpeedTestUrl {
    url: Url,
    host: String,
    addresses: Vec<SocketAddr>,
}

struct ActiveSpeedTest {
    job: SpeedTestJobDto,
    cancellation: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct SpeedTestRegistry {
    active: Option<ActiveSpeedTest>,
    last: Option<SpeedTestJobDto>,
}

impl SpeedTestRegistry {
    pub(crate) fn begin(&mut self) -> Result<(Uuid, Arc<AtomicBool>), AppError> {
        if self.active.is_some() {
            return Err(AppError::SpeedTestInProgress);
        }
        let job_id = Uuid::new_v4();
        let cancellation = Arc::new(AtomicBool::new(false));
        self.active = Some(ActiveSpeedTest {
            job: SpeedTestJobDto {
                job_id,
                kind: SpeedTestKind::Download,
                phase: SpeedTestPhase::Starting,
                elapsed_ms: 0,
                transferred_bytes: 0,
                bytes_per_second: None,
                error_code: None,
            },
            cancellation: cancellation.clone(),
        });
        Ok((job_id, cancellation))
    }

    pub(crate) fn update(&mut self, job: SpeedTestJobDto) {
        if let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.job.job_id == job.job_id)
        {
            active.job = job;
        }
    }

    pub(crate) fn finish(&mut self, job: SpeedTestJobDto) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.job.job_id == job.job_id)
        {
            self.active = None;
            self.last = Some(job);
        }
    }

    pub(crate) fn cancel(&self, job_id: Uuid) -> Result<(), AppError> {
        let active = self
            .active
            .as_ref()
            .filter(|active| active.job.job_id == job_id)
            .ok_or(AppError::SpeedTestJobNotFound)?;
        active.cancellation.store(true, Ordering::Release);
        Ok(())
    }

    pub(crate) fn cancel_all(&self) {
        if let Some(active) = &self.active {
            active.cancellation.store(true, Ordering::Release);
        }
    }

    pub(crate) fn status(&self) -> Option<SpeedTestJobDto> {
        self.active
            .as_ref()
            .map(|active| active.job.clone())
            .or_else(|| self.last.clone())
    }
}

pub(crate) fn cancel_speed_tests_from_app(app: &AppHandle) -> Result<(), AppError> {
    app.state::<Mutex<SpeedTestRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .cancel_all();
    Ok(())
}

pub(crate) fn validate_speed_test_url(value: &str) -> Result<ValidatedSpeedTestUrl, AppError> {
    let url = Url::parse(value).map_err(|_| AppError::SpeedTestUrlInvalid)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port_or_known_default() != Some(443)
    {
        return Err(AppError::SpeedTestUrlInvalid);
    }
    let host = url
        .host_str()
        .ok_or(AppError::SpeedTestUrlInvalid)?
        .to_owned();
    let addresses = (host.as_str(), 443)
        .to_socket_addrs()
        .map_err(|_| AppError::SpeedTestUrlInvalid)?
        .collect::<Vec<_>>();
    if !resolved_addresses_are_safe(&addresses) {
        return Err(AppError::SpeedTestUrlInvalid);
    }
    Ok(ValidatedSpeedTestUrl {
        url,
        host,
        addresses,
    })
}

pub(crate) fn run_download_speed_test<F>(
    initial_url: ValidatedSpeedTestUrl,
    max_bytes: u64,
    cancellation: &AtomicBool,
    mut progress: F,
) -> Result<(u64, u64, u64), AppError>
where
    F: FnMut(u64, u64, u64),
{
    if !(MIN_DOWNLOAD_BYTES..=MAX_DOWNLOAD_BYTES).contains(&max_bytes) {
        return Err(AppError::SpeedTestUrlInvalid);
    }
    let start = Instant::now();
    let mut url = initial_url;
    for redirect_count in 0..=MAX_REDIRECTS {
        if cancellation.load(Ordering::Acquire) {
            return Err(AppError::SpeedTestCancelled);
        }
        let client = client_for(&url)?;
        let mut response = client.get(url.url.clone()).send().map_err(|error| {
            if error.is_timeout() {
                AppError::SpeedTestTimeout
            } else {
                AppError::ControllerUnavailable
            }
        })?;
        if response.status().is_redirection() {
            if redirect_count == MAX_REDIRECTS {
                return Err(AppError::SpeedTestUrlInvalid);
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(AppError::SpeedTestUrlInvalid)?;
            url = validate_speed_test_url(
                url.url
                    .join(location)
                    .map_err(|_| AppError::SpeedTestUrlInvalid)?
                    .as_str(),
            )?;
            continue;
        }
        if !response.status().is_success() {
            return Err(AppError::ControllerUnavailable);
        }
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes.saturating_mul(4))
        {
            return Err(AppError::SpeedTestUrlInvalid);
        }
        let mut transferred = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        while transferred < max_bytes && start.elapsed() < DOWNLOAD_TIMEOUT {
            if cancellation.load(Ordering::Acquire) {
                return Err(AppError::SpeedTestCancelled);
            }
            let remaining = usize::try_from((max_bytes - transferred).min(buffer.len() as u64))
                .map_err(|_| AppError::SpeedTestUrlInvalid)?;
            let read = response
                .read(&mut buffer[..remaining])
                .map_err(|_| AppError::ControllerUnavailable)?;
            if read == 0 {
                break;
            }
            transferred = transferred.saturating_add(read as u64);
            let elapsed_ms = u64::try_from(start.elapsed().as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            let bytes_per_second = transferred.saturating_mul(1000) / elapsed_ms;
            progress(transferred, elapsed_ms, bytes_per_second);
        }
        let elapsed_ms = u64::try_from(start.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        if transferred == 0 {
            return Err(AppError::ControllerUnavailable);
        }
        return Ok((
            transferred,
            elapsed_ms,
            transferred.saturating_mul(1000) / elapsed_ms,
        ));
    }
    Err(AppError::SpeedTestUrlInvalid)
}

fn client_for(target: &ValidatedSpeedTestUrl) -> Result<Client, AppError> {
    Client::builder()
        .proxy(
            reqwest::Proxy::all("socks5://127.0.0.1:7890")
                .map_err(|_| AppError::SpeedTestUrlInvalid)?,
        )
        .resolve_to_addrs(&target.host, &target.addresses)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|_| AppError::SpeedTestUrlInvalid)
}

fn unsafe_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_broadcast()
                || address.is_documentation()
                || address.is_unspecified()
                || address.is_multicast()
                || address.octets()[0] == 0
        }
        IpAddr::V6(address) => {
            address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || (address.segments()[0] & 0xfe00) == 0xfc00
                || (address.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn resolved_addresses_are_safe(addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty() && !addresses.iter().any(|address| unsafe_ip(address.ip()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_schemes_credentials_fragments_ports_and_addresses() {
        for url in [
            "http://example.com/file",
            "https://user@example.com/file",
            "https://example.com:8443/file",
            "https://example.com/file#fragment",
            "https://127.0.0.1/file",
            "https://[::1]/file",
            "https://169.254.1.1/file",
        ] {
            assert!(validate_speed_test_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn registry_allows_only_one_active_download_and_cancels_it() {
        let mut registry = SpeedTestRegistry::default();
        let (id, cancellation) = registry.begin().unwrap();
        assert!(matches!(
            registry.begin(),
            Err(AppError::SpeedTestInProgress)
        ));
        registry.cancel(id).unwrap();
        assert!(cancellation.load(Ordering::Acquire));
    }

    #[test]
    fn rejects_mixed_public_and_private_dns_results() {
        let addresses = [
            "93.184.216.34:443".parse::<SocketAddr>().unwrap(),
            "127.0.0.1:443".parse::<SocketAddr>().unwrap(),
        ];
        assert!(!resolved_addresses_are_safe(&addresses));
    }
}
