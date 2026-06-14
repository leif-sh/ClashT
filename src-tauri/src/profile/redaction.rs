use url::Url;

use crate::error::AppError;

pub(crate) fn mask_url(value: &str) -> Result<String, AppError> {
    let url = Url::parse(value).map_err(|_| AppError::InvalidSubscriptionUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::InvalidSubscriptionUrl);
    }
    let host = url.host_str().ok_or(AppError::InvalidSubscriptionUrl)?;
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();

    Ok(format!("{}://{host}{port}/…", url.scheme()))
}

#[cfg(test)]
mod tests {
    use super::mask_url;

    #[test]
    fn masks_credentials_query_and_path_tokens() {
        let masked =
            mask_url("https://user:password@example.com/sub/secret?token=private").unwrap();

        assert_eq!(masked, "https://example.com/…");
        assert!(!masked.contains("user"));
        assert!(!masked.contains("password"));
        assert!(!masked.contains("secret"));
        assert!(!masked.contains("private"));
    }

    #[test]
    fn rejects_non_http_subscription_urls() {
        assert!(mask_url("file:///tmp/profile.yaml").is_err());
    }
}
