// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import i18n from "../../shared/i18n";
import { RoutingPage } from "./RoutingPage";

const api = vi.hoisted(() => ({
  apply: vi.fn(),
  catalog: vi.fn(),
  get: vi.fn(),
  preview: vi.fn(),
  validate: vi.fn(),
  getNetworkStatus: vi.fn(),
}));

vi.mock("../../shared/api/routingOverrides", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../../shared/api/routingOverrides")
  >()),
  applyRoutingOverrides: api.apply,
  getOutboundCatalog: api.catalog,
  getRoutingOverrides: api.get,
  previewRoutingRule: api.preview,
  validateRoutingOverrides: api.validate,
  onRoutingOverridesChanged: vi.fn().mockResolvedValue(vi.fn()),
}));
vi.mock("../../shared/api/network", () => ({
  getNetworkStatus: api.getNetworkStatus,
  onRoutingPolicyChanged: vi.fn().mockResolvedValue(vi.fn()),
  onNetworkSettingsChanged: vi.fn().mockResolvedValue(vi.fn()),
  getDnsSettings: vi.fn().mockResolvedValue({
    schema_version: 1,
    source: "follow_profile",
    ipv6: false,
    enhanced_mode: "fake_ip",
    ecs: null,
    cache_ttl: null,
    bootstrap: [],
    direct: [],
    proxy: [],
    final_servers: [],
    hosts: [],
    fake_ip_filters: [],
  }),
  validateDnsSettings: vi.fn(),
  applyDnsSettings: vi.fn(),
  testDnsServer: vi.fn(),
  flushDnsCache: vi.fn(),
  prepareDnsLeakTest: vi.fn(),
}));
vi.mock("../../shared/api/tun", () => ({
  getTunExclusions: vi.fn().mockResolvedValue({
    revision: 1,
    active_in_tun: false,
    route_exclude_cidrs: [],
    process_direct_rules: [],
    warnings: [],
  }),
  previewTunExclusions: vi.fn(),
  applyTunExclusions: vi.fn(),
  revealTunProcessRule: vi.fn(),
}));
vi.mock("../../shared/api/profiles", () => ({
  listProfiles: vi.fn().mockResolvedValue([{ name: "Work", is_active: true }]),
}));

const emptyResponse = {
  set: { schema_version: 1 as const, revision: 2, rules: [], groups: [] },
  validation: {
    valid: true,
    issues: [],
    enabled_rule_count: 0,
    enabled_group_count: 0,
  },
};

afterEach(cleanup);
beforeAll(() => i18n.changeLanguage("en"));
beforeEach(() => {
  vi.clearAllMocks();
  let uuidCounter = 0;
  vi.stubGlobal("crypto", {
    randomUUID: () =>
      `72fb830b-2dff-4ec6-a30d-602df93dd6d${(uuidCounter += 1)}`,
  });
  api.getNetworkStatus.mockResolvedValue({ routing_policy: "smart" });
  api.get.mockResolvedValue(emptyResponse);
  api.catalog.mockResolvedValue([
    {
      id: "builtin:direct",
      display_name: "DIRECT",
      kind: "builtin",
      available: true,
    },
  ]);
  api.validate.mockResolvedValue(emptyResponse.validation);
  api.apply.mockImplementation(async (set) => ({
    set: { ...set, revision: set.revision + 1 },
    validation: emptyResponse.validation,
  }));
});

describe("RoutingPage", () => {
  it("shows real empty states and saves a structured rule with success notice", async () => {
    render(<RoutingPage />);

    expect(await screen.findByText(/No custom rules/)).toBeInTheDocument();
    expect(screen.getByText("Work")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    fireEvent.change(screen.getByLabelText("Name"), {
      target: { value: "Company direct" },
    });
    fireEvent.change(screen.getByLabelText("Value"), {
      target: { value: "example.com" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Apply routing" }));

    await waitFor(() => expect(api.apply).toHaveBeenCalledOnce());
    expect(api.apply.mock.calls[0][0]).toMatchObject({
      revision: 2,
      rules: [
        {
          name: "Company direct",
          matcher: { kind: "domain", value: "example.com" },
          outbound: "builtin:direct",
        },
      ],
    });
    expect(
      await screen.findByText(
        "Routing configuration was validated and applied.",
      ),
    ).toBeInTheDocument();
  });

  it("populates validation issues on apply validation error and shows policy notice for global proxy", async () => {
    api.getNetworkStatus.mockResolvedValue({ routing_policy: "global_proxy" });
    api.apply.mockRejectedValueOnce({
      code: "routing_overrides_invalid",
      message: "invalid",
    });
    api.validate.mockResolvedValueOnce({
      valid: false,
      issues: [
        { code: "routing_overrides_invalid", path: "rules.0.matcher.value" },
      ],
      enabled_rule_count: 1,
      enabled_group_count: 0,
    });

    render(<RoutingPage />);

    expect(
      await screen.findByText(/ignores custom rules/i),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    fireEvent.click(screen.getByRole("button", { name: "Apply routing" }));

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(
      await screen.findByText("rules.0.matcher.value"),
    ).toBeInTheDocument();
  });

  it("assigns unique names to consecutive new custom groups and keeps controls usable after rollback failure", async () => {
    api.apply.mockRejectedValueOnce({
      code: "routing_apply_rollback_failed",
      message: "rollback failed",
    });

    render(<RoutingPage />);

    expect(await screen.findByText(/No custom groups/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add group" }));
    fireEvent.click(screen.getByRole("button", { name: "Add group" }));

    expect(screen.getByDisplayValue("New group")).toBeInTheDocument();
    expect(screen.getByDisplayValue("New group 2")).toBeInTheDocument();

    const applyButton = screen.getByRole("button", { name: "Apply routing" });
    fireEvent.click(applyButton);

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(applyButton).toBeEnabled();
  });
});
