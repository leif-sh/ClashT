import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  applyDnsSettings,
  flushDnsCache,
  getDnsSettings,
  prepareDnsLeakTest,
  testDnsServer,
  validateDnsSettings,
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

function parseServers(
  group: ServerGroup,
  value: string,
  previous: DnsServer[],
): DnsServer[] {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, 8)
    .map((endpoint, index) => ({
      id:
        previous.find((server) => server.endpoint === endpoint)?.id ??
        `${group}-${index + 1}`,
      endpoint,
    }));
}

export function DnsSettingsPanel() {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<DnsSettings>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [result, setResult] = useState<string>();
  const servers = useMemo(
    () => (draft ? groups.flatMap((group) => draft[group]) : []),
    [draft],
  );

  useEffect(() => {
    void getDnsSettings()
      .then(setDraft)
      .catch((cause) => setError(normalizeCommandError(cause).code));
  }, []);

  async function save() {
    if (!draft) return;
    setBusy(true);
    setError(undefined);
    setResult(undefined);
    try {
      const validation = await validateDnsSettings(draft);
      if (!validation.valid) {
        setError(validation.issues[0] ?? "invalid_dns_settings");
        return;
      }
      setDraft(await applyDnsSettings(draft));
      setResult(t("network.dns.saved"));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  if (!draft)
    return (
      <section className="panel routing-section" role="status">
        {t("common.working")}
      </section>
    );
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
                value={serverText(draft[group])}
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    [group]: parseServers(
                      group,
                      event.target.value,
                      draft[group],
                    ),
                  })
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
              value={draft.hosts
                .map((host) => `${host.domain}=${host.address}`)
                .join("\n")}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  hosts: event.target.value
                    .split(/\r?\n/)
                    .map((line) => line.trim())
                    .filter(Boolean)
                    .slice(0, 128)
                    .flatMap((line) => {
                      const [domain, address] = line
                        .split("=")
                        .map((part) => part.trim());
                      return domain && address ? [{ domain, address }] : [];
                    }),
                })
              }
            />
          </label>
          <label>
            {t("network.dns.fakeFilters")}
            <textarea
              rows={4}
              value={draft.fake_ip_filters.join("\n")}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  fake_ip_filters: event.target.value
                    .split(/\r?\n/)
                    .map((line) => line.trim())
                    .filter(Boolean)
                    .slice(0, 128),
                })
              }
            />
          </label>
        </div>
      </details>
      <div className="dns-diagnostics">
        <select aria-label={t("network.dns.testServer")} id="dns-test-server">
          {servers.map((server) => (
            <option key={server.id} value={server.id}>
              {server.endpoint}
            </option>
          ))}
        </select>
        <button
          disabled={busy || !servers.length}
          onClick={() => {
            const selected =
              document.querySelector<HTMLSelectElement>(
                "#dns-test-server",
              )?.value;
            if (!selected) return;
            setBusy(true);
            void testDnsServer(selected)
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
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void flushDnsCache()
              .then(() => setResult(t("network.dns.cacheFlushed")))
              .catch((cause) => setError(normalizeCommandError(cause).code))
              .finally(() => setBusy(false));
          }}
        >
          {t("network.dns.flushCache")}
        </button>
        <button
          disabled={busy}
          onClick={() =>
            void prepareDnsLeakTest().then(({ url }) => {
              if (window.confirm(t("network.dns.leakConfirmation")))
                window.open(url, "_blank", "noopener,noreferrer");
            })
          }
        >
          {t("network.dns.leakTest")}
        </button>
      </div>
      <div className="routing-actions">
        <button
          disabled={busy}
          onClick={() => void getDnsSettings().then(setDraft)}
        >
          {t("common.refresh")}
        </button>
        <button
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
