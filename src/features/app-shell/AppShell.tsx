import { NavLink, Outlet } from "react-router-dom";
import { useTranslation } from "react-i18next";

export function AppShell() {
  const { t } = useTranslation();

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark">CZ</span>
          <div>
            <strong>clashT</strong>
            <small>{t("app.stage")}</small>
          </div>
        </div>

        <nav aria-label={t("navigation.label")}>
          <NavLink to="/dashboard">{t("navigation.dashboard")}</NavLink>
          <NavLink to="/profiles">{t("navigation.profiles")}</NavLink>
          <NavLink to="/settings">{t("navigation.settings")}</NavLink>
        </nav>

        <p className="sidebar-note">{t("app.foundationNote")}</p>
      </aside>

      <main className="workspace">
        <Outlet />
      </main>
    </div>
  );
}
