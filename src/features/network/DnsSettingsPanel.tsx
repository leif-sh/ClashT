import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  applyDnsSettings,
  flushDnsCache,
  getDnsSettings,
  prepareDnsLeakTest,
  testDnsServer,
  validateDnsSettings,
  type DnsHost,
  type DnsServer,
  type DnsSettings,
} from "../../shared/api/network";
import { normalizeCommandError } from "../../shared/api/errors";
import { SwitchControl } from "../../shared/ui/SwitchControl";

type ServerGroup = "bootstrap" | "direct" | "proxy" | "final_servers";
const groups: ServerGroup[] = ["bootstrap", "direct", "proxy", "final_servers"];

function serverText(servers: DnsServer[]): string {
  return servers.map((server) => server.endpoint).join("\n");
}

function emptyServerTexts(): Record<ServerGroup, string> {
  return {
    bootstrap: "",
    direct: "",
    proxy: "",
    final_servers: "",
  };
}

function buildServerGroups(
  texts: Record<ServerGroup, string>,
  previous: DnsSettings,
): Record<ServerGroup, DnsServer[]> {
  const usedIds = new Set<string>();
  const result = {} as Record<ServerGroup, DnsServer[]>;
  for (const group of groups) {
    const endpoints = texts[group]
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean)
      .slice(0, 8);
    let counter = 1;
    result[group] = endpoints.map((endpoint) => {
      const existing = previous[group].find(
        (server) => server.endpoint === endpoint && !usedIds.has(server.id),
      );
      if (existing) {
        usedIds.add(existing.id);
        return existing;
      }
      let nextId = `${group}-${counter}`;
      while (usedIds.has(nextId)) {
        counter += 1;
        nextId = `${group}-${counter}`;
      }
      counter += 1;
      usedIds.add(nextId);
      return { id: nextId, endpoint };
    });
  }
  return result;
}

function parseHostsText(text: string): DnsHost[] | null {
  const lines = text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, 128);
  const hosts: DnsHost[] = [];
  for (const line of lines) {
    const eqIndex = line.indexOf("=");
    if (eqIndex <= 0 || line.lastIndexOf("=") !== eqIndex) {
      return null;
    }
    const domain = line.slice(0, eqIndex).trim();
    const address = line.slice(eqIndex + 1).trim();
    if (!domain || !address) {
      return null;
    }
    hosts.push({ domain, address });
  }
  return hosts;
}

