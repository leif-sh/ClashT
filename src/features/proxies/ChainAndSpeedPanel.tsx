import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  applyChainDefinition,
  cancelSpeedTest,
  disableChainDefinition,
  getChainDefinitions,
  getSpeedTestStatus,
  onChainChanged,
  onSpeedTestProgress,
  startDownloadSpeedTest,
  validateChainDefinition,
  type ChainCandidate,
  type ChainDefinition,
  type ChainDefinitions,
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
  view: "chain" | "speed";
}

function reference(profileId: string, candidate: ChainCandidate) {
  return {
    profile_id: profileId,
    source_id: candidate.source_id,
    stable_id: candidate.stable_id,
    name: candidate.name,
    kind: candidate.kind,
  };
}

function formatRate(value: number | null): string {
  if (value === null) return "—";
  return `${(value / 1024 / 1024).toFixed(2)} MiB/s`;
}

export function ChainAndSpeedPanel({
  profileId,
  currentExit,
  coreRunning,
  onBack,
  view,
}: Props) {
  const { t } = useTranslation();
  const [chains, setChains] = useState<ChainDefinitions>();
  const [name, setName] = useState("");
  const [dialerId, setDialerId] = useState("");
  const [exitId, setExitId] = useState("");
  const [endpointChoice, setEndpointChoice] = useState<string>(endpoints[0].id);
  const [customUrl, setCustomUrl] = useState("");
  const [maxMiB, setMaxMiB] = useState(5);
  const [speed, setSpeed] = useState<SpeedTestJob | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [notice, setNotice] = useState<string>();
  const active = chains?.definitions.find((definition) => definition.enabled);
  const saved = active ?? chains?.definitions[0];
  const dialers = useMemo(
    () =>
      chains?.candidates.filter((candidate) => candidate.dialer_supported) ??
      [],
    [chains],
  );
  const exits = useMemo(
    () =>
      chains?.candidates.filter((candidate) => candidate.exit_supported) ?? [],
    [chains],
  );

  function refresh() {
    if (!profileId) return Promise.resolve();
    return getChainDefinitions().then(
      (next) => {
        setChains(next);
        const definition =
          next.definitions.find((item) => item.enabled) ?? next.definitions[0];
        if (definition) {
          setName(definition.name);
          setDialerId(definition.dialer.stable_id);
          setExitId(definition.exit.stable_id);
        }
        setError(undefined);
      },
      (cause: unknown) => {
        setError(normalizeCommandError(cause).code);
      },
    );
  }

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
    if (view === "chain" && profileId) void refresh();
    if (view === "speed") {
      void getSpeedTestStatus()
        .then((job) => {
          if (!disposed && pending === null) setSpeed(job);
        })
        .catch(() => undefined);
    }
    const listeners =
      view === "chain"
        ? [onChainChanged(() => void refresh())]
        : [onSpeedTestProgress(applyProgress)];
    return () => {
      disposed = true;
      if (frame !== null) window.cancelAnimationFrame(frame);
      void Promise.all(listeners).then((items) =>
        items.forEach((unlisten) => unlisten()),
      );
    };
    // refresh intentionally follows the active profile identity.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profileId, view]);

  function definition(enabled = true): ChainDefinition | undefined {
    if (!chains || !profileId) return undefined;
    const dialer = chains.candidates.find(
      (candidate) => candidate.stable_id === dialerId,
    );
    const exit = chains.candidates.find(
      (candidate) => candidate.stable_id === exitId,
    );
    if (!dialer || !exit) return undefined;
    return {
      schema_version: 1,
      revision: (saved?.revision ?? 0) + (saved ? 1 : 0),
      id: saved?.id ?? crypto.randomUUID(),
      name: name.trim() || t("proxies.chain.defaultName"),
      enabled,
      profile_id: profileId,
      dialer: reference(profileId, dialer),
      exit: reference(profileId, exit),
    };
  }

  async function validate() {
    const candidate = definition();
    if (!candidate) return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    try {
      await validateChainDefinition(candidate);
      setNotice(t("proxies.chain.valid"));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    const candidate = definition();
    if (!candidate || !chains) return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    try {
      setChains(await applyChainDefinition(chains.revision, candidate));
      setNotice(t("proxies.chain.saved"));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  async function disable() {
    if (!active || !chains) return;
    setBusy(true);
    setError(undefined);
    try {
      setChains(await disableChainDefinition(chains.revision, active.id));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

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
        <strong>
          {t(view === "chain" ? "proxies.chain.title" : "proxies.speed.title")}
        </strong>
      </div>
      {view === "chain" ? (
        <div className="panel chain-panel" aria-busy={busy}>
          <div className="panel-heading">
            <div>
              <p className="eyebrow">TWO-HOP CHAIN</p>
              <h2>{t("proxies.chain.title")}</h2>
              <p>{t("proxies.chain.description")}</p>
            </div>
            <span
              className={`status-pill ${active ? "status-running" : "status-idle"}`}
            >
              <span aria-hidden="true" />
              {t(active ? "proxies.chain.enabled" : "proxies.chain.disabled")}
            </span>
          </div>
          {error ? (
            <p className="callout error" role="alert">
              {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
            </p>
          ) : null}
          {notice ? (
            <p className="callout" role="status">
              {notice}
            </p>
          ) : null}
          <label>
            {t("proxies.chain.name")}
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <div
            className="chain-direction"
            aria-label={t("proxies.chain.direction")}
          >
            <label>
              {t("proxies.chain.dialer")}
              <select
                value={dialerId}
                onChange={(event) => setDialerId(event.target.value)}
              >
                <option value="">—</option>
                {dialers.map((item) => (
                  <option value={item.stable_id} key={item.stable_id}>
                    {item.name} · {item.proxy_type}
                  </option>
                ))}
              </select>
            </label>
            <span aria-hidden="true">→</span>
            <label>
              {t("proxies.chain.exit")}
              <select
                value={exitId}
                onChange={(event) => setExitId(event.target.value)}
              >
                <option value="">—</option>
                {exits.map((item) => (
                  <option value={item.stable_id} key={item.stable_id}>
                    {item.name} · {item.proxy_type}
                  </option>
                ))}
              </select>
            </label>
            <span aria-hidden="true">→</span>
            <strong>{t("proxies.chain.internet")}</strong>
          </div>
          <p className="chain-explanation">
            {t("proxies.chain.exitHelp", {
              name:
                exits.find((item) => item.stable_id === exitId)?.name ?? "—",
            })}
          </p>
          <div className="routing-actions">
            <button
              disabled={busy || !dialerId || !exitId || dialerId === exitId}
              onClick={() => void validate()}
            >
              {t("routing.validate")}
            </button>
            <button
              className="button-primary"
              disabled={busy || !dialerId || !exitId || dialerId === exitId}
              onClick={() => void apply()}
            >
              {t("proxies.chain.apply")}
            </button>
            {active ? (
              <button
                className="button-quiet danger"
                disabled={busy}
                onClick={() => void disable()}
              >
                {t("proxies.chain.disable")}
              </button>
            ) : null}
          </div>
        </div>
      ) : (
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
      )}
    </section>
  );
}
