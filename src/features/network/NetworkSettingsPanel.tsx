import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RoutingPolicy } from "../../shared/api/network";
import {
  checkRoutingRule,
  type RuleCheckResult,
} from "../../shared/api/network";
import { normalizeCommandError } from "../../shared/api/errors";
import { getTunStatus } from "../../shared/api/tun";
import { SwitchControl } from "../../shared/ui/SwitchControl";
import {
  systemProxyDescriptionKey,
  systemProxyStateKey,
} from "./systemProxyPresentation";
import { useNetworkStatus } from "./useNetworkStatus";
import { useRoutingAssets } from "./useRoutingAssets";

export function NetworkSettingsPanel() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const routingAssets = useRoutingAssets();
  const [tunActive, setTunActive] = useState(false);
  const [bypassDraft, setBypassDraft] = useState("");
  const [bypassEdited, setBypassEdited] = useState(false);
  const [ruleTarget, setRuleTarget] = useState("");
  const [ruleResult, setRuleResult] = useState<RuleCheckResult | null>(null);
  const [ruleChecking, setRuleChecking] = useState(false);
  const [ruleError, setRuleError] = useState<string | null>(null);
  const busy = network.loading || network.operation !== null;
  const bypass = bypassEdited ? bypassDraft : network.status.bypass.join("\n");
  const policies: RoutingPolicy[] = [
    "smart",
    "follow_profile",
    "global_proxy",
    "direct",
  ];
  useEffect(() => {
    void getTunStatus()
      .then((status) => setTunActive(status.phase === "running"))
      .catch(() => setTunActive(false));
  }, []);
  const dnsSource =
    network.status.routing_policy === "smart"
      ? "smart"
      : tunActive
        ? "managed_tun"
        : "subscription";

  const toggleLan = () => {
    const next = !network.status.allow_lan;
    if (next && !window.confirm(t("network.lanConfirmation"))) return;
    void network.setLan(next, next);
  };

  return (
    <section
      className="panel settings-panel network-settings"
      aria-labelledby="network-settings-title"
    >
      <div className="panel-heading">
        <div>
          <p className="eyebrow">NETWORK POLICY</p>
          <h2 id="network-settings-title">{t("network.settingsTitle")}</h2>
        </div>
        <span
          className={`status-pill status-${network.status.system_proxy.state}`}
        >
          <span aria-hidden="true" />
          {t(
            `network.systemProxyState.${systemProxyStateKey(network.status.system_proxy)}`,
          )}
        </span>
      </div>

      {network.errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${network.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
        </p>
      ) : null}

      <div className="setting-row">
        <div>
          <h2>{t("network.systemProxy")}</h2>
          <p>
            {t(
              `dashboard.${systemProxyDescriptionKey(network.status.system_proxy)}`,
            )}
          </p>
        </div>
        <SwitchControl
          checked={network.status.system_proxy.state === "managed"}
          disabled={
            busy ||
            tunActive ||
            network.status.system_proxy.state === "guard_corrupt" ||
            network.status.system_proxy.state === "recovery_required"
          }
          label={
            tunActive
              ? t("network.captureState.tun")
              : network.operation === "systemProxy"
                ? t("common.working")
                : network.status.system_proxy.state === "managed"
                  ? t("network.disableSystemProxy")
                  : t("network.enableSystemProxy")
          }
          onCheckedChange={() => void network.toggleSystemProxy()}
        />
      </div>

      <fieldset className="routing-policy-fieldset" disabled={busy}>
        <legend>{t("network.routingPolicy")}</legend>
        <p>{t("network.routingPolicyDescription")}</p>
        <div className="routing-policy-grid">
          {policies.map((policy) => {
            const unavailable =
              policy === "global_proxy" &&
              !network.status.global_proxy_available;
            return (
              <label
                className={
                  network.status.routing_policy === policy
                    ? "routing-policy-card selected"
                    : "routing-policy-card"
                }
                key={policy}
              >
                <input
                  checked={network.status.routing_policy === policy}
                  disabled={unavailable}
                  name="routing-policy"
                  onChange={() => void network.setPolicy(policy)}
                  type="radio"
                  value={policy}
                />
                <span className="routing-policy-card-heading">
                  <strong>{t(`network.policies.${policy}.name`)}</strong>
                  {policy === "smart" ? (
                    <small>{t("network.recommended")}</small>
                  ) : null}
                </span>
                <span>{t(`network.policies.${policy}.description`)}</span>
                {unavailable ? <em>{t("network.globalUnavailable")}</em> : null}
              </label>
            );
          })}
        </div>
      </fieldset>

      <section
        className="routing-assets-card"
        aria-labelledby="routing-assets-title"
      >
        <div className="routing-assets-heading">
          <div>
            <h2 id="routing-assets-title">
              {t("network.routingAssets.title")}
            </h2>
            <p>{t("network.routingAssets.description")}</p>
          </div>
          <span
            className={`status-pill status-${routingAssets.status?.update_state ?? "idle"}`}
          >
            <span aria-hidden="true" />
            {t(
              `network.routingAssets.states.${routingAssets.status?.update_state ?? "idle"}`,
            )}
          </span>
        </div>
        {routingAssets.errorCode ? (
          <p className="callout error" role="alert">
            {t(`errors.${routingAssets.errorCode}`, {
              defaultValue: t("errors.unknown"),
            })}
          </p>
        ) : null}
        <dl className="routing-assets-grid">
          <div>
            <dt>{t("network.routingAssets.activeVersion")}</dt>
            <dd>{routingAssets.status?.active_version ?? "—"}</dd>
          </div>
          <div>
            <dt>{t("network.routingAssets.lastChecked")}</dt>
            <dd>
              {routingAssets.status?.last_checked_at
                ? new Date(
                    routingAssets.status.last_checked_at,
                  ).toLocaleString()
                : t("common.never")}
            </dd>
          </div>
          <div>
            <dt>{t("network.routingAssets.nextCheck")}</dt>
            <dd>
              {routingAssets.status?.next_check_at
                ? new Date(routingAssets.status.next_check_at).toLocaleString()
                : "—"}
            </dd>
          </div>
          <div>
            <dt>{t("network.dns.source")}</dt>
            <dd>{t(`network.dns.sources.${dnsSource}`)}</dd>
          </div>
        </dl>
        <div className="actions">
          <button
            disabled={
              busy || routingAssets.loading || routingAssets.operation !== null
            }
            onClick={() => void routingAssets.check()}
          >
            {routingAssets.operation === "check"
              ? t("common.working")
              : t("network.routingAssets.check")}
          </button>
          <button
            disabled={
              busy || routingAssets.loading || routingAssets.operation !== null
            }
            onClick={() => {
              if (
                window.confirm(t("network.routingAssets.restoreConfirmation"))
              ) {
                void routingAssets.restore();
              }
            }}
          >
            {routingAssets.operation === "restore"
              ? t("common.working")
              : t("network.routingAssets.restore")}
          </button>
        </div>
        <small>{t("network.routingAssets.securityNote")}</small>
      </section>

      <form
        className="rule-checker"
        onSubmit={(event) => {
          event.preventDefault();
          setRuleChecking(true);
          setRuleError(null);
          void checkRoutingRule(ruleTarget)
            .then(setRuleResult)
            .catch((error) => {
              setRuleResult(null);
              setRuleError(normalizeCommandError(error).code);
            })
            .finally(() => setRuleChecking(false));
        }}
      >
        <div>
          <h2>{t("network.ruleCheck.title")}</h2>
          <p>{t("network.ruleCheck.description")}</p>
        </div>
        <div className="rule-check-controls">
          <label>
            <span>{t("network.ruleCheck.target")}</span>
            <input
              maxLength={253}
              onChange={(event) => setRuleTarget(event.target.value)}
              placeholder={t("network.ruleCheck.placeholder")}
              value={ruleTarget}
            />
          </label>
          <button
            disabled={busy || ruleChecking || !ruleTarget.trim()}
            type="submit"
          >
            {ruleChecking ? t("common.working") : t("network.ruleCheck.action")}
          </button>
        </div>
        {ruleError ? (
          <p className="callout error" role="alert">
            {t(`errors.${ruleError}`, { defaultValue: t("errors.unknown") })}
          </p>
        ) : null}
        {ruleResult ? (
          <output className="rule-check-result" aria-live="polite">
            <span
              className={`route-decision route-${ruleResult.route_decision}`}
            >
              {t(`connections.route.${ruleResult.route_decision}`)}
            </span>
            <strong>{ruleResult.rule || t("common.unknown")}</strong>
            <span>{ruleResult.rule_payload || "—"}</span>
            <small>{t("network.ruleCheck.predictionNotice")}</small>
          </output>
        ) : null}
      </form>

      <div className="setting-row">
        <div>
          <h2>{t("network.lan")}</h2>
        </div>
        <SwitchControl
          checked={network.status.allow_lan}
          disabled={busy}
          label={t("network.lan")}
          onCheckedChange={toggleLan}
        />
      </div>

      <details className="bypass-editor">
        <summary>{t("network.bypass")}</summary>
        <div className="bypass-editor-content">
          <p id="proxy-bypass-help">{t("network.bypassDescription")}</p>
          <textarea
            aria-label={t("network.bypass")}
            aria-describedby="proxy-bypass-help"
            id="proxy-bypass"
            onChange={(event) => {
              setBypassDraft(event.target.value);
              setBypassEdited(true);
            }}
            rows={4}
            value={bypass}
          />
          <div className="actions">
            <button
              disabled={busy}
              onClick={() => {
                void network.saveBypass(bypass.split(/\r?\n/)).then((saved) => {
                  if (saved) setBypassEdited(false);
                });
              }}
            >
              {network.operation === "bypass"
                ? t("common.working")
                : t("common.save")}
            </button>
            <button
              disabled={busy}
              onClick={() => {
                setBypassEdited(false);
                void network.refresh();
              }}
            >
              {t("common.refresh")}
            </button>
          </div>
        </div>
      </details>
    </section>
  );
}
