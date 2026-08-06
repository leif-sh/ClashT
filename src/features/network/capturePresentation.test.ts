import { describe, expect, it } from "vitest";
import type { TunStatus } from "../../shared/api/tun";
import { capturePresentation } from "./capturePresentation";

const tunStatus: TunStatus = {
  component: "ready",
  phase: "disabled",
  service_version: null,
  protocol_version: null,
  strict_route: false,
  fallback_to_system_proxy: true,
  core_owner: "local",
  last_healthy_at: null,
  recovery_attempts: 0,
  routing_assets_version: "2026-08-06.0728",
};

describe("capturePresentation", () => {
  it("presents a running TUN as managed proxy traffic", () => {
    expect(
      capturePresentation(
        { state: "disabled", enabled: false },
        {
          ...tunStatus,
          component: "running",
          phase: "running",
          core_owner: "service",
        },
      ),
    ).toEqual({
      surfaceState: "managed",
      labelKey: "dashboard.proxyStatus",
      stateKey: "common.enabled",
      descriptionKey: "dashboard.tunManaged",
    });
  });

  it("falls back to the real system proxy presentation when TUN is disabled", () => {
    expect(
      capturePresentation({ state: "managed", enabled: true }, tunStatus),
    ).toMatchObject({
      surfaceState: "managed",
      labelKey: "dashboard.systemProxy",
      stateKey: "network.systemProxyState.managed",
    });
  });

  it("does not claim proxy success while TUN is recovering", () => {
    expect(
      capturePresentation(
        { state: "disabled", enabled: false },
        { ...tunStatus, component: "recovering", phase: "recovering" },
      ),
    ).toMatchObject({
      surfaceState: "recovery_required",
      stateKey: "network.captureState.transitioning",
    });
  });
});
