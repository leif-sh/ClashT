import { useDeferredValue, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  setCoreLogLevel,
  type CoreLogLevel,
} from "../../shared/api/monitoring";
import { useMonitoring } from "../../features/monitoring/useMonitoring";
import { normalizeCommandError } from "../../shared/api/errors";

const levels: CoreLogLevel[] = ["debug", "info", "warning", "error"];

export function LogsPage() {
  const { t } = useTranslation();
  const monitor = useMonitoring(["core_logs"]);
  const [level, setLevel] = useState<CoreLogLevel>("info");
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [pausedAt, setPausedAt] = useState<string | null>(null);
  const [clearedAt, setClearedAt] = useState<{
    session: string;
    sequence: number;
  } | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  const filtered = useMemo(() => {
    const needle = deferredQuery.toLocaleLowerCase();
    return monitor.logs
      .filter(
        (entry) =>
          (!clearedAt ||
            entry.session_id !== clearedAt.session ||
            entry.sequence > clearedAt.sequence) &&
          (!pausedAt || entry.observed_at <= pausedAt) &&
          (!needle || entry.message.toLocaleLowerCase().includes(needle)),
      )
      .slice(-500);
  }, [monitor.logs, clearedAt, pausedAt, deferredQuery]);
  const changeLevel = async (next: CoreLogLevel) => {
    try {
      await setCoreLogLevel(next);
      setLevel(next);
      setErrorCode(null);
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    }
  };
  const togglePause = () =>
    setPausedAt((current) =>
      current === null ? new Date().toISOString() : null,
    );
  const newEntries = pausedAt
    ? monitor.logs.filter((entry) => entry.observed_at > pausedAt).length
    : 0;
  return (
    <div className="page logs-page">
      <section className="panel log-workspace">
        <div className="log-toolbar">
          <div className="segmented" aria-label={t("logs.level")}>
            {levels.map((item) => (
              <button
                key={item}
                className={level === item ? "selected" : ""}
                onClick={() => void changeLevel(item)}
              >
                {t(`logs.levels.${item}`)}
              </button>
            ))}
          </div>
          <label>
            <span>{t("logs.filter")}</span>
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("logs.filterPlaceholder")}
            />
          </label>
          <button onClick={togglePause}>
            {pausedAt === null ? t("logs.pause") : t("logs.resume")}
          </button>
          <button
            onClick={() => {
              const latest = monitor.logs.at(-1);
              setClearedAt(
                latest
                  ? { session: latest.session_id, sequence: latest.sequence }
                  : null,
              );
              setPausedAt(null);
            }}
          >
            {t("logs.clear")}
          </button>
        </div>
        <div className="connection-status">
          <span className={`monitor-badge phase-${monitor.status.core_logs}`}>
            {t(`monitoring.phase.${monitor.status.core_logs}`)}
          </span>
          {pausedAt !== null ? (
            <span>{t("logs.newEntries", { count: newEntries })}</span>
          ) : (
            <span>{t("logs.receiving")}</span>
          )}
        </div>
        {(errorCode ?? monitor.errorCode) ? (
          <p className="callout error" role="alert">
            {t(`errors.${errorCode ?? monitor.errorCode}`)}
          </p>
        ) : null}
        <p className="log-help">{t("logs.clearHelp")}</p>
        <div className="log-viewer" role="log" aria-label={t("logs.viewer")}>
          {filtered.length ? (
            filtered.map((entry) => (
              <div
                className={`log-row log-${entry.level}`}
                key={`${entry.session_id}-${entry.sequence}`}
                tabIndex={0}
              >
                <time dateTime={entry.observed_at}>
                  {new Date(entry.observed_at).toLocaleTimeString()}
                </time>
                <span>{entry.level.toUpperCase()}</span>
                <code>{entry.message}</code>
              </div>
            ))
          ) : (
            <div className="monitor-empty">
              {query ? t("logs.noResults") : t("logs.empty")}
            </div>
          )}
        </div>
        {pausedAt !== null && newEntries > 0 ? (
          <button className="jump-latest" onClick={() => setPausedAt(null)}>
            {t("logs.jumpLatest")}
          </button>
        ) : null}
      </section>
    </div>
  );
}
