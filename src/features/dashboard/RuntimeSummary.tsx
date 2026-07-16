import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { useNetworkStatus } from "../network/useNetworkStatus";
import { useProfiles } from "../profiles/useProfiles";

export function RuntimeSummary() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const profiles = useProfiles();
  const activeProfile = profiles.profiles.find((profile) => profile.is_active);
  const proxyState = network.status.system_proxy.state;

  return (
    <section
      className="runtime-summary"
      aria-label={t("dashboard.runtimeSummary")}
    >
      <article
        className={`panel summary-card summary-proxy status-surface-${proxyState}`}
      >
        <div className="summary-card-heading">
          <span className="summary-icon proxy-icon" aria-hidden="true" />
          <span>{t("dashboard.systemProxy")}</span>
        </div>
        <strong>{t(`network.systemProxyState.${proxyState}`)}</strong>
        <p>
          {proxyState === "managed"
            ? t("dashboard.systemProxyManaged")
            : t("dashboard.systemProxyIdle")}
        </p>
        <Link to="/proxies">{t("dashboard.openProxies")}</Link>
      </article>

      <article className="panel summary-card summary-mode">
        <div className="summary-card-heading">
          <span className="summary-icon mode-icon" aria-hidden="true" />
          <span>{t("dashboard.currentMode")}</span>
        </div>
        <strong>{t(`network.modes.${network.status.mode}`)}</strong>
        <p>{t(`network.modeDescriptions.${network.status.mode}`)}</p>
      </article>

      <article className="panel summary-card">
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
