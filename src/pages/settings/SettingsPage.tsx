import { useTranslation } from "react-i18next";
import type { ThemeMode } from "../../shared/api/settings";
import { useAppSettings } from "../../shared/settings/AppSettingsProvider";
import { useTheme } from "../../shared/theme/ThemeProvider";
import { NetworkSettingsPanel } from "../../features/network/NetworkSettingsPanel";
import { DiagnosticExportPanel } from "../../features/diagnostics/DiagnosticExportPanel";
import { UpdatePanel } from "../../features/updates/UpdatePanel";
import { TunSettingsPanel } from "../../features/tun/TunSettingsPanel";

const themeModes: ThemeMode[] = ["system", "light", "dark"];

export function SettingsPage() {
  const { i18n, t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { settings, loading, error, update } = useAppSettings();

  return (
    <div className="page settings-page">
      <section className="panel settings-panel">
        {error ? (
          <p className="callout error" role="alert">
            {t(`errors.${error.code}`, { defaultValue: error.message })}
          </p>
        ) : null}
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
          <button
            className={settings.close_to_tray ? "selected" : ""}
            disabled={loading}
            onClick={() =>
              void update({ close_to_tray: !settings.close_to_tray })
            }
          >
            {settings.close_to_tray
              ? t("common.enabled")
              : t("common.disabled")}
          </button>
        </div>

        <div className="setting-row">
          <div>
            <h2>{t("settings.startCoreOnLaunch")}</h2>
            <p>{t("settings.startCoreOnLaunchDescription")}</p>
          </div>
          <button
            className={settings.start_core_on_launch ? "selected" : ""}
            disabled={loading}
            onClick={() =>
              void update({
                start_core_on_launch: !settings.start_core_on_launch,
              })
            }
          >
            {settings.start_core_on_launch
              ? t("common.enabled")
              : t("common.disabled")}
          </button>
        </div>
      </section>
      <UpdatePanel />
      <NetworkSettingsPanel />
      <TunSettingsPanel />
      <DiagnosticExportPanel />
    </div>
  );
}
