use std::{
    fmt, fs,
    io::Read,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use reqwest::{
    blocking::{Client, Response},
    header::{HeaderMap, HeaderValue, USER_AGENT},
    redirect, StatusCode,
};

use crate::{
    error::{AppError, SubscriptionFailureClass},
    profile::{
        base64_subscription::normalize_subscription_payload, model::SubscriptionUsage,
        redaction::mask_url,
    },
    system_proxy::{RegistryProxyBackend, WindowsProxyBackend},
};

pub(crate) const MAX_SUBSCRIPTION_BYTES: u64 = 10 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PROXY_PROBE_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug, Eq, PartialEq)]
struct DownloadRoute {
    label: &'static str,
    proxy_url: Option<String>,
}

struct DownloadFailure {
    error: AppError,
    reason: String,
    stop: bool,
}

pub(crate) struct SubscriptionDownload {
    pub(crate) body: Vec<u8>,
    pub(crate) usage: SubscriptionUsage,
    pub(crate) suggested_update_minutes: Option<u32>,
}

impl fmt::Debug for SubscriptionDownload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SubscriptionDownload")
            .field("body", &format_args!("[{} bytes]", self.body.len()))
            .field("usage", &self.usage)
            .field("suggested_update_minutes", &self.suggested_update_minutes)
            .finish()
    }
}

pub(crate) struct SubscriptionClient {
    client: Client,
}

impl SubscriptionClient {
    pub(crate) fn new() -> Result<Self, AppError> {
        Ok(Self {
            client: build_client(None)?,
        })
    }

    pub(crate) fn download<F>(
        &self,
        source_url: &str,
        user_agents: &[String],
        runtime_dir: &Path,
        validate: F,
    ) -> Result<SubscriptionDownload, AppError>
    where
        F: FnMut(&SubscriptionDownload) -> Result<(), AppError>,
    {
        self.download_ordered(
            source_url,
            user_agents,
            ordered_routes(local_proxy_url(runtime_dir), system_proxy_url()),
            Duration::from_secs(120),
            validate,
        )
    }

    #[cfg(test)]
    fn download_with_routes(
        &self,
        source_url: &str,
        user_agent: &str,
        routes: Vec<DownloadRoute>,
        _details: Vec<String>,
    ) -> Result<SubscriptionDownload, AppError> {
        self.download_ordered(
            source_url,
            &[user_agent.to_owned()],
            routes,
            Duration::from_secs(120),
            |_| Ok(()),
        )
    }

    fn download_ordered<F>(
        &self,
        source_url: &str,
        user_agents: &[String],
        routes: Vec<DownloadRoute>,
        budget: Duration,
        mut validate: F,
    ) -> Result<SubscriptionDownload, AppError>
    where
        F: FnMut(&SubscriptionDownload) -> Result<(), AppError>,
    {
        mask_url(source_url)?;
        if user_agents.is_empty() {
            return Err(AppError::InvalidSubscriptionUserAgent);
        }
        for user_agent in user_agents {
            validate_user_agent(user_agent)?;
        }
        let started = Instant::now();
        let mut details = Vec::new();
        let mut terminal_error = None;
        'agents: for (index, user_agent) in user_agents.iter().enumerate() {
            for route in &routes {
                let remaining = budget.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    details.push("subscription: total download budget exhausted".to_owned());
                    terminal_error = None;
                    break 'agents;
                }
                let client = match route.proxy_url.as_deref() {
                    Some(proxy_url) => match build_client(Some(proxy_url)) {
                        Ok(client) => client,
                        Err(_) => {
                            details.push(format!(
                                "UA {} / {}: HTTP client unavailable",
                                index + 1,
                                route.label
                            ));
                            continue;
                        }
                    },
                    None => self.client.clone(),
                };
                match download_with_client(
                    &client,
                    source_url,
                    user_agent,
                    remaining.min(REQUEST_TIMEOUT),
                ) {
                    Ok(download) => match validate(&download) {
                        Ok(()) => return Ok(download),
                        Err(
                            AppError::InvalidProfileYaml
                            | AppError::CoreConfigTestFailed(_)
                            | AppError::ImportFormatUnsupported,
                        ) => {
                            terminal_error = Some(AppError::SubscriptionUnavailable);
                            details.push(format!(
                                "UA {} / {}: content validation failed",
                                index + 1,
                                route.label
                            ));
                            continue;
                        }
                        Err(error) => return Err(error),
                    },
                    Err(failure) => {
                        details.push(format!(
                            "UA {} / {}: {}",
                            index + 1,
                            route.label,
                            failure.reason
                        ));
                        if failure.stop {
                            return Err(AppError::SubscriptionAttemptsFailed {
                                detail: details.join("; "),
                                retry_after: match failure.error {
                                    AppError::SubscriptionTemporaryRetry(seconds) => Some(seconds),
                                    _ => None,
                                },
                                failure: subscription_failure_class(&failure.error),
                            });
                        }
                        if !is_retryable(&failure.error) && terminal_error.is_none() {
                            terminal_error = Some(failure.error);
                        }
                    }
                }
            }
        }
        if details.is_empty() {
            details.push("subscription: no available route".to_owned());
        }
        Err(AppError::SubscriptionAttemptsFailed {
            detail: details.join("; "),
            retry_after: None,
            failure: terminal_error
                .as_ref()
                .map(subscription_failure_class)
                .unwrap_or(SubscriptionFailureClass::Temporary),
        })
    }
}

