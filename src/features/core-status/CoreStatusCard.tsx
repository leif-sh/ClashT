import { useTranslation } from "react-i18next";
import type { CorePhase } from "../../shared/api/core";
import { useCoreStatus } from "./useCoreStatus";

const phaseTranslationKeys: Record<CorePhase, string> = {
  stopped: "core.phase.stopped",
  starting: "core.phase.starting",
  running: "core.phase.running",
  stopping: "core.phase.stopping",
  error: "core.phase.error",
};

export function CoreStatusCard() {
  const { t } = useTranslation();
  const { status, error, loading, operation, refresh, run } = useCoreStatus();
  const isRunning = status.phase === "running" || status.phase === "starting";
  const isBusy = loading || operation !== null;

  return (
    <section className="panel core-panel" aria-labelledby="core-status-title">
      <div className="core-hero">
        <div className="core-summary">
          <div className="panel-heading">
            <div>
              <p className="eyebrow">{t("core.eyebrow")}</p>
              <h2 id="core-status-title">{t("core.title")}</h2>
            </div>
            <span className={`status-pill status-${status.phase}`}>
              <span aria-hidden="true" />
              {t(phaseTranslationKeys[status.phase])}
            </span>
          </div>
          <p className="core-description">{t("core.foundationWarning")}</p>
        </div>

        <div className={`core-orb core-orb-${status.phase}`} aria-hidden="true">
          <span />
        </div>
      </div>

      <div className="metrics">
        <div>
          <span>{t("core.restartAttempts")}</span>
          <strong>{status.restart_attempts}</strong>
        </div>
        <div>
          <span>{t("core.lastError")}</span>
          <strong>{status.last_error ?? t("common.none")}</strong>
        </div>
      </div>

      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error.code}`, { defaultValue: error.message })}
        </p>
      ) : null}

      <div className="actions">
        <button
          className="primary"
          disabled={isBusy || isRunning}
          onClick={() => void run("start")}
        >
          {operation === "start" ? t("common.working") : t("core.start")}
        </button>
        <button
          disabled={isBusy || !isRunning}
          onClick={() => void run("stop")}
        >
          {operation === "stop" ? t("common.working") : t("core.stop")}
        </button>
        <button
          disabled={isBusy || !isRunning}
          onClick={() => void run("restart")}
        >
          {operation === "restart" ? t("common.working") : t("core.restart")}
        </button>
        <button disabled={isBusy} onClick={() => void refresh()}>
          {t("common.refresh")}
        </button>
      </div>
    </section>
  );
}
