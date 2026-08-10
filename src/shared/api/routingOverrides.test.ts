import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

import {
  applyRoutingOverrides,
  previewRoutingRule,
  validateRoutingOverrides,
  type RoutingOverrideSet,
} from "./routingOverrides";

const set: RoutingOverrideSet = {
  schema_version: 1,
  revision: 7,
  groups: [],
  rules: [
    {
      id: "72fb830b-2dff-4ec6-a30d-602df93dd6d7",
      name: "Example",
      enabled: true,
      matcher: { kind: "domain_suffix", value: "example.com" },
      outbound: "builtin:direct",
    },
  ],
};

beforeEach(() => invoke.mockReset());

describe("routing override command contracts", () => {
  it("keeps revision checks and snake_case DTOs explicit", async () => {
    invoke.mockResolvedValue({});

    await validateRoutingOverrides(set);
    await applyRoutingOverrides(set);
    await previewRoutingRule(set.rules[0], "www.example.com", set);

    expect(invoke).toHaveBeenNthCalledWith(1, "validate_routing_overrides", {
      set,
    });
    expect(invoke).toHaveBeenNthCalledWith(2, "apply_routing_overrides", {
      input: { expected_revision: 7, set },
    });
    expect(invoke).toHaveBeenNthCalledWith(3, "preview_routing_rule", {
      input: { rule: set.rules[0], target: "www.example.com", set },
    });
  });
});
