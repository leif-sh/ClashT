import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { getAppInfo, type AppInfo } from "../../shared/api/app";
import type { CoreStatus } from "../../shared/api/core";

const phaseTranslationKeys = {
  stopped: "core.phase.stopped",
  starting: "core.phase.starting",
  running: "core.phase.running",
  stopping: "core.phase.stopping",
  error: "core.phase.error",
} as const;

export function EnvironmentSummary({
  coreStatus,
  readInfo = getAppInfo,
}: {
  coreStatus: CoreStatus;
  readInfo?: () => Promise<AppInfo>;
}) {
  const { t } = useTranslation();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let disposed = false;
    void readInfo()
      .then((next) => {
        if (!disposed) {
          setInfo(next);
          setFailed(false);
        }
      })
      .catch(() => {
        if (!disposed) setFailed(true);
      });
    return () => {
      disposed = true;
    };
  }, [readInfo]);

  const unavailable = failed ? t("resources.unavailable") : "—";

  return (
    <section
      className="environment-summary"
      aria-label={t("dashboard.environmentSummary")}
    >
      <article className="panel summary-card summary-core-info">
        <div className="summary-card-heading">
          <span className="summary-icon core-info-icon" aria-hidden="true" />
          <span>{t("dashboard.coreInfo")}</span>
        </div>
        <strong>mihomo</strong>
        <p>{info?.core_version ?? unavailable}</p>
        <small className={`environment-state state-${coreStatus.phase}`}>
          {t(phaseTranslationKeys[coreStatus.phase])}
        </small>
      </article>

      <article className="panel summary-card summary-system-info">
        <div className="summary-card-heading">
          <span className="summary-icon system-info-icon" aria-hidden="true" />
          <span>{t("dashboard.systemInfo")}</span>
        </div>
        <strong>{info?.system.version ?? unavailable}</strong>
        <p>
          {info
            ? t("dashboard.systemArchitecture", {
                value: info.system.architecture,
              })
            : unavailable}
        </p>
      </article>
    </section>
  );
}
