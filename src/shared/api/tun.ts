import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type TunComponentAvailability =
  | "ready"
  | "running"
  | "recovering"
  | "install_corrupt"
  | "version_mismatch"
  | "repair_required"
  | "routing_assets_invalid"
  | "routing_assets_version_mismatch";

export type TunPhase =
  "disabled" | "preparing" | "running" | "recovering" | "recovery_required";

export interface TunStatus {
  component: TunComponentAvailability;
  phase: TunPhase;
  service_version: string | null;
  protocol_version: number | null;
  strict_route: boolean;
  fallback_to_system_proxy: boolean;
  core_owner: "local" | "service";
  last_healthy_at: string | null;
  recovery_attempts: number;
  routing_assets_version: string | null;
}

export interface EnableTunInput {
  confirmed: boolean;
  fallback_to_system_proxy: boolean;
  strict_route: boolean;
}

export interface TunTransitionStatus {
  phase:
    "disabled" | "enabling" | "enabled" | "disabling" | "recovery_required";
  enabled_intent: boolean;
  recovery_required: boolean;
}

export function getTunStatus(): Promise<TunStatus> {
  return invoke<TunStatus>("get_tun_status");
}

export function enableTun(input: EnableTunInput): Promise<TunTransitionStatus> {
  return invoke<TunTransitionStatus>("enable_tun", { input });
}

export function disableTun(): Promise<void> {
  return invoke("disable_tun");
}

export function repairTun(): Promise<void> {
  return invoke("repair_tun");
}

export function onTunStatusChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("tun://status-changed", handler);
}
