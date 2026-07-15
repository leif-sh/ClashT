use std::{fmt, io::Read, time::Duration};

use chrono::{DateTime, Utc};
use reqwest::{
    blocking::{Client, Response},
    header::HeaderMap,
    redirect, StatusCode,
};

use crate::{
    error::AppError,
    profile::{model::SubscriptionUsage, redaction::mask_url},
};

pub(crate) const MAX_SUBSCRIPTION_BYTES: u64 = 10 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const USER_AGENT: &str = "clashT/0.0.1";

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
        let client = Client::builder()
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent(USER_AGENT)
            .redirect(policy)
            .build()
            .map_err(|_| AppError::SubscriptionTemporary)?;
        Ok(Self { client })
    }

    // 下载过程流式执行大小限制，避免服务端省略 Content-Length 时占用无界内存。
    pub(crate) fn download(&self, source_url: &str) -> Result<SubscriptionDownload, AppError> {
        mask_url(source_url)?;
        let response = self
            .client
            .get(source_url)
            .send()
            .map_err(classify_transport_error)?;
        let response = classify_status(response)?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SUBSCRIPTION_BYTES)
        {
            return Err(AppError::SubscriptionTooLarge);
        }

        let usage = response
            .headers()
            .get("subscription-userinfo")
            .and_then(|value| value.to_str().ok())
            .map(parse_subscription_userinfo)
            .unwrap_or_default();
        let suggested_update_minutes = parse_update_interval(response.headers());
        let body = read_limited(response)?;
        if body.is_empty() {
            return Err(AppError::SubscriptionEmpty);
        }

        Ok(SubscriptionDownload {
            body,
            usage,
            suggested_update_minutes,
        })
    }
}

fn classify_transport_error(error: reqwest::Error) -> AppError {
    if error.is_redirect() {
        AppError::SubscriptionUnavailable
    } else {
        AppError::SubscriptionTemporary
    }
}

fn classify_status(response: Response) -> Result<Response, AppError> {
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            Err(AppError::SubscriptionAuthentication)
        }
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(AppError::SubscriptionUnavailable),
        StatusCode::REQUEST_TIMEOUT => Err(AppError::SubscriptionTemporary),
        StatusCode::TOO_MANY_REQUESTS => match parse_retry_after(response.headers()) {
            Some(seconds) => Err(AppError::SubscriptionTemporaryRetry(seconds)),
            None => Err(AppError::SubscriptionTemporary),
        },
        status if status.is_server_error() => Err(AppError::SubscriptionTemporary),
        _ => Err(AppError::SubscriptionUnavailable),
    }
}

fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds <= 6 * 60 * 60)
}

fn read_limited(mut response: Response) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    response
        .by_ref()
        .take(MAX_SUBSCRIPTION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| AppError::SubscriptionTemporary)?;
    if bytes.len() as u64 > MAX_SUBSCRIPTION_BYTES {
        Err(AppError::SubscriptionTooLarge)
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
                usage.expires_at = raw_value
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|timestamp| DateTime::<Utc>::from_timestamp(timestamp, 0));
            }
            _ => {}
        }
    }
    usage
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
        parse_retry_after, parse_subscription_userinfo, SubscriptionClient, MAX_SUBSCRIPTION_BYTES,
    };
    use crate::error::AppError;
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
        assert!(usage.expires_at.is_some());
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

        let result = SubscriptionClient::new().unwrap().download(&url).unwrap();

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

        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download(&unauthorized)
                .unwrap_err(),
            AppError::SubscriptionAuthentication
        ));
        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download(&unavailable)
                .unwrap_err(),
            AppError::SubscriptionTemporary
        ));
    }

    #[test]
    fn rejects_empty_and_oversized_bodies() {
        let empty = serve_once("200 OK", &[], b"");
        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download(&empty)
                .unwrap_err(),
            AppError::SubscriptionEmpty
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

        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download(&format!("http://{address}/subscription"))
                .unwrap_err(),
            AppError::SubscriptionTooLarge
        ));
    }

    #[test]
    fn rejects_redirects_to_unsupported_schemes() {
        let redirect = serve_once(
            "302 Found",
            &[("Location", "file:///private/profile.yaml")],
            b"",
        );

        assert!(matches!(
            SubscriptionClient::new()
                .unwrap()
                .download(&redirect)
                .unwrap_err(),
            AppError::SubscriptionUnavailable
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

        let result = SubscriptionClient::new().unwrap().download(&url).unwrap();

        assert_eq!(result.usage.upload, None);
        assert_eq!(result.suggested_update_minutes, None);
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
            let mut response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
                body.len()
            );
            for (name, value) in headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str("\r\n");
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        format!("http://{address}/subscription?token=private")
    }
}
