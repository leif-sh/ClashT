export const pageImports = {
  profiles: () => import("../pages/profiles/ProfilesPage"),
  proxies: () => import("../pages/proxies/ProxiesPage"),
  routing: () => import("../pages/routing/RoutingPage"),
  connections: () => import("../pages/connections/ConnectionsPage"),
  logs: () => import("../pages/logs/LogsPage"),
  settings: () => import("../pages/settings/SettingsPage"),
};

export function preloadNavigation(target: EventTarget) {
  if (!(target instanceof Element)) return;
  const page = target.closest("a")?.getAttribute("href")?.replace("#/", "");
  if (page && Object.hasOwn(pageImports, page)) {
    void pageImports[page as keyof typeof pageImports]().catch(() => undefined);
  }
}
