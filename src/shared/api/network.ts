import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type RuntimeMode = "rule" | "global" | "direct";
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
  mode: RuntimeMode;
  allow_lan: boolean;
  bypass: string[];
  system_proxy: SystemProxyStatus;
}

export function getNetworkStatus(): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("get_network_status");
}

export function setRuntimeMode(mode: RuntimeMode): Promise<NetworkStatus> {
  return invoke<NetworkStatus>("set_runtime_mode", { input: { mode } });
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

export function onRuntimeModeChanged(
  handler: (status: NetworkStatus) => void,
): Promise<UnlistenFn> {
  return listen<NetworkStatus>("network://mode-changed", (event) => {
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
