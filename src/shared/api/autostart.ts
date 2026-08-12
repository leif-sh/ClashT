import { invoke } from "@tauri-apps/api/core";

export interface AutostartStatus {
  enabled: boolean;
}

export function getAutostartStatus(): Promise<AutostartStatus> {
  return invoke<AutostartStatus>("get_autostart_status");
}

export function setAutostartEnabled(
  enabled: boolean,
): Promise<AutostartStatus> {
  return invoke<AutostartStatus>("set_autostart_enabled", { enabled });
}
