import { Suspense, useEffect, useState } from "react";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getAppInfo } from "../../shared/api/app";
import { onImportPreviewReady } from "../../shared/api/profiles";
import { capturePresentation } from "../network/capturePresentation";
import { useNetworkStatus } from "../network/useNetworkStatus";
import { useTunStatus } from "../tun/useTunStatus";
import { useUpdates } from "../updates/UpdateProvider";
import { preloadNavigation } from "../../app/pageImports";

const appIcon = new URL("../../../src-tauri/icons/icon.png", import.meta.url)
  .href;

type NavigationIcon =
  | "dashboard"
  | "profiles"
  | "proxies"
  | "routing"
  | "connections"
  | "logs"
  | "settings";
type PageKey =
  | "dashboard"
  | "profiles"
  | "proxies"
  | "routing"
  | "connections"
  | "logs"
  | "settings"
  | "notFound";

function NavIcon({ name }: { name: NavigationIcon }) {
  return (
    <svg
      aria-hidden="true"
      className="nav-icon"
      fill="none"
      viewBox="0 0 24 24"
    >
      {name === "dashboard" && (
        <>
          <path d="M4 13h6V4H4v9Z" />
          <path d="M14 20h6V11h-6v9ZM4 20h6v-3H4v3ZM14 7h6V4h-6v3Z" />
        </>
      )}
      {name === "profiles" && (
        <>
          <path d="M5 4h11a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z" />
          <path d="M7 8h7M7 12h7M7 16h4M18 8h3v10a2 2 0 0 1-2 2h-3" />
        </>
      )}
      {name === "settings" && (
        <>
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1-2.8 2.8-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.6v.2h-4V21a1.7 1.7 0 0 0-1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1L4.2 17l.1-.1a1.7 1.7 0 0 0 .3-1.9A1.7 1.7 0 0 0 3 14H2.8v-4H3a1.7 1.7 0 0 0 1.6-1 1.7 1.7 0 0 0-.3-1.9L4.2 7 7 4.2l.1.1A1.7 1.7 0 0 0 9 4.6a1.7 1.7 0 0 0 1-1.6v-.2h4V3a1.7 1.7 0 0 0 1 1.6 1.7 1.7 0 0 0 1.9-.3l.1-.1L19.8 7l-.1.1a1.7 1.7 0 0 0-.3 1.9 1.7 1.7 0 0 0 1.6 1h.2v4H21a1.7 1.7 0 0 0-1.6 1Z" />
        </>
      )}
      {name === "proxies" && (
        <>
          <circle cx="12" cy="12" r="8" />
          <path d="M4 12h16M12 4c2.4 2.2 3.6 4.9 3.6 8S14.4 17.8 12 20c-2.4-2.2-3.6-4.9-3.6-8S9.6 6.2 12 4Z" />
        </>
      )}
      {name === "connections" && (
        <>
          <path d="M5 7h14M5 12h14M5 17h14" />
          <circle cx="8" cy="7" r="2" />
          <circle cx="16" cy="12" r="2" />
          <circle cx="10" cy="17" r="2" />
        </>
      )}
      {name === "routing" && (
        <>
          <path d="M4 6h10M18 6h2M4 12h2M10 12h10M4 18h7M15 18h5" />
          <circle cx="16" cy="6" r="2" />
          <circle cx="8" cy="12" r="2" />
          <circle cx="13" cy="18" r="2" />
        </>
      )}
      {name === "logs" && (
        <>
          <path d="M5 3h11l3 3v15H5V3Z" />
          <path d="M9 9h6M9 13h6M9 17h4" />
        </>
      )}
    </svg>
  );
}

function WindowControls() {
  const { t } = useTranslation();

  return (
    <div className="window-controls" aria-label={t("windowControls.label")}>
      <button
        type="button"
        aria-label={t("windowControls.minimize")}
        title={t("windowControls.minimize")}
        onClick={() => {
          if (isTauri()) void getCurrentWindow().minimize();
        }}
      >
        <svg aria-hidden="true" viewBox="0 0 16 16">
          <path d="M3.5 8.5h9" />
        </svg>
      </button>
      <button
        type="button"
        aria-label={t("windowControls.maximizeRestore")}
        title={t("windowControls.maximizeRestore")}
        onClick={() => {
          if (isTauri()) void getCurrentWindow().toggleMaximize();
        }}
      >
        <svg aria-hidden="true" viewBox="0 0 16 16">
          <rect x="3.5" y="3.5" width="9" height="9" rx="0.8" />
        </svg>
      </button>
      <button
        className="window-control-close"
        type="button"
        aria-label={t("windowControls.close")}
        title={t("windowControls.close")}
        onClick={() => {
          if (isTauri()) void getCurrentWindow().close();
        }}
      >
        <svg aria-hidden="true" viewBox="0 0 16 16">
          <path d="m4 4 8 8M12 4l-8 8" />
        </svg>
      </button>
    </div>
  );
}

