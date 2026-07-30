import type {
  SystemProxyState,
  SystemProxyStatus,
} from "../../shared/api/network";
import type { TunStatus } from "../../shared/api/tun";
import {
  systemProxyDescriptionKey,
  systemProxyStateKey,
} from "./systemProxyPresentation";

export interface CapturePresentation {
  surfaceState: SystemProxyState;
  labelKey: string;
  stateKey: string;
  descriptionKey: string;
}

export function capturePresentation(
  systemProxy: SystemProxyStatus,
  tun: TunStatus,
): CapturePresentation {
  if (tun.phase === "running") {
    return {
      surfaceState: "managed",
      labelKey: "dashboard.proxyStatus",
      stateKey: "network.captureState.tun",
      descriptionKey: "dashboard.tunManaged",
    };
  }
  if (tun.phase === "preparing" || tun.phase === "recovering") {
    return {
      surfaceState: "recovery_required",
      labelKey: "dashboard.proxyStatus",
      stateKey: "network.captureState.transitioning",
      descriptionKey: "dashboard.tunTransitioning",
    };
  }
  if (tun.phase === "recovery_required") {
    return {
      surfaceState: "recovery_required",
      labelKey: "dashboard.proxyStatus",
      stateKey: "network.captureState.recoveryRequired",
      descriptionKey: "dashboard.tunRecoveryRequired",
    };
  }
  return {
    surfaceState: systemProxy.state,
    labelKey: "dashboard.systemProxy",
    stateKey: `network.systemProxyState.${systemProxyStateKey(systemProxy)}`,
    descriptionKey: `dashboard.${systemProxyDescriptionKey(systemProxy)}`,
  };
}
