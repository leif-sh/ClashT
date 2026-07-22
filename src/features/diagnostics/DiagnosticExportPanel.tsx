import { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { useTranslation } from "react-i18next";
import {
  cancelDiagnosticExport,
  exportDiagnosticBundle,
  listRecoveryHistory,
  onDiagnosticProgress,
  previewDiagnosticBundle,
  type DiagnosticPreview,
  type DiagnosticProgress,
  type RecoveryRecord,
} from "../../shared/api/diagnostics";
import { normalizeCommandError } from "../../shared/api/errors";
import { formatBytes } from "../monitoring/format";

export function DiagnosticExportPanel() {
  const { t } = useTranslation();
  const [preview, setPreview] = useState<DiagnosticPreview | null>(null);
  const [history, setHistory] = useState<RecoveryRecord[]>([]);
  const [progress, setProgress] = useState<DiagnosticProgress | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void Promise.all([previewDiagnosticBundle(), listRecoveryHistory()])
      .then(([nextPreview, nextHistory]) => {
        if (!disposed) {
          setPreview(nextPreview);
          setHistory(nextHistory);
        }
      })
      .catch((error) => {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
      });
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
    <section className="panel diagnostics-panel" id="diagnostic-export">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">SAFE DIAGNOSTICS</span>
          <h2>{t("diagnostics.title")}</h2>
        </div>
        <button
          disabled={progress?.phase === "collecting"}
          onClick={() => void startExport()}
        >
          {t("diagnostics.export")}
        </button>
      </div>
      <p>{t("diagnostics.description")}</p>
      {errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${errorCode}`)}
        </p>
      ) : null}
      {progress ? (
        <div className="diagnostic-progress" aria-live="polite">
          <span>{t(`diagnostics.phase.${progress.phase}`)}</span>
          <progress value={progress.completed} max="100" />
          {progress.phase === "collecting" ? (
            <button
              onClick={() => void cancelDiagnosticExport(progress.task_id)}
            >
              {t("common.cancel")}
            </button>
          ) : null}
        </div>
      ) : null}
      <div className="diagnostic-lists">
        <div>
          <h3>{t("diagnostics.included")}</h3>
          <ul>
            {preview?.included.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
        <div>
          <h3>{t("diagnostics.excluded")}</h3>
          <ul>
            {preview?.excluded.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
      </div>
      {preview ? (
        <small>
          {t("diagnostics.maximumSize", {
            size: formatBytes(preview.maximum_size_bytes),
          })}
        </small>
      ) : null}
      <div className="recovery-history">
        <h3>{t("diagnostics.recoveryHistory")}</h3>
        {history.length ? (
          <ul>
            {history.map((record) => (
              <li key={record.id}>
                <time title={new Date(record.occurred_at).toLocaleString()}>
                  {new Date(record.occurred_at).toLocaleString()}
                </time>
                <span className={`monitor-badge recovery-${record.outcome}`}>
                  {t(`diagnostics.outcome.${record.outcome}`)}
                </span>
                <span>
                  {t("diagnostics.attempts", { count: record.attempts })}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="monitor-empty">{t("diagnostics.noRecovery")}</p>
        )}
      </div>
    </section>
  );
}