fn build_client(proxy_url: Option<&str>) -> Result<Client, AppError> {
    let policy = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.stop();
        }
        if matches!(attempt.url().scheme(), "http" | "https") {
            attempt.follow()
        } else {
            attempt.error("unsupported redirect scheme")
        }
    });
    let mut builder = Client::builder()
        .tls_backend_rustls()
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(policy);
    if let Some(proxy_url) = proxy_url {
        let proxy = reqwest::Proxy::all(proxy_url).map_err(|_| AppError::SubscriptionTemporary)?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|_| AppError::SubscriptionTemporary)
}

// 下载过程流式执行大小限制，避免服务端省略 Content-Length 时占用无界内存。
fn download_with_client(
    client: &Client,
    source_url: &str,
    user_agent: &str,
    timeout: Duration,
) -> Result<SubscriptionDownload, DownloadFailure> {
    let response = client
        .get(source_url)
        .header(USER_AGENT, user_agent)
        .timeout(timeout)
        .send()
        .map_err(classify_transport_error)?;
    let response = classify_status(response)?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_SUBSCRIPTION_BYTES)
    {
        return Err(DownloadFailure::new(
            AppError::SubscriptionTooLarge,
            "response exceeds 10 MiB",
        ));
    }

    let mut usage = response
        .headers()
        .get("subscription-userinfo")
        .and_then(|value| value.to_str().ok())
        .map(parse_subscription_userinfo)
        .unwrap_or_default();
    let suggested_update_minutes = parse_update_interval(response.headers());
    let body = read_limited(response)?;
    if body.is_empty() {
        return Err(DownloadFailure::new(
            AppError::SubscriptionEmpty,
            "response is empty",
        ));
    }
    let body = normalize_subscription_payload(&body)
        .map_err(|reason| DownloadFailure::new(AppError::SubscriptionUnavailable, reason))?;
    fill_usage_from_node_names(&mut usage, &body);

    Ok(SubscriptionDownload {
        body,
        usage,
        suggested_update_minutes,
    })
}

pub(crate) fn validate_user_agent(value: &str) -> Result<(), AppError> {
    if value != value.trim()
        || value.is_empty()
        || value.chars().count() > 256
        || HeaderValue::from_str(value).is_err()
        || value.chars().any(char::is_control)
    {
        return Err(AppError::InvalidSubscriptionUserAgent);
    }
    Ok(())
}

