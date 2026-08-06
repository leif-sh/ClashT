import { useTranslation } from "react-i18next";
import type { RoutingPolicy } from "../../shared/api/network";
import { systemProxyStateKey } from "./systemProxyPresentation";
import { useNetworkStatus } from "./useNetworkStatus";

const policies: RoutingPolicy[] = [
  "smart",
  "follow_profile",
  "global_proxy",
  "direct",
];

export function NetworkQuickControls() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const proxyStatus = network.status.system_proxy;
  const proxyState = proxyStatus.state;
  const busy = network.loading || network.operation !== null;

  return (
    <section
      className="panel network-quick"
      aria-labelledby="network-quick-title"
    >
      <div className="network-quick-heading">
        <div>
          <p className="eyebrow">NETWORK CONTROL</p>
          <h2 id="network-quick-title">{t("network.quickTitle")}</h2>
        </div>
        <span className={`status-pill status-${proxyState}`}>
          <span aria-hidden="true" />
          {t(`network.systemProxyState.${systemProxyStateKey(proxyStatus)}`)}
        </span>
      </div>

      {network.errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${network.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
        </p>
      ) : null}

      <div className="network-quick-actions">
        <div className="segmented" aria-label={t("network.routingPolicy")}>
          {policies.map((policy) => (
            <button
              aria-pressed={network.status.routing_policy === policy}
              className={
                network.status.routing_policy === policy ? "selected" : ""
              }
              disabled={
                busy ||
                (policy === "global_proxy" &&
                  !network.status.global_proxy_available)
              }
              key={policy}
              onClick={() => void network.setPolicy(policy)}
              title={
                policy === "global_proxy" &&
                !network.status.global_proxy_available
                  ? t("network.globalUnavailable")
                  : undefined
              }
            >
              {t(`network.policies.${policy}.name`)}
            </button>
          ))}
        </div>
        <button
          aria-pressed={proxyState === "managed"}
          className={
            proxyState === "managed" ? "proxy-toggle active" : "proxy-toggle"
          }
          disabled={
            busy ||
            proxyState === "guard_corrupt" ||
            proxyState === "recovery_required"
          }
          onClick={() => void network.toggleSystemProxy()}
        >
          <span aria-hidden="true" />
          {network.operation === "systemProxy"
            ? t("common.working")
            : proxyState === "managed"
              ? t("network.disableSystemProxy")
              : t("network.enableSystemProxy")}
        </button>
      </div>
    </section>
  );
}
