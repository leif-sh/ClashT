import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface DiagnosticPreview {
  included: string[];
  excluded: string[];
  maximum_size_bytes: number;
}
export interface DiagnosticProgress {
  task_id: string;
  phase: "collecting" | "completed" | "failed";
  completed: number;
  error_code: string | null;
}
export interface RecoveryRecord {
  id: string;
  occurred_at: string;
  exit_code: number | null;
  attempts: number;
  outcome: "pending" | "recovered" | "stopped" | "exhausted" | "blocked";
  error_code: string | null;
}

export const previewDiagnosticBundle = () =>
  invoke<DiagnosticPreview>("preview_diagnostic_bundle");
export const exportDiagnosticBundle = (destination: string) =>
  invoke<{ task_id: string }>("export_diagnostic_bundle", { destination });
export const cancelDiagnosticExport = (taskId: string) =>
  invoke<void>("cancel_diagnostic_export", { taskId });
export const listRecoveryHistory = () =>
  invoke<RecoveryRecord[]>("list_recovery_history");
export const onDiagnosticProgress = (
  handler: (progress: DiagnosticProgress) => void,
): Promise<UnlistenFn> =>
  listen<DiagnosticProgress>("diagnostics://export-progress", ({ payload }) =>
    handler(payload),
  );
