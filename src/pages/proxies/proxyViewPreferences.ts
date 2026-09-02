import type { ProxyAvailability } from "../../shared/api/proxy";

export type ProxySortMode = "name" | "delay";

export interface ProxyViewPreferences {
  availability: "all" | ProxyAvailability;
  groupByProfile: Record<string, string>;
  sort: ProxySortMode;
}

const STORAGE_KEY = "clasht.proxy-view-preferences.v1";
const DEFAULT_PREFERENCES: ProxyViewPreferences = {
  availability: "all",
  groupByProfile: {},
  sort: "name",
};
const AVAILABILITY_VALUES = new Set([
  "all",
  "available",
  "unknown",
  "timeout",
  "failed",
]);
const SORT_VALUES = new Set(["name", "delay"]);

export function loadProxyViewPreferences(): ProxyViewPreferences {
  try {
    const value = JSON.parse(
      window.localStorage.getItem(STORAGE_KEY) ?? "null",
    );
    if (
      value &&
      AVAILABILITY_VALUES.has(value.availability) &&
      SORT_VALUES.has(value.sort)
    ) {
      const groupByProfile =
        value.groupByProfile &&
        typeof value.groupByProfile === "object" &&
        Object.values(value.groupByProfile).every(
          (group) => typeof group === "string",
        )
          ? value.groupByProfile
          : {};
      return { ...value, groupByProfile } as ProxyViewPreferences;
    }
  } catch {
    // Invalid or unavailable local storage falls back to safe defaults.
  }
  return DEFAULT_PREFERENCES;
}

export function saveProxyViewPreferences(
  preferences: ProxyViewPreferences,
): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(preferences));
  } catch {
    // The view remains usable when local storage is unavailable.
  }
}
