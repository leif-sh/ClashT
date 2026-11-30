import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  cancelSpeedTest,
  getSpeedTestStatus,
  onSpeedTestProgress,
  startDownloadSpeedTest,
  type SpeedTestJob,
} from "../../shared/api/proxy";

const endpoints = [
  {
    id: "cloudflare",
    url: "https://speed.cloudflare.com/__down?bytes=20971520",
  },
  { id: "hetzner", url: "https://speed.hetzner.de/10MB.bin" },
] as const;

interface Props {
  profileId: string | null;
  currentExit: string | null;
  coreRunning: boolean;
  onBack: () => void;
}

function formatRate(value: number | null): string {
  if (value === null) return "—";
  return `${(value / 1024 / 1024).toFixed(2)} MiB/s`;
}

export function SpeedTestPanel({
  profileId,
  currentExit,
  coreRunning,
  onBack,
}: Props) {
  const { t } = useTranslation();
  const [endpointChoice, setEndpointChoice] = useState<string>(endpoints[0].id);
  const [customUrl, setCustomUrl] = useState("");
  const [maxMiB, setMaxMiB] = useState(5);
  const [speed, setSpeed] = useState<SpeedTestJob | null>(null);
  const [error, setError] = useState<string>();

  useEffect(() => {
    let disposed = false;
    let frame: number | null = null;
    let pending: SpeedTestJob | null = null;
    const applyProgress = (job: SpeedTestJob) => {
      if (disposed) return;
      pending = job;
      if (job.phase !== "starting" && job.phase !== "running") {
        if (frame !== null) window.cancelAnimationFrame(frame);
        frame = null;
        setSpeed(job);
      } else if (frame === null) {
        frame = window.requestAnimationFrame(() => {
          frame = null;
          if (!disposed) setSpeed(pending);
        });
      }
    };
    void getSpeedTestStatus()
      .then((job) => {
        if (!disposed && pending === null) setSpeed(job);
      })
      .catch(() => undefined);
    const unlistenPromise = onSpeedTestProgress(applyProgress);
    return () => {
      disposed = true;
      if (frame !== null) window.cancelAnimationFrame(frame);
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [profileId]);

  async function startSpeed() {
    if (
      !profileId ||
      !window.confirm(t("proxies.speed.confirm", { count: maxMiB }))
    )
      return;
    setError(undefined);
    try {
      setSpeed(
        await startDownloadSpeedTest({
          profile_id: profileId,
          url:
            endpoints.find((item) => item.id === endpointChoice)?.url ??
            customUrl,
          max_bytes: maxMiB * 1024 * 1024,
          confirmed: true,
        }),
      );
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    }
  }

  return (
    <section className="proxy-tool-view">
      <div className="proxy-tool-header">
        <button onClick={onBack}>← {t("proxies.backToCatalog")}</button>
        <strong>{t("proxies.speed.title")}</strong>
      </div>
      <div className="panel speed-panel">
        <div className="panel-heading">
          <div>
            <p className="eyebrow">CURRENT EXIT TEST</p>
            <h2>{t("proxies.speed.title")}</h2>
            <p>{t("proxies.speed.description")}</p>
          </div>
        </div>
        <div className="speed-primary">
          <strong>{formatRate(speed?.bytes_per_second ?? null)}</strong>
          <span>{currentExit ?? t("proxies.noSelection")}</span>
        </div>
        {error ? (
          <p className="callout error" role="alert">
            {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
          </p>
        ) : null}
        <div className="speed-metrics">
          <span>
            {t("proxies.speed.traffic")}{" "}
            <strong>
              {((speed?.transferred_bytes ?? 0) / 1024 / 1024).toFixed(2)} MiB
            </strong>
          </span>
          <span>
            {t("proxies.speed.elapsed")}{" "}
            <strong>{((speed?.elapsed_ms ?? 0) / 1000).toFixed(1)} s</strong>
          </span>
          <span>
            {t("proxies.speed.state")}{" "}
            <strong>
              {t(`proxies.speed.phases.${speed?.phase ?? "empty"}`)}
            </strong>
          </span>
        </div>
        <label>
          {t("proxies.speed.endpoint")}
          <select
            value={endpointChoice}
            onChange={(event) => setEndpointChoice(event.target.value)}
          >
            {endpoints.map((item) => (
              <option key={item.id} value={item.id}>
                {t(`proxies.speed.endpoints.${item.id}`)}
              </option>
            ))}
            <option value="custom">
              {t("proxies.speed.endpoints.custom")}
            </option>
          </select>
        </label>
        {endpointChoice === "custom" ? (
          <label>
            {t("proxies.speed.customUrl")}
            <input
              type="url"
              value={customUrl}
              placeholder="https://example.com/test.bin"
              onChange={(event) => setCustomUrl(event.target.value)}
            />
          </label>
        ) : null}
        <label>
          {t("proxies.speed.limit")}
          <select
            value={maxMiB}
            onChange={(event) => setMaxMiB(Number(event.target.value))}
          >
            {[1, 5, 20].map((value) => (
              <option key={value} value={value}>
                {value} MiB
              </option>
            ))}
          </select>
        </label>
        {speed && ["starting", "running"].includes(speed.phase) ? (
          <button onClick={() => void cancelSpeedTest(speed.job_id)}>
            {t("proxies.speed.cancel")}
          </button>
        ) : (
          <button
            className="button-primary"
            disabled={!coreRunning}
            onClick={() => void startSpeed()}
          >
            {t("proxies.speed.start")}
          </button>
        )}
        <small>{t("proxies.speed.privacy")}</small>
      </div>
    </section>
  );
}
