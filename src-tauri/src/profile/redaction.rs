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

pub(crate) fn sanitize_mihomo_error(value: &str) -> String {
    const MAX_CHARS: usize = 600;
    let candidate = value
        .lines()
        .rev()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            ["fatal", "error", "invalid", "unsupported", "parse"]
                .iter()
                .any(|keyword| lower.contains(keyword))
        })
        .unwrap_or(value);
    let mut redact_next = false;
    let sanitized = candidate
        .split_whitespace()
        .map(|token| {
            if redact_next {
                redact_next = false;
                return "[REDACTED]";
            }
            if is_sensitive_key(token) {
                redact_next = true;
                return "[REDACTED]";
            }
            sanitize_token(token)
        })
        .collect::<Vec<_>>()
        .join(" ");
    let truncated = sanitized.chars().take(MAX_CHARS).collect::<String>();
    if truncated.trim().is_empty() {
        "mihomo rejected the configuration without diagnostic output".to_string()
    } else {
        truncated
    }
}

fn is_sensitive_key(token: &str) -> bool {
    let normalized = token
        .trim_matches(|character: char| matches!(character, '"' | '\'' | ',' | '{' | '}'))
        .to_ascii_lowercase();
    ["token", "password", "secret", "uuid", "server", "path"]
        .iter()
        .any(|key| normalized == format!("{key}:") || normalized == format!("{key}="))
}

fn sanitize_token(token: &str) -> &str {
    let lower = token.to_ascii_lowercase();
    let has_sensitive_assignment = ["token", "password", "secret", "uuid", "server", "path"]
        .iter()
        .any(|key| {
            lower
                .find(key)
                .is_some_and(|index| lower[index + key.len()..].contains(['=', ':']))
        });
    let looks_like_path = token.contains(":\\")
        || token.starts_with("\\\\")
        || token.starts_with("/Users/")
        || token.starts_with("/home/");
    if token.contains("://") || has_sensitive_assignment || looks_like_path {
        "[REDACTED]"
    } else {
        token
    }
}

#[cfg(test)]
mod tests {
    use super::{mask_url, sanitize_mihomo_error};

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

    #[test]
    fn keeps_useful_mihomo_diagnostics_and_redacts_sensitive_values() {
        let sanitized = sanitize_mihomo_error(
            "level=info msg=starting\nlevel=fatal msg=\"proxy 0 has invalid cipher\" server: private.example password=secret https://token.example/sub",
        );

        assert!(sanitized.contains("invalid cipher"));
        assert!(!sanitized.contains("private.example"));
        assert!(!sanitized.contains("password=secret"));
        assert!(!sanitized.contains("token.example"));
    }
}