export function AppShell() {
  const { t } = useTranslation();
  const network = useNetworkStatus();
  const tun = useTunStatus();
  const capture = capturePresentation(network.status.system_proxy, tun.status);
  const { state: updateState } = useUpdates();
  const [version, setVersion] = useState<string>();
  const updateLocked = ["preparing", "installing"].includes(updateState.status);
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const page: PageKey = pathname.startsWith("/profiles")
    ? "profiles"
    : pathname.startsWith("/proxies")
      ? "proxies"
      : pathname.startsWith("/routing")
        ? "routing"
        : pathname.startsWith("/connections")
          ? "connections"
          : pathname.startsWith("/logs")
            ? "logs"
            : pathname.startsWith("/settings")
              ? "settings"
              : pathname.startsWith("/dashboard")
                ? "dashboard"
                : "notFound";

  useEffect(() => {
    let active = true;
    void getAppInfo()
      .then((info) => {
        if (active) setVersion(info.version);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onImportPreviewReady((previewId) => {
      if (disposed) return;
      sessionStorage.setItem("clasht.importPreviewId", previewId);
      navigate("/profiles");
    }).then((listener) => {
      if (disposed) listener();
      else unlisten = listener;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [navigate]);

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <img className="brand-mark" src={appIcon} alt="" />
          <div>
            <strong>clashT</strong>
            <small>NETWORK DESKTOP</small>
          </div>
        </div>

        <nav
          aria-label={t("navigation.label")}
          onPointerOver={(event) => preloadNavigation(event.target)}
          onFocusCapture={(event) => preloadNavigation(event.target)}
        >
          <NavLink to="/dashboard">
            <NavIcon name="dashboard" />
            {t("navigation.dashboard")}
          </NavLink>
          <NavLink to="/profiles">
            <NavIcon name="profiles" />
            {t("navigation.profiles")}
          </NavLink>
          <NavLink to="/proxies">
            <NavIcon name="proxies" />
            {t("navigation.proxies")}
          </NavLink>
          <NavLink to="/routing">
            <NavIcon name="routing" />
            {t("navigation.routing")}
          </NavLink>
          <NavLink to="/connections">
            <NavIcon name="connections" />
            {t("navigation.connections")}
          </NavLink>
          <NavLink to="/logs">
            <NavIcon name="logs" />
            {t("navigation.logs")}
          </NavLink>
          <NavLink to="/settings">
            <NavIcon name="settings" />
            {t("navigation.settings")}
          </NavLink>
        </nav>

        <div
          className={`sidebar-status status-surface-${capture.surfaceState}`}
        >
          <span className="sidebar-status-icon" aria-hidden="true" />
          <div className="sidebar-status-copy">
            <small>{t(capture.labelKey)}</small>
            <strong>{t(capture.stateKey)}</strong>
            <span className="sidebar-version">
              v{version ?? t("common.unknown")}
            </span>
          </div>
        </div>
      </aside>

      <div className="app-main">
        <header className="topbar" data-tauri-drag-region>
          <div className="topbar-title" data-tauri-drag-region>
            <p className="topbar-path">
              CLASHT / {page === "notFound" ? "404" : page.toUpperCase()}
            </p>
            <h1>{t(`${page}.title`)}</h1>
          </div>
          <p data-tauri-drag-region>{t(`${page}.description`)}</p>
          <div className="topbar-actions">
            <WindowControls />
          </div>
        </header>

        <main
          className="workspace"
          inert={updateLocked}
          aria-busy={updateLocked}
        >
          <Suspense
            fallback={
              <div className="panel" role="status">
                {t("common.working")}
              </div>
            }
          >
            <Outlet />
          </Suspense>
        </main>
      </div>
    </div>
  );
}
