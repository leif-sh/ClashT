import { useEffect, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import {
  getApplicationResourceSnapshot,
  type ApplicationResourceSnapshot,
} from "../../shared/api/monitoring";

const POLL_INTERVAL_MS = 1_000;

function formatMemory(bytes: number) {
  const mebibytes = bytes / 1024 / 1024;
  return mebibytes >= 1024
    ? `${(mebibytes / 1024).toFixed(2)} GiB`
    : `${mebibytes.toFixed(1)} MiB`;
}

export function ApplicationResourceSummary({
  readSnapshot = getApplicationResourceSnapshot,
}: {
  readSnapshot?: () => Promise<ApplicationResourceSnapshot>;
}) {
  const { t } = useTranslation();
  const [snapshot, setSnapshot] = useState<ApplicationResourceSnapshot | null>(
    null,
  );
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let disposed = false;
    let polling = false;
    const sample = async () => {
      if (polling) return;
      polling = true;
      try {
        const next = await readSnapshot();
        if (!disposed) {
          setSnapshot(next);
          setFailed(false);
        }
      } catch {
        if (!disposed) setFailed(true);
      } finally {
        polling = false;
      }
    };
    void sample();
    const interval = window.setInterval(() => void sample(), POLL_INTERVAL_MS);
    return () => {
      disposed = true;
      window.clearInterval(interval);
    };
  }, [readSnapshot]);

  const cpu = snapshot?.cpu_percent;
  const cpuValue = cpu == null ? "—" : `${cpu.toFixed(1)}%`;
  const memoryPercent = snapshot?.total_memory_bytes
    ? Math.min(100, (snapshot.memory_bytes / snapshot.total_memory_bytes) * 100)
    : null;
  const memoryValue = snapshot ? formatMemory(snapshot.memory_bytes) : "—";
  const status = failed
    ? t("resources.unavailable")
    : snapshot
      ? t("resources.live")
      : t("resources.measuring");

  return (
    <section className="resource-summary" aria-label={t("resources.summary")}>
      <article className="panel resource-card resource-cpu">
        <div className="resource-heading">
          <span
            className="resource-icon cpu-resource-icon"
            aria-hidden="true"
          />
          <span>{t("resources.cpu")}</span>
          <small
            className={failed ? "resource-status failed" : "resource-status"}
          >
            {status}
          </small>
        </div>
        <div
          aria-label={`${t("resources.cpu")}: ${cpuValue}`}
          className="resource-ring"
          style={{ "--resource-percent": cpu ?? 0 } as CSSProperties}
        >
          <strong>{cpuValue}</strong>
        </div>
      </article>
      <article className="panel resource-card resource-memory">
        <div className="resource-heading">
          <span
            className="resource-icon memory-resource-icon"
            aria-hidden="true"
          />
          <span>{t("resources.memory")}</span>
          <small
            className={failed ? "resource-status failed" : "resource-status"}
          >
            {status}
          </small>
        </div>
        <div
          aria-label={`${t("resources.memory")}: ${memoryValue}`}
          className="resource-ring"
          style={{ "--resource-percent": memoryPercent ?? 0 } as CSSProperties}
        >
          <strong>{memoryValue}</strong>
        </div>
      </article>
    </section>
  );
}
