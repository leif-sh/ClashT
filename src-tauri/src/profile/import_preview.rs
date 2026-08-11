use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use url::Url;
use uuid::Uuid;

use crate::{error::AppError, profile::base64_subscription::normalize_subscription_payload};

const PREVIEW_TTL_MINUTES: i64 = 5;
const MAX_PREVIEWS: usize = 8;
const MAX_INPUT_BYTES: usize = 10 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ImportSourceKind {
    SubscriptionUrl,
    Clipboard,
    LocalFile,
    DeepLink,
    ProxyUri,
}

pub(crate) struct ImportCandidate {
    pub(crate) source_kind: ImportSourceKind,
    pub(crate) suggested_name: String,
    pub(crate) source_url: Option<String>,
    pub(crate) source: Vec<u8>,
    pub(crate) protocol_counts: Vec<ProtocolCountDto>,
    pub(crate) node_count: u32,
}

impl std::fmt::Debug for ImportCandidate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ImportCandidate")
            .field("source_kind", &self.source_kind)
            .field("source", &format_args!("[{} bytes]", self.source.len()))
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ProtocolCountDto {
    pub protocol: String,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct DuplicateSummaryDto {
    pub profile_id: String,
    pub profile_name: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ImportPreviewDto {
    pub preview_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub source_kind: ImportSourceKind,
    pub suggested_name: String,
    pub protocol_counts: Vec<ProtocolCountDto>,
    pub node_count: u32,
    pub duplicate: Option<DuplicateSummaryDto>,
    pub warnings: Vec<String>,
}

struct CachedPreview {
    dto: ImportPreviewDto,
    candidate: ImportCandidate,
}

#[derive(Default)]
pub(crate) struct ImportPreviewRegistry {
    previews: VecDeque<CachedPreview>,
}

impl ImportPreviewRegistry {
    pub(crate) fn insert(
        &mut self,
        candidate: ImportCandidate,
        duplicate: Option<DuplicateSummaryDto>,
        suggested_name: String,
        now: DateTime<Utc>,
    ) -> ImportPreviewDto {
        self.discard_expired(now);
        while self.previews.len() >= MAX_PREVIEWS {
            self.previews.pop_front();
        }
        let dto = ImportPreviewDto {
            preview_id: Uuid::new_v4(),
            expires_at: now + Duration::minutes(PREVIEW_TTL_MINUTES),
            source_kind: candidate.source_kind,
            suggested_name,
            protocol_counts: candidate.protocol_counts.clone(),
            node_count: candidate.node_count,
            duplicate,
            warnings: Vec::new(),
        };
        self.previews.push_back(CachedPreview {
            dto: dto.clone(),
            candidate,
        });
        dto
    }

    pub(crate) fn consume(
        &mut self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(ImportPreviewDto, ImportCandidate), AppError> {
        self.discard_expired(now);
        let index = self
            .previews
            .iter()
            .position(|preview| preview.dto.preview_id == id)
            .ok_or(AppError::ImportPreviewExpired)?;
        let preview = self
            .previews
            .remove(index)
            .ok_or(AppError::ImportPreviewExpired)?;
        Ok((preview.dto, preview.candidate))
    }

    pub(crate) fn get(
        &mut self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<ImportPreviewDto, AppError> {
        self.discard_expired(now);
        self.previews
            .iter()
            .find(|preview| preview.dto.preview_id == id)
            .map(|preview| preview.dto.clone())
            .ok_or(AppError::ImportPreviewExpired)
    }

    pub(crate) fn discard(&mut self, id: Uuid) {
        self.previews.retain(|preview| preview.dto.preview_id != id);
    }

    pub(crate) fn clear(&mut self) {
        self.previews.clear();
    }

    fn discard_expired(&mut self, now: DateTime<Utc>) {
        self.previews.retain(|preview| preview.dto.expires_at > now);
    }
}

pub(crate) fn candidate_from_text(
    text: &str,
    source_kind: ImportSourceKind,
    suggested_name: Option<&str>,
) -> Result<ImportCandidate, AppError> {
    if text.is_empty() || text.len() > MAX_INPUT_BYTES || text.chars().any(|value| value == '\0') {
        return Err(AppError::ImportInputInvalid);
    }
    let trimmed = text.trim();
    if !trimmed.contains('\n') {
        if let Ok(url) = Url::parse(trimmed) {
            if matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && source_kind != ImportSourceKind::ProxyUri
            {
                return Ok(ImportCandidate {
                    source_kind: ImportSourceKind::SubscriptionUrl,
                    suggested_name: sanitize_name(suggested_name)
                        .unwrap_or_else(|| "Subscription".into()),
                    source_url: Some(trimmed.to_owned()),
                    source: Vec::new(),
                    protocol_counts: Vec::new(),
                    node_count: 0,
                });
            }
        }
    }
    let source = normalize_subscription_payload(trimmed.as_bytes())
        .map_err(|_| AppError::ImportFormatUnsupported)?;
    let (protocol_counts, node_count) = inspect_protocols(&source)?;
    Ok(ImportCandidate {
        source_kind: if looks_like_proxy_uri_list(trimmed) {
            ImportSourceKind::ProxyUri
        } else {
            source_kind
        },
        suggested_name: sanitize_name(suggested_name).unwrap_or_else(|| "Imported nodes".into()),
        source_url: None,
        source,
        protocol_counts,
        node_count,
    })
}

pub(crate) fn fill_downloaded_source(
    candidate: &mut ImportCandidate,
    source: Vec<u8>,
) -> Result<(), AppError> {
    let (protocol_counts, node_count) = inspect_protocols(&source)?;
    candidate.protocol_counts = protocol_counts;
    candidate.node_count = node_count;
    candidate.source = source;
    Ok(())
}

pub(crate) fn parse_deep_link(value: &str) -> Result<(ImportCandidate, Option<String>), AppError> {
    if value.len() > 4096 || value.chars().any(char::is_control) {
        return Err(AppError::ImportInputInvalid);
    }
    let url = Url::parse(value).map_err(|_| AppError::ImportInputInvalid)?;
    if !matches!(url.scheme(), "clasht" | "clash") || url.fragment().is_some() {
        return Err(AppError::ImportInputInvalid);
    }
    let pairs = url.query_pairs().into_owned().collect::<Vec<_>>();
    let name = pairs
        .iter()
        .find(|(key, _)| key == "name")
        .map(|(_, value)| value.clone());
    let targets = pairs
        .iter()
        .filter(|(key, _)| key == "url" || key == "uri")
        .collect::<Vec<_>>();
    let unique_keys = pairs
        .iter()
        .map(|(key, _)| key.as_str())
        .collect::<std::collections::HashSet<_>>();
    if targets.len() != 1
        || unique_keys.len() != pairs.len()
        || pairs
            .iter()
            .any(|(key, _)| !matches!(key.as_str(), "url" | "uri" | "name"))
    {
        return Err(AppError::ImportInputInvalid);
    }
    let (key, target) = targets[0];
    let expected = match url.host_str() {
        Some("install-config") => "url",
        Some("install-proxy") => "uri",
        _ => return Err(AppError::ImportInputInvalid),
    };
    if key != expected || target.starts_with("clasht://") || target.starts_with("clash://") {
        return Err(AppError::ImportInputInvalid);
    }
    let source_kind = if key == "uri" {
        ImportSourceKind::ProxyUri
    } else {
        ImportSourceKind::DeepLink
    };
    let mut candidate = candidate_from_text(target, source_kind, name.as_deref())?;
    candidate.source_kind = ImportSourceKind::DeepLink;
    Ok((candidate, name))
}

fn inspect_protocols(source: &[u8]) -> Result<(Vec<ProtocolCountDto>, u32), AppError> {
    let value: Value =
        serde_yaml_ng::from_slice(source).map_err(|_| AppError::ImportFormatUnsupported)?;
    let proxies = value
        .get("proxies")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let mut counts = BTreeMap::<String, u32>::new();
    for proxy in &proxies {
        let protocol = proxy
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("provider");
        *counts.entry(protocol.to_owned()).or_default() += 1;
    }
    let provider_count = value
        .get("proxy-providers")
        .and_then(Value::as_mapping)
        .map_or(0, |providers| providers.len() as u32);
    if provider_count > 0 {
        counts.insert("provider".into(), provider_count);
    }
    let node_count = proxies.len() as u32 + provider_count;
    if node_count == 0 {
        return Err(AppError::ImportFormatUnsupported);
    }
    Ok((
        counts
            .into_iter()
            .map(|(protocol, count)| ProtocolCountDto { protocol, count })
            .collect(),
        node_count,
    ))
}

fn sanitize_name(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| {
            !value.is_empty() && value.chars().count() <= 80 && !value.chars().any(char::is_control)
        })
        .map(str::to_owned)
}

fn looks_like_proxy_uri_list(value: &str) -> bool {
    value
        .lines()
        .filter(|line| !line.trim().is_empty())
        .all(|line| {
            matches!(
                line.trim().split_once("://").map(|(scheme, _)| scheme),
                Some(
                    "ss" | "vmess"
                        | "vless"
                        | "trojan"
                        | "hysteria2"
                        | "hy2"
                        | "tuic"
                        | "socks"
                        | "socks5"
                        | "http"
                        | "https"
                )
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_expire_are_single_use_and_bounded() {
        let now = Utc::now();
        let mut registry = ImportPreviewRegistry::default();
        let mut ids = Vec::new();
        for index in 0..10 {
            let candidate = candidate_from_text(
                "proxies:\n  - {name: n, type: http, server: example.com, port: 80}",
                ImportSourceKind::Clipboard,
                None,
            )
            .unwrap();
            ids.push(
                registry
                    .insert(candidate, None, format!("Item {index}"), now)
                    .preview_id,
            );
        }
        assert!(registry.consume(ids[0], now).is_err());
        let id = *ids.last().unwrap();
        assert!(registry.consume(id, now).is_ok());
        assert!(registry.consume(id, now).is_err());

        let candidate = candidate_from_text(
            "proxies:\n  - {name: n, type: http, server: example.com, port: 80}",
            ImportSourceKind::Clipboard,
            None,
        )
        .unwrap();
        let expired = registry
            .insert(candidate, None, "Expired".into(), now)
            .preview_id;
        assert!(registry
            .consume(expired, now + Duration::minutes(6))
            .is_err());
    }

    #[test]
    fn deep_links_reject_duplicates_nested_targets_and_unknown_fields() {
        assert!(
            parse_deep_link("clasht://install-config?url=https%3A%2F%2Fexample.com%2Fsub").is_ok()
        );
        assert!(parse_deep_link("clasht://install-config?url=a&url=b").is_err());
        assert!(
            parse_deep_link("clasht://install-config?url=clasht%3A%2F%2Finstall-config").is_err()
        );
        assert!(parse_deep_link("clasht://install-config?url=a&token=x").is_err());
    }
}
