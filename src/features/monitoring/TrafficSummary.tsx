import { useWindowVisible } from "../../shared/ui/WindowVisibilityProvider";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TrafficSample } from "../../shared/api/monitoring";
import { formatBytes } from "./format";

export const TRAFFIC_WINDOW_MS = 10 * 60 * 1_000;

export function recentTrafficSamples(samples: TrafficSample[], now: number) {
  const start = now - TRAFFIC_WINDOW_MS;
  return samples
    .filter((sample) => {
      const observedAt = Date.parse(sample.observed_at);
      return observedAt >= start && observedAt <= now;
    })
    .slice(-600);
}

function points(
  samples: TrafficSample[],
  field: "upload_bytes_per_second" | "download_bytes_per_second",
  windowEnd: number,
) {
  if (samples.length < 2) return "";
  const maximum = Math.max(
    1,
    ...samples.flatMap((sample) => [
      sample.upload_bytes_per_second,
      sample.download_bytes_per_second,
    ]),
  );
  const windowStart = windowEnd - TRAFFIC_WINDOW_MS;
  return samples
    .map(
      (sample) =>
        `${Math.max(0, Math.min(100, ((Date.parse(sample.observed_at) - windowStart) / TRAFFIC_WINDOW_MS) * 100))},${38 - (sample[field] / maximum) * 34}`,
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
  const [now, setNow] = useState(0);
  const visible = useWindowVisible();
  useEffect(() => {
    if (!visible) return;
    const update = () => setNow(Date.now());
    update();
    const interval = window.setInterval(update, 1_000);
    return () => window.clearInterval(interval);
  }, [visible]);
  const latest = samples.at(-1);
  const windowEnd = Math.max(now, Date.parse(latest?.observed_at ?? ""));
  const chartSamples = recentTrafficSamples(samples, windowEnd);
  const live = phase === "live" && latest;
  return (
    <section className="monitoring-grid" aria-label={t("monitoring.summary")}>
      <article className="panel traffic-metric traffic-download">
        <span className="traffic-metric-heading">
          <svg aria-hidden="true" viewBox="0 0 24 24">
            <path d="M12 4v16m-6-6 6 6 6-6" />
          </svg>
          {t("monitoring.download")}
        </span>
        <strong>
          {live ? formatBytes(latest.download_bytes_per_second, true) : "—"}
        </strong>
        <small>
          {t("monitoring.total", {
            value: formatBytes(latest?.download_total_bytes ?? 0),
          })}
        </small>
      </article>
      <article className="panel traffic-metric traffic-upload">
        <span className="traffic-metric-heading">
          <svg aria-hidden="true" viewBox="0 0 24 24">
            <path d="M12 20V4m-6 6 6-6 6 6" />
          </svg>
          {t("monitoring.upload")}
        </span>
        <strong>
          {live ? formatBytes(latest.upload_bytes_per_second, true) : "—"}
        </strong>
        <small>
          {t("monitoring.total", {
            value: formatBytes(latest?.upload_total_bytes ?? 0),
          })}
        </small>
      </article>
      <article className="panel traffic-metric traffic-connections">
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
        {chartSamples.length > 1 ? (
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
              points={points(
                chartSamples,
                "download_bytes_per_second",
                windowEnd,
              )}
            />
            <polyline
              className="chart-line chart-line-upload"
              points={points(
                chartSamples,
                "upload_bytes_per_second",
                windowEnd,
              )}
            />
          </svg>
        ) : (
          <p className="monitor-empty">{t("monitoring.waiting")}</p>
        )}
        <div className="chart-time-range" aria-hidden="true">
          <span>{t("monitoring.tenMinutesAgo")}</span>
          <span>{t("monitoring.now")}</span>
        </div>
        <div className="chart-legend">
          <span className="legend-download">{t("monitoring.download")}</span>
          <span className="legend-upload">{t("monitoring.upload")}</span>
        </div>
      </article>
    </section>
  );
}