fn ordered_routes(local_proxy: Option<String>, system_proxy: Option<String>) -> Vec<DownloadRoute> {
    let mut routes = vec![DownloadRoute {
        label: "direct",
        proxy_url: None,
    }];
    if let Some(proxy_url) = local_proxy {
        routes.push(DownloadRoute {
            label: "core proxy",
            proxy_url: Some(proxy_url),
        });
    }
    if let Some(proxy_url) = system_proxy {
        if !routes
            .iter()
            .any(|route| route.proxy_url.as_ref() == Some(&proxy_url))
        {
            routes.push(DownloadRoute {
                label: "system proxy",
                proxy_url: Some(proxy_url),
            });
        }
    }
    routes
}

fn local_proxy_url(runtime_dir: &Path) -> Option<String> {
    let config = fs::read(runtime_dir.join("active.yaml")).ok()?;
    let document: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&config).ok()?;
    let port = document
        .get("mixed-port")
        .and_then(serde_yaml_ng::Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)?;
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    TcpStream::connect_timeout(&address.into(), PROXY_PROBE_TIMEOUT).ok()?;
    Some(format!("http://127.0.0.1:{port}"))
}

fn system_proxy_url() -> Option<String> {
    let snapshot = RegistryProxyBackend::current_user().read().ok()?;
    if !snapshot.proxy_enable {
        return None;
    }
    parse_proxy_server(snapshot.proxy_server.as_deref()?)
}

fn parse_proxy_server(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let selected = if value.contains('=') {
        ["https", "http"].into_iter().find_map(|wanted| {
            value.split(';').find_map(|entry| {
                let (scheme, address) = entry.split_once('=')?;
                scheme
                    .trim()
                    .eq_ignore_ascii_case(wanted)
                    .then(|| address.trim())
            })
        })?
    } else {
        value
    };
    if selected.starts_with("http://") || selected.starts_with("https://") {
        Some(selected.to_string())
    } else {
        Some(format!("http://{selected}"))
    }
}

impl DownloadFailure {
    fn new(error: AppError, reason: impl Into<String>) -> Self {
        Self {
            stop: matches!(
                error,
                AppError::SubscriptionTooLarge | AppError::SubscriptionTemporaryRetry(_)
            ),
            error,
            reason: reason.into(),
        }
    }
}

fn is_retryable(error: &AppError) -> bool {
    matches!(
        error,
        AppError::SubscriptionTemporary | AppError::SubscriptionTemporaryRetry(_)
    )
}

fn subscription_failure_class(error: &AppError) -> SubscriptionFailureClass {
    match error {
        AppError::SubscriptionAuthentication => SubscriptionFailureClass::Authentication,
        AppError::SubscriptionUnavailable => SubscriptionFailureClass::Unavailable,
        AppError::SubscriptionTooLarge => SubscriptionFailureClass::TooLarge,
        AppError::SubscriptionEmpty => SubscriptionFailureClass::Empty,
        _ => SubscriptionFailureClass::Temporary,
    }
}

fn classify_transport_error(error: reqwest::Error) -> DownloadFailure {
    if error.is_redirect() {
        DownloadFailure::new(AppError::SubscriptionUnavailable, "redirect was rejected")
    } else if error.is_timeout() {
        DownloadFailure::new(AppError::SubscriptionTemporary, "request timed out")
    } else if error.is_connect() {
        DownloadFailure::new(AppError::SubscriptionTemporary, "connection failed")
    } else {
        DownloadFailure::new(AppError::SubscriptionTemporary, "transport failed")
    }
}

fn classify_status(response: Response) -> Result<Response, DownloadFailure> {
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(DownloadFailure::new(
            AppError::SubscriptionAuthentication,
            format!("HTTP {}", response.status()),
        )),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(DownloadFailure::new(
            AppError::SubscriptionUnavailable,
            format!("HTTP {}", response.status()),
        )),
        StatusCode::REQUEST_TIMEOUT => Err(DownloadFailure::new(
            AppError::SubscriptionTemporary,
            format!("HTTP {}", response.status()),
        )),
        StatusCode::TOO_MANY_REQUESTS => match parse_retry_after(response.headers()) {
            Some(seconds) => Err(DownloadFailure::new(
                AppError::SubscriptionTemporaryRetry(seconds),
                "HTTP 429",
            )),
            None => Err(DownloadFailure {
                error: AppError::SubscriptionTemporary,
                reason: "HTTP 429".to_owned(),
                stop: true,
            }),
        },
        status if status.is_server_error() => Err(DownloadFailure::new(
            AppError::SubscriptionTemporary,
            format!("HTTP {status}"),
        )),
        _ => Err(DownloadFailure::new(
            AppError::SubscriptionUnavailable,
            format!("HTTP {}", response.status()),
        )),
    }
}

fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds <= 6 * 60 * 60)
}

fn read_limited(mut response: Response) -> Result<Vec<u8>, DownloadFailure> {
    let mut bytes = Vec::new();
    response
        .by_ref()
        .take(MAX_SUBSCRIPTION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            DownloadFailure::new(AppError::SubscriptionTemporary, "response body read failed")
        })?;
    if bytes.len() as u64 > MAX_SUBSCRIPTION_BYTES {
        Err(DownloadFailure::new(
            AppError::SubscriptionTooLarge,
            "response exceeds 10 MiB",
        ))
    } else {
        Ok(bytes)
    }
}

pub(crate) fn parse_subscription_userinfo(value: &str) -> SubscriptionUsage {
    let mut usage = SubscriptionUsage::default();
    for field in value.split(';') {
        let Some((name, raw_value)) = field.trim().split_once('=') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "upload" => usage.upload = raw_value.trim().parse().ok(),
            "download" => usage.download = raw_value.trim().parse().ok(),
            "total" => usage.total = raw_value.trim().parse().ok(),
            "expire" => {
                usage.expires_label = (raw_value.trim() == "0").then(|| "unlimited".into());
                usage.expires_at = raw_value
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|timestamp| *timestamp > 0)
                    .and_then(|timestamp| DateTime::<Utc>::from_timestamp(timestamp, 0));
            }
            _ => {}
        }
    }
    usage
}

// 节点备注仅用于补齐缺失的套餐信息；不推测日期的年份或把剩余量伪装成总量。
fn fill_usage_from_node_names(usage: &mut SubscriptionUsage, body: &[u8]) {
    use regex::Regex;
    use serde_yaml_ng::Value;
    use std::sync::OnceLock;

    static REMAINING: OnceLock<Regex> = OnceLock::new();
    static EXPIRY: OnceLock<Regex> = OnceLock::new();
    let remaining = REMAINING.get_or_init(|| Regex::new(
        r"(?i)(?:剩余流量|流量剩余|remaining\s+(?:traffic|data))\s*[:：]?\s*(\d+(?:\.\d+)?\s*(?:[KMGT](?:i?B)?|B)(?:\b|$)|不限量|无限流量|unlimited)"
    ).expect("constant remaining traffic regex"));
    let expiry = EXPIRY.get_or_init(|| Regex::new(
        r"(?i)(?:到期时间|套餐到期|过期时间|有效期|expire(?:s|d)?(?:\s+(?:at|on))?)\s*[:：]?\s*(\d{4}[-/.年]\d{1,2}[-/.月]\d{1,2}日?(?:[ T]\d{1,2}:\d{2}(?::\d{2})?)?|\d{1,2}月\d{1,2}日|\d{1,2}[-/]\d{1,2}|不限时|长期有效|永久有效|永不过期|unlimited|never)"
    ).expect("constant subscription expiry regex"));
    let Ok(document) = serde_yaml_ng::from_slice::<Value>(body) else {
        return;
    };
    let Some(proxies) = document.get("proxies").and_then(Value::as_sequence) else {
        return;
    };
    for name in proxies
        .iter()
        .filter_map(|proxy| proxy.get("name").and_then(Value::as_str))
    {
        if name.chars().count() > 256 || name.chars().any(char::is_control) {
            continue;
        }
        if usage.remaining_label.is_none() {
            usage.remaining_label = remaining
                .captures(name)
                .map(|captures| captures[1].trim().to_owned());
        }
        if usage.expires_at.is_none() && usage.expires_label.is_none() {
            usage.expires_label = expiry
                .captures(name)
                .map(|captures| captures[1].trim().to_owned());
            if usage.expires_label.is_none()
                && ["不限时", "长期有效", "永久有效", "永不过期"]
                    .iter()
                    .any(|label| name.contains(label))
            {
                usage.expires_label = Some("unlimited".into());
            }
        }
    }
}

