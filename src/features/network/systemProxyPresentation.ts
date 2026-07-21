import type { SystemProxyStatus } from "../../shared/api/network";

export function systemProxyStateKey(status: SystemProxyStatus): string {
  if (status.state !== "ownership_lost") return status.state;
  return status.enabled ? "ownership_lost_enabled" : "ownership_lost_disabled";
}

export function systemProxyDescriptionKey(status: SystemProxyStatus): string {
  if (status.state === "managed") return "systemProxyManaged";
  if (status.state === "ownership_lost") {
    return status.enabled
      ? "systemProxyChangedEnabled"
      : "systemProxyChangedDisabled";
  }
  return "systemProxyIdle";
}
