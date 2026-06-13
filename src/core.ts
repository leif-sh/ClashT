import { invoke } from "@tauri-apps/api/core";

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

export function getCoreStatus(): Promise<CoreStatus> {
  return invoke<CoreStatus>("get_core_status");
}

export function simulateCoreTransition(
  target: CorePhase,
): Promise<CoreStatus> {
  return invoke<CoreStatus>("simulate_core_transition", { target });
}

