import { describe, expect, it } from "vitest";
import type { ProxyCatalog } from "../../shared/api/proxy";
import { currentProxyNode } from "./RuntimeSummary";

const catalog: ProxyCatalog = {
  profile_id: "profile-1",
  source: "controller",
  core_running: true,
  fetched_at: "2026-08-14T00:00:00Z",
  groups: [
    {
      name: "Auto",
      kind: "url_test",
      current: "Current Node",
      selectable: false,
      nodes: [
        {
          name: "Current Node",
          proxy_type: "WireGuard",
          delay_ms: 24,
          availability: "available",
        },
      ],
    },
    {
      name: "GLOBAL",
      kind: "global",
      current: "Auto",
      selectable: true,
      nodes: [],
    },
  ],
};

describe("currentProxyNode", () => {
  it("resolves the selected GLOBAL exit through nested groups", () => {
    expect(currentProxyNode(catalog)).toMatchObject({
      name: "Current Node",
      proxy_type: "WireGuard",
      delay_ms: 24,
    });
  });

  it("returns no node when the catalog has no current selection", () => {
    expect(currentProxyNode({ ...catalog, groups: [] })).toBeNull();
  });
});
