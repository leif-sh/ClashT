mod base64_subscription;
mod composite;
mod generator;
mod import_preview;
mod importer;
mod model;
mod redaction;
mod repository;
mod scheduler;
mod service;
pub(crate) mod storage;
mod subscription;
mod switcher;
mod url_scheme;

pub(crate) use composite::CompositePreview;
pub(crate) use generator::generate_config;
pub(crate) use import_preview::{
    candidate_from_text, fill_downloaded_source, parse_deep_link, DuplicateSummaryDto,
    ImportCandidate, ImportPreviewDto, ImportPreviewRegistry, ImportSourceKind,
};
pub(crate) use model::{
    CompositeDefinition, CompositeMember, ProfileId, ProfileRecord, ProfileSourceKind,
    ProfileStatus, SubscriptionUsage,
};
pub(crate) use redaction::sanitize_mihomo_error;
pub(crate) use scheduler::{PauseReason, ProfileScheduler};
pub use service::ProfileService;
#[cfg(test)]
pub(crate) use switcher::{rollback_runtime, ActiveConfigTransaction};
pub(crate) use url_scheme::{
    ensure_clasht_scheme, set_clash_scheme, url_scheme_status, UrlSchemeStatus,
};

pub(crate) use subscription::validate_user_agent;
