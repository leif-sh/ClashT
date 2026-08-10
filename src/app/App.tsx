import { Navigate, Route, Routes } from "react-router-dom";
import { AppShell } from "../features/app-shell/AppShell";
import { DashboardPage } from "../pages/dashboard/DashboardPage";
import { SettingsPage } from "../pages/settings/SettingsPage";
import { NotFoundPage } from "../pages/not-found/NotFoundPage";
import { ProfilesPage } from "../pages/profiles/ProfilesPage";
import { ProxiesPage } from "../pages/proxies/ProxiesPage";
import { ConnectionsPage } from "../pages/connections/ConnectionsPage";
import { LogsPage } from "../pages/logs/LogsPage";
import { RoutingPage } from "../pages/routing/RoutingPage";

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
