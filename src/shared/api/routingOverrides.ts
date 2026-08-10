import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type RuleMatcherKind =
  | "domain"
  | "domain_suffix"
  | "ip_cidr"
  | "geo_site"
  | "geo_ip"
  | "process_name"
  | "process_path";

export interface RuleMatcher {
  kind: RuleMatcherKind;
  value: string;
}

export interface RoutingRule {
  id: string;
  name: string;
  enabled: boolean;
  matcher: RuleMatcher;
  outbound: string;
}

export type CustomGroupKind =
  "select" | "url_test" | "fallback" | "load_balance";

export type GroupSelector =
  | { kind: "node"; value: string }
  | { kind: "proxy_type"; value: string }
  | { kind: "source"; value: "active" }
  | { kind: "name_regex"; value: string }
  | { kind: "group"; value: string };

export interface CustomRoutingGroup {
  id: string;
  name: string;
  enabled: boolean;
  kind: CustomGroupKind;
  selectors: GroupSelector[];
}

export interface RoutingOverrideSet {
  schema_version: 1;
  revision: number;
  rules: RoutingRule[];
  groups: CustomRoutingGroup[];
}

export interface RoutingValidationIssue {
  code: string;
  path: string;
}

export interface RoutingValidationSummary {
  valid: boolean;
  issues: RoutingValidationIssue[];
  enabled_rule_count: number;
  enabled_group_count: number;
}

export interface RoutingOverridesResponse {
  set: RoutingOverrideSet;
  validation: RoutingValidationSummary;
}

export interface OutboundCatalogEntry {
  id: string;
  display_name: string;
  kind: "builtin" | "node" | "source_group" | "custom_group";
  available: boolean;
}

export interface RoutingRulePreview {
  materialized_rule: string;
  matches: boolean | null;
}

export function getRoutingOverrides(): Promise<RoutingOverridesResponse> {
  return invoke<RoutingOverridesResponse>("get_routing_overrides");
}

export function validateRoutingOverrides(
  set: RoutingOverrideSet,
): Promise<RoutingValidationSummary> {
  return invoke<RoutingValidationSummary>("validate_routing_overrides", {
    set,
  });
}

export function applyRoutingOverrides(
  set: RoutingOverrideSet,
): Promise<RoutingOverridesResponse> {
  return invoke<RoutingOverridesResponse>("apply_routing_overrides", {
    input: { expected_revision: set.revision, set },
  });
}

export function getOutboundCatalog(): Promise<OutboundCatalogEntry[]> {
  return invoke<OutboundCatalogEntry[]>("get_outbound_catalog");
}

export function previewRoutingRule(
  rule: RoutingRule,
  target: string,
  set: RoutingOverrideSet,
): Promise<RoutingRulePreview> {
  return invoke<RoutingRulePreview>("preview_routing_rule", {
    input: { rule, target, set },
  });
}

export function onRoutingOverridesChanged(
  handler: (response: RoutingOverridesResponse) => void,
): Promise<UnlistenFn> {
  return listen<RoutingOverridesResponse>(
    "routing://overrides-changed",
    (event) => handler(event.payload),
  );
}