export function DnsSettingsPanel() {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<DnsSettings>();
  const [serverTexts, setServerTexts] =
    useState<Record<ServerGroup, string>>(emptyServerTexts);
  const [hostsText, setHostsText] = useState("");
  const [fakeFiltersText, setFakeFiltersText] = useState("");
  const [savedServers, setSavedServers] = useState<DnsServer[]>([]);
  const [selectedServerId, setSelectedServerId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [result, setResult] = useState<string>();

  const adopt = useCallback((next: DnsSettings) => {
    setDraft(next);
    setServerTexts({
      bootstrap: serverText(next.bootstrap),
      direct: serverText(next.direct),
      proxy: serverText(next.proxy),
      final_servers: serverText(next.final_servers),
    });
    setHostsText(
      next.hosts.map((host) => `${host.domain}=${host.address}`).join("\n"),
    );
    setFakeFiltersText(next.fake_ip_filters.join("\n"));
    const nextServers = groups.flatMap((group) => next[group]);
    setSavedServers(nextServers);
    setSelectedServerId((current) =>
      nextServers.some((server) => server.id === current)
        ? current
        : (nextServers[0]?.id ?? ""),
    );
  }, []);

  const load = useCallback(async () => {
    setBusy(true);
    setError(undefined);
    setResult(undefined);
    try {
      adopt(await getDnsSettings());
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }, [adopt]);

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

  const activeSelectedServerId = useMemo(
    () =>
      savedServers.some((server) => server.id === selectedServerId)
        ? selectedServerId
        : (savedServers[0]?.id ?? ""),
    [savedServers, selectedServerId],
  );

  async function save() {
    if (!draft) return;
    setBusy(true);
    setError(undefined);
    setResult(undefined);
    try {
      const parsedHosts = parseHostsText(hostsText);
      if (parsedHosts === null) {
        setError("invalid_dns_settings");
        return;
      }
      const parsedGroups = buildServerGroups(serverTexts, draft);
      const candidate: DnsSettings = {
        ...draft,
        ...parsedGroups,
        hosts: parsedHosts,
        fake_ip_filters: fakeFiltersText
          .split(/\r?\n/)
          .map((line) => line.trim())
          .filter(Boolean)
          .slice(0, 128),
      };
      const validation = await validateDnsSettings(candidate);
      if (!validation.valid) {
        setError(validation.issues[0] ?? "invalid_dns_settings");
        return;
      }
      adopt(await applyDnsSettings(candidate));
      setResult(t("network.dns.saved"));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  if (!draft) {
    if (error) {
      return (
        <section
          className="panel routing-section dns-settings"
          aria-busy={busy}
        >
          <div className="panel-heading">
            <div>
              <p className="eyebrow">DNS CONTROL</p>
              <h2>{t("network.dns.title")}</h2>
            </div>
            <button type="button" disabled={busy} onClick={() => void load()}>
              {t("common.refresh")}
            </button>
          </div>
          <p className="callout error" role="alert">
            {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
          </p>
        </section>
      );
    }
    return (
      <section className="panel routing-section" role="status">
        {t("common.working")}
      </section>
    );
  }

  return (
    <section className="panel routing-section dns-settings" aria-busy={busy}>
      <div className="panel-heading">
        <div>
          <p className="eyebrow">DNS CONTROL</p>
          <h2>{t("network.dns.title")}</h2>
          <p>{t("network.dns.description")}</p>
        </div>
        <span className="status-pill status-idle">
          <span aria-hidden="true" />
          {t(`network.dns.sourceNames.${draft.source}`)}
        </span>
      </div>
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
        </p>
      ) : null}
      {result ? (
        <p className="callout" role="status">
          {result}
        </p>
      ) : null}
      <div className="dns-source-grid">
        {(["managed", "follow_profile"] as const).map((source) => (
          <label
            className={
              draft.source === source
                ? "routing-policy-card selected"
                : "routing-policy-card"
            }
            key={source}
          >
            <input
              type="radio"
              name="dns-source"
              checked={draft.source === source}
              onChange={() => setDraft({ ...draft, source })}
            />
            <strong>{t(`network.dns.sourceNames.${source}`)}</strong>
            <span>{t(`network.dns.sourceDescriptions.${source}`)}</span>
          </label>
        ))}
      </div>
      <div className="routing-form-grid dns-core-options">
        <label>
          {t("network.dns.enhancedMode")}
          <select
            value={draft.enhanced_mode}
            onChange={(event) =>
              setDraft({
                ...draft,
                enhanced_mode: event.target
                  .value as DnsSettings["enhanced_mode"],
              })
            }
          >
            <option value="fake_ip">Fake-IP</option>
            <option value="redir_host">Redir-Host</option>
          </select>
        </label>
        <label>
          {t("network.dns.ecs")}
          <input
            value={draft.ecs ?? ""}
            placeholder="203.0.113.0/24"
            onChange={(event) =>
              setDraft({ ...draft, ecs: event.target.value.trim() || null })
            }
          />
        </label>
        <label>
          {t("network.dns.cacheTtl")}
          <input
            type="number"
            min={30}
            max={86400}
            value={draft.cache_ttl ?? ""}
            onChange={(event) =>
              setDraft({
                ...draft,
                cache_ttl: event.target.value
                  ? Number(event.target.value)
                  : null,
              })
            }
          />
        </label>
        <SwitchControl
          checked={draft.ipv6}
          label={t("network.dns.ipv6")}
          onCheckedChange={(ipv6) => setDraft({ ...draft, ipv6 })}
        />
      </div>
      <details>
        <summary>{t("network.dns.advanced")}</summary>
        <div className="dns-server-grid">
          {groups.map((group) => (
            <label key={group}>
              {t(`network.dns.groups.${group}`)}
              <textarea
                rows={4}
                value={serverTexts[group]}
                onChange={(event) =>
                  setServerTexts((current) => ({
                    ...current,
                    [group]: event.target.value,
                  }))
                }
              />
              <small>{t("network.dns.serverHelp")}</small>
            </label>
          ))}
        </div>
        <div className="routing-form-grid">
          <label>
            {t("network.dns.hosts")}
            <textarea
              rows={4}
              value={hostsText}
              onChange={(event) => setHostsText(event.target.value)}
            />
          </label>
          <label>
            {t("network.dns.fakeFilters")}
            <textarea
              rows={4}
              value={fakeFiltersText}
              onChange={(event) => setFakeFiltersText(event.target.value)}
            />
          </label>
        </div>
      </details>
      <div className="dns-diagnostics">
        <select
          aria-label={t("network.dns.testServer")}
          value={activeSelectedServerId}
          onChange={(event) => setSelectedServerId(event.target.value)}
        >
          {savedServers.map((server) => (
            <option key={server.id} value={server.id}>
              {server.endpoint}
            </option>
          ))}
        </select>
        <button
          type="button"
          disabled={busy || !activeSelectedServerId}
          onClick={() => {
            if (!activeSelectedServerId) return;
            setBusy(true);
            setError(undefined);
            setResult(undefined);
            void testDnsServer(activeSelectedServerId)
              .then((value) =>
                setResult(
                  t("network.dns.testResult", {
                    protocol: value.protocol.toUpperCase(),
                    latency: value.latency_ms,
                  }),
                ),
              )
              .catch((cause) => setError(normalizeCommandError(cause).code))
              .finally(() => setBusy(false));
          }}
        >
          {t("network.dns.testServer")}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            setError(undefined);
            setResult(undefined);
            void flushDnsCache()
              .then(() => setResult(t("network.dns.cacheFlushed")))
              .catch((cause) => setError(normalizeCommandError(cause).code))
              .finally(() => setBusy(false));
          }}
        >
          {t("network.dns.flushCache")}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            setError(undefined);
            setResult(undefined);
            void prepareDnsLeakTest()
              .then(({ url }) => {
                if (window.confirm(t("network.dns.leakConfirmation")))
                  window.open(url, "_blank", "noopener,noreferrer");
              })
              .catch((cause) => setError(normalizeCommandError(cause).code));
          }}
        >
          {t("network.dns.leakTest")}
        </button>
      </div>
      <div className="routing-actions">
        <button type="button" disabled={busy} onClick={() => void load()}>
          {t("common.refresh")}
        </button>
        <button
          type="button"
          className="primary-action"
          disabled={busy}
          onClick={() => void save()}
        >
          {busy ? t("common.working") : t("common.save")}
        </button>
      </div>
    </section>
  );
}
