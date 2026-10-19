import { SubscriptionUserAgentsPanel } from "../../features/profiles/SubscriptionUserAgentsPanel";
import { useTranslation } from "react-i18next";
import type { ThemeMode } from "../../shared/api/settings";
import { useAppSettings } from "../../shared/settings/AppSettingsProvider";
import { useTheme } from "../../shared/theme/ThemeProvider";
import { NetworkSettingsPanel } from "../../features/network/NetworkSettingsPanel";
import { DiagnosticExportPanel } from "../../features/diagnostics/DiagnosticExportPanel";
import { UpdatePanel } from "../../features/updates/UpdatePanel";
import { TunSettingsPanel } from "../../features/tun/TunSettingsPanel";
import { SwitchControl } from "../../shared/ui/SwitchControl";
import { AutostartSetting } from "../../features/autostart/AutostartSetting";
import { CoreStatusCard } from "../../features/core-status/CoreStatusCard";
import { SettingsSection } from "./SettingsSection";

const themeModes: ThemeMode[] = ["system", "light", "dark"];

export function SettingsPage() {
  const { i18n, t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { settings, loading, error, update } = useAppSettings();

  return (
    <div className="page settings-page">
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error.code}`, { defaultValue: error.message })}
        </p>
      ) : null}
      <SettingsSection
        title={t("settings.general")}
        description={t("settings.sectionDescriptions.general")}
      >
        <section className="panel settings-panel">
          <div className="setting-row">
            <div>
              <h2>{t("settings.theme")}</h2>
              <p>{t("settings.themeDescription")}</p>
            </div>
            <div className="segmented" aria-label={t("settings.theme")}>
              {themeModes.map((mode) => (
                <button
                  className={theme === mode ? "selected" : ""}
                  key={mode}
                  onClick={() => setTheme(mode)}
                >
                  {t(`settings.themeModes.${mode}`)}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div>
              <h2>{t("settings.language")}</h2>
              <p>{t("settings.languageDescription")}</p>
            </div>
            <div className="segmented" aria-label={t("settings.language")}>
              <button
                className={i18n.language.startsWith("zh") ? "selected" : ""}
                disabled={loading}
                onClick={() => void update({ language: "zh-CN" })}
              >
                中文
              </button>
              <button
                className={i18n.language.startsWith("en") ? "selected" : ""}
                disabled={loading}
                onClick={() => void update({ language: "en" })}
              >
                English
              </button>
            </div>
          </div>

          <div className="setting-row">
            <div>
              <h2>{t("settings.closeToTray")}</h2>
              <p>{t("settings.closeToTrayDescription")}</p>
            </div>
            <SwitchControl
              checked={settings.close_to_tray}
              disabled={loading}
              label={t("settings.closeToTray")}
              onCheckedChange={(checked) =>
                void update({ close_to_tray: checked })
              }
            />
          </div>

          <AutostartSetting />

          <div className="setting-row">
            <div>
              <h2>{t("settings.startCoreOnLaunch")}</h2>
              <p>{t("settings.startCoreOnLaunchDescription")}</p>
            </div>
            <SwitchControl
              checked={settings.start_core_on_launch}
              disabled={loading}
              label={t("settings.startCoreOnLaunch")}
              onCheckedChange={(checked) =>
                void update({
                  start_core_on_launch: checked,
                })
              }
            />
          </div>
        </section>
      </SettingsSection>
      <SettingsSection
        title={t("settings.subscriptionUserAgents.title")}
        description={t("settings.sectionDescriptions.subscriptions")}
      >
        <SubscriptionUserAgentsPanel />
      </SettingsSection>
      <SettingsSection
        title={t("core.title")}
        description={t("settings.sectionDescriptions.core")}
      >
        <CoreStatusCard />
      </SettingsSection>
      <SettingsSection
        title={t("tun.title")}
        description={t("settings.sectionDescriptions.tun")}
      >
        <TunSettingsPanel />
      </SettingsSection>
      <SettingsSection
        title={t("network.settingsTitle")}
        description={t("settings.sectionDescriptions.network")}
      >
        <NetworkSettingsPanel />
      </SettingsSection>
      <SettingsSection
        title={t("diagnostics.title")}
        description={t("settings.sectionDescriptions.diagnostics")}
      >
        <DiagnosticExportPanel />
      </SettingsSection>
      <SettingsSection
        title={t("updates.title")}
        description={t("settings.sectionDescriptions.updates")}
      >
        <UpdatePanel />
      </SettingsSection>
    </div>
  );
}
