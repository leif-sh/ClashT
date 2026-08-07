import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface RoutingAssetStatus {
  active_version: string;
  bundled_version: string;
  previous_version: string | null;
  last_checked_at: string | null;
  next_check_at: string;
  update_state: "idle" | "checking" | "updating" | "success" | "error";
  last_error: string | null;
  last_rollback_succeeded: boolean | null;
}

export function getRoutingAssetStatus(): Promise<RoutingAssetStatus> {
  return invoke<RoutingAssetStatus>("get_routing_asset_status");
}

export function checkRoutingAssetUpdate(): Promise<RoutingAssetStatus> {
  return invoke<RoutingAssetStatus>("check_routing_asset_update");
}

export function restoreBundledRoutingAssets(): Promise<RoutingAssetStatus> {
  return invoke<RoutingAssetStatus>("restore_bundled_routing_assets", {
    confirmed: true,
  });
}

export function onRoutingAssetStatusChanged(
  handler: (status: RoutingAssetStatus) => void,
): Promise<UnlistenFn> {
  return listen<RoutingAssetStatus>("routing://status-changed", (event) =>
    handler(event.payload),
  );
}