fn parse_update_interval(headers: &HeaderMap) -> Option<u32> {
    headers
        .get("profile-update-interval")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u32>().ok())
        .and_then(|hours| hours.checked_mul(60))
        .filter(|minutes| (15..=10_080).contains(minutes))
}

#[cfg(test)]
mod tests {
    use super::{
        local_proxy_url, ordered_routes, parse_proxy_server, parse_retry_after,
        parse_subscription_userinfo, validate_user_agent, DownloadRoute, SubscriptionClient,
        MAX_SUBSCRIPTION_BYTES,
    };
    use crate::error::{AppError, SubscriptionFailureClass};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn parses_bounded_retry_after_seconds() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::RETRY_AFTER, "300".parse().unwrap());
        assert_eq!(parse_retry_after(&headers), Some(300));
        headers.insert(reqwest::header::RETRY_AFTER, "invalid".parse().unwrap());
        assert_eq!(parse_retry_after(&headers), None);
        headers.insert(reqwest::header::RETRY_AFTER, "999999".parse().unwrap());
        assert_eq!(parse_retry_after(&headers), None);
    }

    #[test]
    fn parses_subscription_usage_in_any_order() {
        let usage =
            parse_subscription_userinfo("total=1000; download=200; expire=1781370000; upload=100");

        assert_eq!(usage.upload, Some(100));
        assert_eq!(usage.download, Some(200));
        assert_eq!(usage.total, Some(1000));
        assert_eq!(usage.expires_at.unwrap().timestamp(), 1781370000);
    }

    #[test]
    fn ignores_unset_and_invalid_subscription_expiry() {
        for value in ["0", "-1", "invalid", "9223372036854775807"] {
            let usage = parse_subscription_userinfo(&format!("expire={value}"));
            assert_eq!(usage.expires_at, None);
        }
        assert_eq!(
            parse_subscription_userinfo("expire=0")
                .expires_label
                .as_deref(),
            Some("unlimited")
        );
    }

    #[test]
    fn downloads_node_metadata_from_yaml_and_base64_without_userinfo_headers() {
        use base64::Engine as _;
        let yaml = "proxies:\n  - {name: '到期时间9月1日剩余流量20g', type: ss}\n";
        let encoded = base64::engine::general_purpose::STANDARD.encode(
            "trojan://secret@example.com:443#%E5%89%A9%E4%BD%99%E6%B5%81%E9%87%8F100g\ntrojan://secret@example.com:443#%E4%B8%8D%E9%99%90%E6%97%B6"
        );
        for (body, remaining, expiry) in [
            (yaml.as_bytes(), "20g", "9月1日"),
            (encoded.as_bytes(), "100g", "unlimited"),
        ] {
            let url = serve_once("200 OK", &[], body);
            let result = SubscriptionClient::new()
                .unwrap()
                .download_with_routes(&url, "mihomo", direct_routes(), Vec::new())
                .unwrap();
            assert_eq!(result.usage.remaining_label.as_deref(), Some(remaining));
            assert_eq!(result.usage.expires_label.as_deref(), Some(expiry));
            assert_eq!(result.usage.total, None);
            assert_eq!(result.usage.expires_at, None);
        }
    }

    #[test]
    fn node_metadata_preserves_headers_and_does_not_guess_from_normal_nodes() {
        let mut usage =
            parse_subscription_userinfo("upload=100; download=200; total=1000; expire=1781370000");
        super::fill_usage_from_node_names(
            &mut usage,
            "proxies:\n  - name: '剩余流量20 GB 到期时间9月1日'\n".as_bytes(),
        );
        assert_eq!(usage.expires_at.unwrap().timestamp(), 1781370000);
        assert_eq!(usage.expires_label, None);
        assert_eq!(usage.total, Some(1000));
        assert_eq!(usage.remaining_label.as_deref(), Some("20 GB"));
        let mut unknown = super::parse_subscription_userinfo("");
        super::fill_usage_from_node_names(
            &mut unknown,
            "proxies:\n  - name: '香港 100G 2026-09-01'\n".as_bytes(),
        );
        assert_eq!(unknown.remaining_label, None);
        assert_eq!(unknown.expires_label, None);
        // 旧的持久化记录不含新增字段时仍能加载。
        let old: crate::profile::model::SubscriptionUsage =
            serde_json::from_str(r#"{"upload":0,"download":0,"total":null,"expires_at":null}"#)
                .unwrap();
        assert_eq!(old.remaining_label, None);
    }

    #[test]
    fn downloads_body_and_metadata_without_exposing_the_url() {
        let url = serve_once(
            "200 OK",
            &[
                ("subscription-userinfo", "upload=1; download=2; total=3"),
                ("profile-update-interval", "6"),
            ],
            b"proxies: []",
        );

        let result = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(&url, "mihomo", direct_routes(), Vec::new())
            .unwrap();

        assert_eq!(result.body, b"proxies: []");
        assert_eq!(result.usage.total, Some(3));
        assert_eq!(result.suggested_update_minutes, Some(360));
        assert!(!format!("{result:?}").contains(&url));
        assert!(!format!("{result:?}").contains("proxies"));
    }

    #[test]
    fn classifies_authentication_and_transient_failures() {
        let unauthorized = serve_once("401 Unauthorized", &[], b"token rejected");
        let unavailable = serve_once("503 Service Unavailable", &[], b"try later");

        let error = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(&unauthorized, "mihomo", direct_routes(), Vec::new())
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::SubscriptionAttemptsFailed {
                failure: SubscriptionFailureClass::Authentication,
                ..
            }
        ));
        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download_with_routes(&unavailable, "mihomo", direct_routes(), Vec::new())
                .unwrap_err(),
            AppError::SubscriptionAttemptsFailed { .. }
        ));
    }

    #[test]
    fn rejects_empty_and_oversized_bodies() {
        let empty = serve_once("200 OK", &[], b"");
        let error = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(&empty, "mihomo", direct_routes(), Vec::new())
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::SubscriptionAttemptsFailed {
                failure: SubscriptionFailureClass::Empty,
                ..
            }
        ));

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                MAX_SUBSCRIPTION_BYTES + 1
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let error = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(
                &format!("http://{address}/subscription"),
                "mihomo",
                direct_routes(),
                Vec::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::SubscriptionAttemptsFailed {
                failure: SubscriptionFailureClass::TooLarge,
                ..
            }
        ));
    }

    #[test]
    fn rejects_redirects_to_unsupported_schemes() {
        let redirect = serve_once(
            "302 Found",
            &[("Location", "file:///private/profile.yaml")],
            b"",
        );

        let error = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(&redirect, "mihomo", direct_routes(), Vec::new())
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::SubscriptionAttemptsFailed {
                failure: SubscriptionFailureClass::Unavailable,
                ..
            }
        ));
    }

    #[test]
    fn ignores_malformed_optional_metadata() {
        let url = serve_once(
            "200 OK",
            &[
                ("subscription-userinfo", "upload=nope; unknown=4"),
                ("profile-update-interval", "forever"),
            ],
            b"proxies: []",
        );

        let result = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(&url, "mihomo", direct_routes(), Vec::new())
            .unwrap();

        assert_eq!(result.usage.upload, None);
        assert_eq!(result.suggested_update_minutes, None);
    }

    #[test]
    fn validates_user_agents_and_parses_windows_proxy_servers() {
        assert!(validate_user_agent("mihomo").is_ok());
        assert!(validate_user_agent("custom-client/1.0").is_ok());
        assert!(validate_user_agent("").is_err());
        assert!(validate_user_agent(" mihomo ").is_err());
        assert!(validate_user_agent("bad\r\nheader").is_err());
        assert_eq!(
            parse_proxy_server("127.0.0.1:8080").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert_eq!(
            parse_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:8443").as_deref(),
            Some("http://127.0.0.1:8443")
        );
    }

    #[test]
    fn orders_direct_then_core_then_system_and_deduplicates_proxies() {
        assert_eq!(
            ordered_routes(
                Some("http://127.0.0.1:7890".to_string()),
                Some("http://system.proxy:8080".to_string()),
            ),
            vec![
                DownloadRoute {
                    label: "direct",
                    proxy_url: None,
                },
                DownloadRoute {
                    label: "core proxy",
                    proxy_url: Some("http://127.0.0.1:7890".to_string()),
                },
                DownloadRoute {
                    label: "system proxy",
                    proxy_url: Some("http://system.proxy:8080".to_string()),
                },
            ]
        );
        assert_eq!(
            ordered_routes(
                Some("http://127.0.0.1:7890".to_string()),
                Some("http://127.0.0.1:7890".to_string()),
            ),
            vec![
                DownloadRoute {
                    label: "direct",
                    proxy_url: None,
                },
                DownloadRoute {
                    label: "core proxy",
                    proxy_url: Some("http://127.0.0.1:7890".to_string()),
                },
            ]
        );
    }

    #[test]
    fn invalid_success_response_falls_back_to_the_running_core_proxy() {
        let origin_url = serve_once(
            "200 OK",
            &[("content-type", "application/json")],
            b"error: access denied",
        );
        let proxy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let proxy_port = proxy.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut stream, _) = proxy.accept().unwrap();
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nproxies: []",
                )
                .unwrap();
        });

        let result = SubscriptionClient::new()
            .unwrap()
            .download_with_routes(
                &origin_url,
                "mihomo",
                vec![
                    DownloadRoute {
                        label: "direct",
                        proxy_url: None,
                    },
                    DownloadRoute {
                        label: "core proxy",
                        proxy_url: Some(format!("http://127.0.0.1:{proxy_port}")),
                    },
                ],
                Vec::new(),
            )
            .unwrap();

        assert_eq!(result.body, b"proxies: []");
    }

    #[test]
    fn detects_the_running_core_proxy_from_active_config() {
        let runtime_dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(
            runtime_dir.path().join("active.yaml"),
            format!("mixed-port: {port}\n"),
        )
        .unwrap();

        assert_eq!(
            local_proxy_url(runtime_dir.path()).as_deref(),
            Some(format!("http://127.0.0.1:{port}").as_str())
        );
    }

    #[test]
    fn sends_the_configured_user_agent() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let request_thread = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\nproxies: []",
                )
                .unwrap();
            String::from_utf8_lossy(&request[..read]).into_owned()
        });

        SubscriptionClient::new()
            .unwrap()
            .download_with_routes(
                &format!("http://{address}/subscription"),
                "custom-client/1.0",
                direct_routes(),
                Vec::new(),
            )
            .unwrap();

        assert!(request_thread
            .join()
            .unwrap()
            .contains("user-agent: custom-client/1.0"));
    }

    fn serve_once(status: &str, headers: &[(&str, &str)], body: &[u8]) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_string();
        let headers = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect::<Vec<_>>();
        let body = body.to_vec();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            let mut response = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            {
                response.push_str(&format!("Content-Length: {}\r\n", body.len()));
            }
            for (name, value) in headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str("\r\n");
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        format!("http://{address}/subscription?token=private")
    }

    fn direct_routes() -> Vec<DownloadRoute> {
        vec![DownloadRoute {
            label: "direct",
            proxy_url: None,
        }]
    }

    fn serve_sequence(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let mut requests = Vec::new();
            let started = std::time::Instant::now();
            for (status, body) in responses {
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(started.elapsed() < std::time::Duration::from_secs(5));
                            thread::sleep(std::time::Duration::from_millis(2));
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 2048];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut chunk).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&chunk[..count]);
                }
                requests.push(String::from_utf8(request).unwrap().to_lowercase());
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            requests
        });
        (format!("http://{address}/?token=private"), worker)
    }

    #[test]
    fn tries_global_agents_in_order_until_content_is_valid() {
        let (url, server) = serve_sequence(vec![
            ("403 Forbidden", "denied"),
            ("200 OK", ""),
            ("200 OK", "{\"outbounds\":[]}"),
            ("200 OK", "proxies: []"),
        ]);
        let agents = ["first", "second", "third", "fourth", "unused"].map(str::to_owned);
        let result = SubscriptionClient::new()
            .unwrap()
            .download_ordered(
                &url,
                &agents,
                direct_routes(),
                std::time::Duration::from_secs(5),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(result.body, b"proxies: []");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 4);
        for (request, agent) in requests.iter().zip(agents) {
            assert!(request.contains(&format!("user-agent: {agent}\r\n")));
        }
    }

    #[test]
    fn content_rejection_advances_agent_but_local_failure_stops() {
        let (url, server) =
            serve_sequence(vec![("200 OK", "proxies: []"), ("200 OK", "proxies: []")]);
        let agents = ["first", "second"].map(str::to_owned);
        let mut validations = 0;
        SubscriptionClient::new()
            .unwrap()
            .download_ordered(
                &url,
                &agents,
                direct_routes(),
                std::time::Duration::from_secs(5),
                |_| {
                    validations += 1;
                    if validations == 1 {
                        Err(AppError::CoreConfigTestFailed(
                            "secret diagnostic".to_owned(),
                        ))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
        assert_eq!(server.join().unwrap().len(), 2);
        let (url, server) = serve_sequence(vec![("200 OK", "proxies: []")]);
        let error = SubscriptionClient::new()
            .unwrap()
            .download_ordered(
                &url,
                &agents,
                direct_routes(),
                std::time::Duration::from_secs(5),
                |_| Err(AppError::CoreConfigTestLaunchFailed),
            )
            .unwrap_err();
        assert!(matches!(error, AppError::CoreConfigTestLaunchFailed));
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn rate_limit_and_oversized_response_stop_all_attempts() {
        let agents = ["private-agent", "unused"].map(str::to_owned);
        for headers in [vec![], vec![("Retry-After", "300")]] {
            let url = serve_once("429 Too Many Requests", &headers, b"");
            let error = SubscriptionClient::new()
                .unwrap()
                .download_ordered(
                    &url,
                    &agents,
                    direct_routes(),
                    std::time::Duration::from_secs(5),
                    |_| Ok(()),
                )
                .unwrap_err();
            match error {
                AppError::SubscriptionAttemptsFailed {
                    detail,
                    retry_after,
                    failure,
                } => {
                    assert!(!detail.contains("UA 2"));
                    assert!(!detail.contains("private-agent"));
                    assert!(!detail.contains("token"));
                    assert_eq!(
                        retry_after,
                        if headers.is_empty() { None } else { Some(300) }
                    );
                    assert_eq!(failure, SubscriptionFailureClass::Temporary);
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        let size = (MAX_SUBSCRIPTION_BYTES + 1).to_string();
        let url = serve_once("200 OK", &[("Content-Length", &size)], b"");
        let error = SubscriptionClient::new()
            .unwrap()
            .download_ordered(
                &url,
                &agents,
                direct_routes(),
                std::time::Duration::from_secs(5),
                |_| Ok(()),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::SubscriptionAttemptsFailed {
                failure: SubscriptionFailureClass::TooLarge,
                ..
            }
        ));
    }

    #[test]
    fn exhausted_budget_does_not_start_a_request() {
        let error = SubscriptionClient::new()
            .unwrap()
            .download_ordered(
                "http://127.0.0.1:1",
                &["first".to_owned()],
                direct_routes(),
                std::time::Duration::ZERO,
                |_| Ok(()),
            )
            .unwrap_err();
        assert!(
            matches!(error, AppError::SubscriptionAttemptsFailed { failure: SubscriptionFailureClass::Temporary, ref detail, .. } if detail.contains("budget exhausted"))
        );
    }
}
