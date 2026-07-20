import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type CorePhase =
  | "stopped"
  | "starting"
  | "running"
  | "stopping"
  | "error";

export interface CoreStatus {
  phase: CorePhase;
  last_error: string | null;
  restart_attempts: number;
}

export const initialCoreStatus: CoreStatus = {
  phase: "stopped",
  last_error: null,
  restart_attempts: 0,
};

export function getCoreStatus(): Promise<CoreStatus> {
  return invoke<CoreStatus>("get_core_status");
}

export function startCore(): Promise<CoreStatus> {
  return invoke<CoreStatus>("start_core");
}

export function stopCore(): Promise<CoreStatus> {
  return invoke<CoreStatus>("stop_core");
}

export function restartCore(): Promise<CoreStatus> {
  return invoke<CoreStatus>("restart_core");
}

export function onCoreStatusChanged(
  handler: (status: CoreStatus) => void,
): Promise<UnlistenFn> {
  return listen<CoreStatus>("core://status-changed", (event) => {
    handler(event.payload);
  });
}
