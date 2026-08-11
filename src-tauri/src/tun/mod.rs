mod client;
mod model;
mod orchestrator;
mod repository;

pub(crate) use client::{stop_background_service, TunServiceClient, TunServiceControl};
pub(crate) use model::{
    normalize_exclusions, CaptureMode, NormalizedExclusions, ProcessDirectRule, ProcessMatcherKind,
    TunSettings,
};
pub(crate) use orchestrator::{
    RuntimeSnapshot, TunOrchestrator, TunTransitionBackend, TunTransitionPhase, TunTransitionStatus,
};
#[allow(unused_imports)]
pub(crate) use repository::TunSettingsRepository;
