import { useTranslation } from "react-i18next";
import type { RoutingPolicy } from "../../shared/api/network";
import { useNetworkStatus } from "./useNetworkStatus";

const policies: RoutingPolicy[] = [
  "smart",
  "follow_profile",
  "global_proxy",
  "direct",
];

interface Props {
  onOpenChain: () => void;
  onOpenSpeed: () => void;
}

export function NetworkQuickControls({ onOpenChain, onOpenSpeed }: Props) {
  const { t } = useTranslation();
  const network = useNetworkStatus();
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
          <div className="network-tool-actions">
            <button onClick={onOpenChain}>{t("proxies.chain.title")}</button>
            <button onClick={onOpenSpeed}>{t("proxies.speed.title")}</button>
          </div>
        </div>
      </div>

      {network.errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${network.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
        </p>
      ) : null}
    </section>
  );
}
