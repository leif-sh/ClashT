import { lazy } from "react";
import { pageImports } from "./pageImports";
import { Navigate, Route, Routes } from "react-router-dom";
import { AppShell } from "../features/app-shell/AppShell";
import { DashboardPage } from "../pages/dashboard/DashboardPage";
import { NotFoundPage } from "../pages/not-found/NotFoundPage";
const SettingsPage = lazy(() =>
  pageImports.settings().then((module) => ({
    default: module.SettingsPage,
  })),
);
const ProfilesPage = lazy(() =>
  pageImports.profiles().then((module) => ({
    default: module.ProfilesPage,
  })),
);
const ProxiesPage = lazy(() =>
  pageImports.proxies().then((module) => ({
    default: module.ProxiesPage,
  })),
);
const ConnectionsPage = lazy(() =>
  pageImports.connections().then((module) => ({
    default: module.ConnectionsPage,
  })),
);
const LogsPage = lazy(() =>
  pageImports.logs().then((module) => ({
    default: module.LogsPage,
  })),
);
const RoutingPage = lazy(() =>
  pageImports.routing().then((module) => ({
    default: module.RoutingPage,
  })),
);

export function App() {
  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route index element={<Navigate to="/dashboard" replace />} />
        <Route path="/dashboard" element={<DashboardPage />} />
        <Route path="/profiles" element={<ProfilesPage />} />
        <Route path="/proxies" element={<ProxiesPage />} />
        <Route path="/routing" element={<RoutingPage />} />
        <Route path="/connections" element={<ConnectionsPage />} />
        <Route path="/logs" element={<LogsPage />} />
        <Route path="/settings" element={<SettingsPage />} />
        <Route path="*" element={<NotFoundPage />} />
      </Route>
    </Routes>
  );
}
