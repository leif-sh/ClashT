import { useTranslation } from "react-i18next";
import type { TrafficSample } from "../../shared/api/monitoring";
import { formatBytes } from "./format";

function points(
  samples: TrafficSample[],
  field: "upload_bytes_per_second" | "download_bytes_per_second",
) {
  if (samples.length < 2) return "";
  const maximum = Math.max(
    1,
    ...samples.flatMap((sample) => [
      sample.upload_bytes_per_second,
      sample.download_bytes_per_second,
    ]),
  );
  return samples
    .map(
      (sample, index) =>
        `${(index / (samples.length - 1)) * 100},${38 - (sample[field] / maximum) * 34}`,
    )
    .join(" ");
}

export function TrafficSummary({
  samples,
  connectionCount,
  phase,
}: {
  samples: TrafficSample[];
  connectionCount: number;
  phase: string;
}) {
  const { t } = useTranslation();
  const latest = samples.at(-1);
  const live = phase === "live" && latest;
  return (
    <section className="monitoring-grid" aria-label={t("monitoring.summary")}>
      <article className="panel traffic-metric traffic-download">
        <span>{t("monitoring.download")}</span>
        <strong>
          {live ? formatBytes(latest.download_bytes_per_second, true) : "—"}
        </strong>
        <small>{t(`monitoring.phase.${phase}`)}</small>
      </article>
      <article className="panel traffic-metric traffic-upload">
        <span>{t("monitoring.upload")}</span>
        <strong>
          {live ? formatBytes(latest.upload_bytes_per_second, true) : "—"}
        </strong>
        <small>
          {t("monitoring.total", {
            value: formatBytes(latest?.upload_total_bytes ?? 0),
          })}
        </small>
      </article>
      <article className="panel traffic-metric">
        <span>{t("monitoring.activeConnections")}</span>
        <strong>{connectionCount.toLocaleString()}</strong>
        <small>{t("monitoring.currentSnapshot")}</small>
      </article>
      <article className="panel traffic-chart-panel">
        <div className="panel-heading">
          <div>
            <span className="eyebrow">LIVE TRAFFIC</span>
            <h2>{t("monitoring.trend")}</h2>
          </div>
          <span className={`monitor-badge phase-${phase}`}>
            {t(`monitoring.phase.${phase}`)}
          </span>
        </div>
        {samples.length > 1 ? (
          <svg
            className="traffic-chart"
            viewBox="0 0 100 40"
            role="img"
            aria-label={t("monitoring.chartLabel", {
              download: formatBytes(
                latest?.download_bytes_per_second ?? 0,
                true,
              ),
              upload: formatBytes(latest?.upload_bytes_per_second ?? 0, true),
            })}
            preserveAspectRatio="none"
          >
            <path className="chart-grid" d="M0 10H100M0 20H100M0 30H100" />
            <polyline
              className="chart-line chart-line-download"
              points={points(samples, "download_bytes_per_second")}
            />
            <polyline
              className="chart-line chart-line-upload"
              points={points(samples, "upload_bytes_per_second")}
            />
          </svg>
        ) : (
          <p className="monitor-empty">{t("monitoring.waiting")}</p>
        )}
        <div className="chart-legend">
          <span className="legend-download">{t("monitoring.download")}</span>
          <span className="legend-upload">{t("monitoring.upload")}</span>
        </div>
      </article>
    </section>
  );
}
