import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type RuntimeMode = "rule" | "global" | "direct";
export type RoutingPolicy =
  "smart" | "follow_profile" | "global_proxy" | "direct";
export type SystemProxyState =
  | "disabled"
  | "unmanaged"
  | "managed"
  | "ownership_lost"
  | "recovery_required"
  | "guard_corrupt";

export interface SystemProxyStatus {
  state: SystemProxyState;
  enabled: boolean;
}

export interface NetworkStatus {
  routing_policy: RoutingPolicy;
  effective_core_mode: RuntimeMode;
  global_proxy_available: boolean;
  allow_lan: boolean;
  bypass: string[];
  system_proxy: SystemProxyStatus;
}
export interface RuleCheckResult {
  target_kind: "domain" | "ip";
  rule: string | null;
  rule_payload: string | null;
  route_decision: "direct" | "proxy" | "reject" | "unknown";
  outbound: string | null;
  predicted: boolean;
}

export function getNetworkStatus(): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("get_network_status");
}

export function checkRoutingRule(target: string): Promise<RuleCheckResult> {
  return invoke<RuleCheckResult>("check_routing_rule", { input: { target } });
}

export function setRoutingPolicy(
  routingPolicy: RoutingPolicy,
): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("set_routing_policy", {
    input: { routing_policy: routingPolicy },
  });
}

export function setAllowLan(
  allowLan: boolean,
  confirmed: boolean,
): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("set_allow_lan", {
    input: { allow_lan: allowLan, confirmed },
  });
}

export function updateProxyBypass(bypass: string[]): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("update_proxy_bypass", { input: { bypass } });
}

export function enableSystemProxy(): Promise<SystemProxyStatus> {
  return invoke<SystemProxyStatus>("enable_system_proxy");
}

export function disableSystemProxy(): Promise<SystemProxyStatus> {
  return invoke<SystemProxyStatus>("disable_system_proxy");
}

export function onNetworkSettingsChanged(
  handler: (status: NetworkStatus) => void,
): Promise<UnlistenFn> {
  return listen<NetworkStatus>("network://settings-changed", (event) => {
    handler(event.payload);
  });
}

export function onRoutingPolicyChanged(
  handler: (status: NetworkStatus) => void,
): Promise<UnlistenFn> {
  return listen<NetworkStatus>("network://routing-policy-changed", (event) => {
    handler(event.payload);
  });
}

export function onSystemProxyStatusChanged(
  handler: (status: SystemProxyStatus) => void,
): Promise<UnlistenFn> {
  return listen<SystemProxyStatus>("system-proxy://status-changed", (event) => {
    handler(event.payload);
  });
}
