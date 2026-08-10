import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getApplicationResourceSnapshot,
  type ApplicationResourceSnapshot,
} from "../../shared/api/monitoring";

const MAX_SAMPLES = 30;
const POLL_INTERVAL_MS = 1_000;

function formatMemory(bytes: number) {
  const mebibytes = bytes / 1024 / 1024;
  return mebibytes >= 1024
    ? `${(mebibytes / 1024).toFixed(2)} GiB`
    : `${mebibytes.toFixed(1)} MiB`;
}

function trendPoints(samples: number[]) {
  if (samples.length < 2) return "";
  const maximum = Math.max(1, ...samples);
  return samples
    .map(
      (sample, index) =>
        `${(index / (samples.length - 1)) * 100},${36 - (sample / maximum) * 28}`,
    )
    .join(" ");
}

export function ApplicationResourceSummary({
  readSnapshot = getApplicationResourceSnapshot,
}: {
  readSnapshot?: () => Promise<ApplicationResourceSnapshot>;
}) {
  const { t } = useTranslation();
  const [samples, setSamples] = useState<ApplicationResourceSnapshot[]>([]);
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
          setSamples((current) => [...current, next].slice(-MAX_SAMPLES));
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

  const latest = samples.at(-1);
  const cpu = latest?.cpu_percent;
  const cpuValue = cpu == null ? "—" : `${cpu.toFixed(1)}%`;
  const status = failed
    ? t("resources.unavailable")
    : latest
      ? t("resources.live")
      : t("resources.measuring");
  const cpuHistory = samples.flatMap((sample) =>
    sample.cpu_percent == null ? [] : [sample.cpu_percent],
  );
  const memoryHistory = samples.map((sample) => sample.memory_bytes);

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
        {cpuHistory.length > 1 && (
          <svg
            className="resource-trend"
            viewBox="0 0 100 40"
            aria-hidden="true"
            preserveAspectRatio="none"
          >
            <path d="M0 10H100M0 24H100M0 38H100" />
            <polyline points={trendPoints(cpuHistory)} />
          </svg>
        )}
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
          <strong>{latest ? formatMemory(latest.memory_bytes) : "—"}</strong>
          <span>{t("resources.memoryDescription")}</span>
        </div>
        {memoryHistory.length > 1 && (
          <svg
            className="resource-trend"
            viewBox="0 0 100 40"
            aria-hidden="true"
            preserveAspectRatio="none"
          >
            <path d="M0 10H100M0 24H100M0 38H100" />
            <polyline points={trendPoints(memoryHistory)} />
          </svg>
        )}
      </article>
    </section>
  );
}
