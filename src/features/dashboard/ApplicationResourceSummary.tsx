import { useEffect, useState } from "react";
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
        <div className="resource-reading">
          <strong>{cpuValue}</strong>
          <span>{t("resources.cpuDescription")}</span>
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
        <div className="resource-reading">
          <strong>
            {snapshot ? formatMemory(snapshot.memory_bytes) : "—"}
          </strong>
          <span>{t("resources.memoryDescription")}</span>
        </div>
      </article>
    </section>
  );
}
