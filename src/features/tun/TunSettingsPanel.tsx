import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useTunStatus } from "./useTunStatus";

export function TunSettingsPanel() {
  const { t } = useTranslation();
  const tun = useTunStatus();
  const dialog = useRef<HTMLDialogElement>(null);
  const [confirmationStep, setConfirmationStep] = useState<1 | 2>(1);
  const [strictRoute, setStrictRoute] = useState(false);
  const [fallback, setFallback] = useState(true);
  const busy = tun.loading || tun.operation !== null;
  const unavailable = ["install_corrupt", "version_mismatch"].includes(
    tun.status.component,
  );
  const active = ["running", "recovering", "preparing"].includes(
    tun.status.phase,
  );

  useEffect(() => {
    if (!dialog.current?.open) {
      setStrictRoute(tun.status.strict_route);
      setFallback(tun.status.fallback_to_system_proxy);
    }
  }, [tun.status.fallback_to_system_proxy, tun.status.strict_route]);

  const openConfirmation = () => {
    setConfirmationStep(1);
    dialog.current?.showModal();
  };

  const closeConfirmation = () => dialog.current?.close();

  const resetConfirmation = () => {
    setConfirmationStep(1);
    setStrictRoute(tun.status.strict_route);
    setFallback(tun.status.fallback_to_system_proxy);
  };

  const runRepair = () => {
    void tun.repair();
  };

  return (
    <section
      className="panel tun-settings-panel"
      aria-labelledby="tun-settings-title"
    >
      <div className="panel-heading tun-heading">
        <div className="tun-title-group">
          <span className="tun-shield" aria-hidden="true">
            <svg viewBox="0 0 24 24">
              <path d="M12 3 19 6v5c0 4.8-2.7 8.2-7 10-4.3-1.8-7-5.2-7-10V6l7-3Z" />
              <path d="m9.5 12 1.7 1.7 3.6-4" />
            </svg>
          </span>
          <div>
            <p className="eyebrow">EXPERIMENTAL CAPTURE</p>
            <h2 id="tun-settings-title">{t("tun.title")}</h2>
            <p>{t("tun.description")}</p>
          </div>
        </div>
        <div className="tun-heading-status">
          <span className={`tun-status tun-status-${tun.status.component}`}>
            <span aria-hidden="true" />
            {tun.loading
              ? t("tun.status.loading")
              : t(`tun.status.${tun.status.component}`)}
          </span>
          <small>
            {t("tun.serviceVersion", {
              version: tun.status.service_version ?? t("common.unknown"),
            })}
          </small>
        </div>
      </div>

      {tun.errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${tun.errorCode}`, { defaultValue: t("errors.unknown") })}
        </p>
      ) : null}

      {unavailable ? (
        <div className="tun-unavailable" role="status">
          <strong>{t(`tun.unavailable.${tun.status.component}.title`)}</strong>
          <p>{t(`tun.unavailable.${tun.status.component}.description`)}</p>
          <p className="callout warning">{t("tun.repairInstaller")}</p>
        </div>
      ) : (
        <>
          <div className="tun-runtime-grid">
            <div>
              <span>{t("tun.captureStack")}</span>
              <strong>mixed / system stack</strong>
              <small>{t("tun.captureStackDescription")}</small>
            </div>
            <div>
              <span>{t("tun.coreOwner")}</span>
              <strong>{t(`tun.owner.${tun.status.core_owner}`)}</strong>
              <small>{t("tun.adapterManaged")}</small>
            </div>
            <div>
              <span>{t("tun.health")}</span>
              <strong>
                {tun.status.last_healthy_at ?? t("tun.healthUnavailable")}
              </strong>
              <small>
                {t("tun.recoveryAttempts", {
                  count: tun.status.recovery_attempts,
                })}
              </small>
            </div>
          </div>

          <div className="tun-policy-summary">
            <span>{t("tun.policy.autoRoute")}</span>
            <span>{t("tun.policy.dnsHijack")}</span>
            <span>
              {fallback
                ? t("tun.policy.fallbackEnabled")
                : t("tun.policy.fallbackDisabled")}
            </span>
          </div>

          <details className="tun-advanced">
            <summary>{t("tun.advanced")}</summary>
            <label className="tun-checkbox">
              <input
                checked={strictRoute}
                disabled={busy || active}
                onChange={(event) => setStrictRoute(event.target.checked)}
                type="checkbox"
              />
              <span>
                <strong>{t("tun.strictRoute")}</strong>
                <small>{t("tun.strictRouteWarning")}</small>
              </span>
            </label>
          </details>

          {tun.status.phase === "recovery_required" ? (
            <div className="tun-recovery" role="alert">
              <div>
                <strong>{t("tun.recovery.title")}</strong>
                <p>{t("tun.recovery.description")}</p>
              </div>
              <div className="actions">
                <button className="primary" disabled={busy} onClick={runRepair}>
                  {tun.operation === "repair"
                    ? t("common.working")
                    : t("tun.recovery.repair")}
                </button>
                <button disabled={busy} onClick={runRepair}>
                  {t("tun.recovery.turnOff")}
                </button>
                <button
                  disabled={busy}
                  onClick={() =>
                    document
                      .getElementById("diagnostic-export")
                      ?.scrollIntoView({ behavior: "smooth", block: "start" })
                  }
                >
                  {t("tun.recovery.diagnostics")}
                </button>
              </div>
            </div>
          ) : (
            <div className="tun-main-control">
              <div>
                <strong>
                  {active ? t("tun.control.active") : t("tun.control.inactive")}
                </strong>
                <p>
                  {tun.status.phase === "recovering"
                    ? t("tun.control.recovering")
                    : t("tun.control.description")}
                </p>
              </div>
              {active ? (
                <button
                  className="danger-button"
                  disabled={busy || tun.status.phase !== "running"}
                  onClick={() => void tun.disable()}
                >
                  {tun.operation === "disable"
                    ? t("common.working")
                    : t("tun.control.disable")}
                </button>
              ) : (
                <button
                  className="primary"
                  disabled={busy}
                  onClick={openConfirmation}
                >
                  {t("tun.control.enable")}
                </button>
              )}
            </div>
          )}
        </>
      )}

      <p className="tun-installer-note">{t("tun.installerManaged")}</p>

      <dialog className="tun-dialog" ref={dialog} onClose={resetConfirmation}>
        <form method="dialog" onSubmit={(event) => event.preventDefault()}>
          <p className="eyebrow">
            {t("tun.confirm.step", { current: confirmationStep, total: 2 })}
          </p>
          <h2>
            {confirmationStep === 1
              ? t("tun.confirm.impactTitle")
              : t("tun.confirm.fallbackTitle")}
          </h2>
          {confirmationStep === 1 ? (
            <>
              <p>{t("tun.confirm.impactDescription")}</p>
              <ul>
                <li>{t("tun.confirm.impactAdmin")}</li>
                <li>{t("tun.confirm.impactNetwork")}</li>
                <li>{t("tun.confirm.impactProxy")}</li>
              </ul>
            </>
          ) : (
            <label className="tun-checkbox tun-fallback-choice">
              <input
                checked={fallback}
                onChange={(event) => setFallback(event.target.checked)}
                type="checkbox"
              />
              <span>
                <strong>{t("tun.confirm.fallbackLabel")}</strong>
                <small>{t("tun.confirm.fallbackDescription")}</small>
              </span>
            </label>
          )}
          <div className="tun-dialog-actions">
            <button type="button" onClick={closeConfirmation}>
              {t("common.cancel")}
            </button>
            {confirmationStep === 1 ? (
              <button
                className="primary"
                type="button"
                onClick={() => setConfirmationStep(2)}
              >
                {t("tun.confirm.continue")}
              </button>
            ) : (
              <button
                className="primary"
                disabled={busy}
                type="button"
                onClick={() => {
                  closeConfirmation();
                  void tun.enable({
                    confirmed: true,
                    fallback_to_system_proxy: fallback,
                    strict_route: strictRoute,
                  });
                }}
              >
                {t("tun.confirm.enable")}
              </button>
            )}
          </div>
        </form>
      </dialog>
    </section>
  );
}
