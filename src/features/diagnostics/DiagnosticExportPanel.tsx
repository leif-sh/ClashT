import { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { useTranslation } from "react-i18next";
import {
  cancelDiagnosticExport,
  exportDiagnosticBundle,
  onDiagnosticProgress,
  type DiagnosticProgress,
} from "../../shared/api/diagnostics";
import { normalizeCommandError } from "../../shared/api/errors";

export function DiagnosticExportPanel() {
  const { t } = useTranslation();
  const [progress, setProgress] = useState<DiagnosticProgress | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onDiagnosticProgress((next) => {
      if (disposed) return;
      setProgress(next);
      if (next.error_code) setErrorCode(next.error_code);
    })
      .then((value) => {
        if (disposed) {
          value();
        } else {
          unlisten = value;
        }
      })
      .catch((error) => {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
  const startExport = async () => {
    const destination = await save({
      defaultPath: `clashT-diagnostics-${new Date().toISOString().slice(0, 10)}.zip`,
      filters: [{ name: "ZIP archive", extensions: ["zip"] }],
    });
    if (!destination) return;
    setErrorCode(null);
    try {
      const task = await exportDiagnosticBundle(destination);
      setProgress({
        task_id: task.task_id,
        phase: "collecting",
        completed: 0,
        error_code: null,
      });
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    }
  };
  return (
    <section
      className="panel diagnostics-panel"
      id="diagnostic-export"
      aria-labelledby="diagnostics-title"
    >
      <div className="diagnostics-toolbar">
        <h2 id="diagnostics-title">{t("diagnostics.title")}</h2>
        <div className="diagnostics-inline-status" aria-live="polite">
          {errorCode ? (
            <span className="diagnostics-error" role="alert">
              {t(`errors.${errorCode}`)}
            </span>
          ) : progress ? (
            <>
              <span>{t(`diagnostics.phase.${progress.phase}`)}</span>
              <progress value={progress.completed} max="100" />
            </>
          ) : null}
        </div>
        {progress?.phase === "collecting" ? (
          <button onClick={() => void cancelDiagnosticExport(progress.task_id)}>
            {t("common.cancel")}
          </button>
        ) : (
          <button onClick={() => void startExport()}>
            {t("diagnostics.export")}
          </button>
        )}
      </div>
    </section>
  );
}
