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
}));
vi.mock("../../shared/api/network", () => ({
  getNetworkStatus: vi.fn().mockResolvedValue({ routing_policy: "smart" }),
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
  vi.stubGlobal("crypto", {
    randomUUID: () => "72fb830b-2dff-4ec6-a30d-602df93dd6d7",
  });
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
  it("shows real empty states and saves a structured rule with its revision", async () => {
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
  });
});
