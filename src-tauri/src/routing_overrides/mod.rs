mod materializer;
mod model;
mod repository;

pub(crate) use materializer::{materialize_overrides, OutboundCatalog};
#[cfg(test)]
pub(crate) use model::CustomProxyGroup;
pub(crate) use model::{
    normalize_ip_cidr, validate_rule_shape, CustomGroupKind, GroupSelector, OutboundCatalogEntry,
    RoutingOverrideSet, RoutingValidationIssue, RoutingValidationSummary, RuleMatcher,
    RuleOverride,
};
pub(crate) use repository::RoutingOverrideRepository;
