import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type CatalogSource = "controller" | "validated_config";
export type ProxyGroupKind =
  | "select"
  | "url_test"
  | "fallback"
  | "load_balance"
  | "global"
  | "other";
export type ProxyAvailability = "unknown" | "available" | "timeout" | "failed";

export interface ProxyNode {
  name: string;
  proxy_type: string;
  delay_ms: number | null;
  availability: ProxyAvailability;
}

export interface ProxyGroup {
  name: string;
  kind: ProxyGroupKind;
  current: string | null;
  selectable: boolean;
  nodes: ProxyNode[];
}

export interface ProxyCatalog {
  profile_id: string;
  source: CatalogSource;
  core_running: boolean;
  groups: ProxyGroup[];
  fetched_at: string;
}

export interface SelectionResult {
  pending_apply: boolean;
}

export interface DelayResult {
  node: string;
  status: "available" | "timeout" | "failed";
  delay_ms: number | null;
  error_code: string | null;
}

export interface DelayJob {
  job_id: string;
  profile_id: string;
  total: number;
}

export interface DelayProgress extends DelayResult {
  job_id: string;
  profile_id: string;
  completed: number;
  total: number;
}

export interface DelayFinished {
  job_id: string;
  profile_id: string;
  status: "completed" | "cancelled";
  started: number;
  completed: number;
  total: number;
}

export function getProxyCatalog(): Promise<ProxyCatalog> {
  return invoke<ProxyCatalog>("get_proxy_catalog");
}

export function selectProxy(
  profileId: string,
  group: string,
  node: string,
): Promise<SelectionResult> {
  return invoke<SelectionResult>("select_proxy", {
    input: { profile_id: profileId, group, node },
  });
}

export function testProxyDelay(
  profileId: string,
  node: string,
): Promise<DelayResult> {
  return invoke<DelayResult>("test_proxy_delay", {
    input: { profile_id: profileId, node },
  });
}

export function startDelayTest(
  profileId: string,
  group: string | null,
): Promise<DelayJob> {
  return invoke<DelayJob>("start_delay_test", {
    input: { profile_id: profileId, group },
  });
}

export function cancelDelayTest(jobId: string): Promise<void> {
  return invoke("cancel_delay_test", { jobId });
}

export function onProxyCatalogChanged(
  handler: () => void,
): Promise<UnlistenFn> {
  return listen("proxy://catalog-changed", handler);
}

export function onDelayProgress(
  handler: (progress: DelayProgress) => void,
): Promise<UnlistenFn> {
  return listen<DelayProgress>("proxy://delay-progress", (event) => {
    handler(event.payload);
  });
}

export function onDelayFinished(
  handler: (event: DelayFinished) => void,
): Promise<UnlistenFn> {
  return listen<DelayFinished>("proxy://delay-finished", (event) => {
    handler(event.payload);
  });
}
