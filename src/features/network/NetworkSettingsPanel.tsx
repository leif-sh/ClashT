import { useState } from "react";
import { useTranslation } from "react-i18next";
import { systemProxyStateKey } from "./systemProxyPresentation";
import { useNetworkStatus } from "./useNetworkStatus";

export function NetworkSettingsPanel() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const [bypassDraft, setBypassDraft] = useState("");
  const [bypassEdited, setBypassEdited] = useState(false);
  const busy = network.loading || network.operation !== null;
  const bypass = bypassEdited ? bypassDraft : network.status.bypass.join("\n");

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
          <h2>{t("network.lan")}</h2>
        </div>
        <button
          aria-pressed={network.status.allow_lan}
          className={network.status.allow_lan ? "selected" : ""}
          disabled={busy}
          onClick={toggleLan}
        >
          {network.status.allow_lan
            ? t("common.enabled")
            : t("common.disabled")}
        </button>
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
