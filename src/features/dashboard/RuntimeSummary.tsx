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
          <svg
            className="summary-icon proxy-icon"
            aria-hidden="true"
            viewBox="0 0 24 24"
          >
            <circle cx="12" cy="12" r="3" />
            <path d="M12 3v6m0 6v6M3 12h6m6 0h6M5.6 5.6l4.2 4.2m4.4 4.4 4.2 4.2m0-12.8-4.2 4.2m-4.4 4.4-4.2 4.2" />
          </svg>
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
          <svg
            className="summary-icon mode-icon"
            aria-hidden="true"
            viewBox="0 0 24 24"
          >
            <path d="M4 7h8a4 4 0 0 1 4 4v6" />
            <path d="m13 14 3 3 3-3M4 17h5M4 12h4" />
          </svg>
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
          <svg
            className="summary-icon profile-icon"
            aria-hidden="true"
            viewBox="0 0 24 24"
          >
            <path d="M6 4h10l3 3v13H6V4Z" />
            <path d="M16 4v4h4M9 12h7M9 16h5" />
          </svg>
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
