import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { capturePresentation } from "../network/capturePresentation";
import { useNetworkStatus } from "../network/useNetworkStatus";
import { useProfiles } from "../profiles/useProfiles";
import { useTunStatus } from "../tun/useTunStatus";

export function RuntimeSummary() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const profiles = useProfiles();
  const tun = useTunStatus();
  const activeProfile = profiles.profiles.find((profile) => profile.is_active);
  const proxyStatus = network.status.system_proxy;
  const capture = capturePresentation(proxyStatus, tun.status);

  return (
    <section
      className="runtime-summary"
      aria-label={t("dashboard.runtimeSummary")}
    >
      <article
        className={`panel summary-card summary-proxy status-surface-${capture.surfaceState}`}
      >
        <div className="summary-card-heading">
          <span className="summary-icon proxy-icon" aria-hidden="true" />
          <span>{t(capture.labelKey)}</span>
        </div>
        <strong>{t(capture.stateKey)}</strong>
        <p>{t(capture.descriptionKey)}</p>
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
