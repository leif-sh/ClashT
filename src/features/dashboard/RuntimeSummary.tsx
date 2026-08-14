import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import type { ProxyCatalog } from "../../shared/api/proxy";
import { useNetworkStatus } from "../network/useNetworkStatus";
import { useProfiles } from "../profiles/useProfiles";
import { useProxyCatalog } from "../proxies/useProxyCatalog";

export function currentProxyNode(catalog: ProxyCatalog | null) {
  let group =
    catalog?.groups.find((item) => item.name === "GLOBAL") ??
    catalog?.groups.find((item) => item.current);
  const visited = new Set<string>();
  while (group?.current && !visited.has(group.name)) {
    visited.add(group.name);
    const nested = catalog?.groups.find((item) => item.name === group?.current);
    if (!nested) break;
    group = nested;
  }
  if (!group?.current) return null;
  const current = group.current;
  return (
    group.nodes.find((node) => node.name === current) ??
    catalog?.groups
      .flatMap((item) => item.nodes)
      .find((node) => node.name === current) ?? {
      name: current,
      proxy_type: "",
      delay_ms: null,
      availability: "unknown" as const,
    }
  );
}

export function RuntimeSummary() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const profiles = useProfiles();
  const proxies = useProxyCatalog();
  const activeProfile = profiles.profiles.find((profile) => profile.is_active);
  const currentNode = currentProxyNode(proxies.catalog);

  return (
    <section
      className="runtime-summary"
      aria-label={t("dashboard.runtimeSummary")}
    >
      <article className="panel summary-card summary-proxy">
        <div className="summary-card-heading">
          <span className="summary-icon proxy-icon" aria-hidden="true" />
          <span>{t("dashboard.currentNode")}</span>
        </div>
        <strong>
          {proxies.loading
            ? t("common.working")
            : (currentNode?.name ?? t("proxies.noSelection"))}
        </strong>
        <p>
          {currentNode
            ? [
                currentNode.proxy_type,
                currentNode.delay_ms === null
                  ? null
                  : `${currentNode.delay_ms} ms`,
              ]
                .filter(Boolean)
                .join(" · ") || t("proxies.availability.unknown")
            : t("dashboard.currentNodeEmpty")}
        </p>
        <Link to="/proxies">{t("dashboard.openProxies")}</Link>
      </article>

      <article className="panel summary-card summary-mode">
        <div className="summary-card-heading">
          <span className="summary-icon mode-icon" aria-hidden="true" />
          <span>{t("dashboard.currentRoutingPolicy")}</span>
        </div>
        <strong>
          {t(`network.policies.${network.status.routing_policy}.name`)}
        </strong>
        <p>
          {t(`network.policies.${network.status.routing_policy}.description`)}
        </p>
      </article>

      <article className="panel summary-card summary-profile">
        <div className="summary-card-heading">
          <span className="summary-icon profile-icon" aria-hidden="true" />
          <span>{t("dashboard.activeProfile")}</span>
        </div>
        <strong>{activeProfile?.name ?? t("common.none")}</strong>
        <p>
          {t("dashboard.profileCount", { count: profiles.profiles.length })}
        </p>
        <Link to="/profiles">{t("dashboard.manageProfiles")}</Link>
      </article>
    </section>
  );
}
