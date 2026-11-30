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
import { DnsSettingsPanel } from "./DnsSettingsPanel";

const api = vi.hoisted(() => ({
  getDnsSettings: vi.fn(),
  validateDnsSettings: vi.fn(),
  applyDnsSettings: vi.fn(),
  testDnsServer: vi.fn(),
  flushDnsCache: vi.fn(),
  prepareDnsLeakTest: vi.fn(),
}));

vi.mock("../../shared/api/network", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../shared/api/network")>()),
  getDnsSettings: api.getDnsSettings,
  validateDnsSettings: api.validateDnsSettings,
  applyDnsSettings: api.applyDnsSettings,
  testDnsServer: api.testDnsServer,
  flushDnsCache: api.flushDnsCache,
  prepareDnsLeakTest: api.prepareDnsLeakTest,
}));

const initialDns = {
  schema_version: 1,
  source: "follow_profile" as const,
  ipv6: false,
  enhanced_mode: "fake_ip" as const,
  ecs: null,
  cache_ttl: null,
  bootstrap: [{ id: "bootstrap-1", endpoint: "223.5.5.5" }],
  direct: [{ id: "direct-1", endpoint: "https://dns.alidns.com/dns-query" }],
  proxy: [{ id: "proxy-1", endpoint: "https://1.1.1.1/dns-query" }],
  final_servers: [{ id: "final-1", endpoint: "https://8.8.8.8/dns-query" }],
  hosts: [],
  fake_ip_filters: [],
};

afterEach(cleanup);
beforeAll(() => i18n.changeLanguage("en"));
beforeEach(() => {
  vi.clearAllMocks();
  api.getDnsSettings.mockResolvedValue(initialDns);
  api.validateDnsSettings.mockResolvedValue({ valid: true, issues: [] });
  api.applyDnsSettings.mockImplementation(async (settings) => settings);
});

describe("DnsSettingsPanel", () => {
  it("preserves multiline raw text while typing hosts, servers, and filters before saving", async () => {
    render(<DnsSettingsPanel />);

    expect(await screen.findByText("DNS control")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText(/Bootstrap servers/), {
      target: { value: "223.5.5.5\n119.29.29.29\n" },
    });
    fireEvent.change(screen.getByLabelText("Static hosts (domain=IP)"), {
      target: { value: "corp.internal=10.0.0.10" },
    });
    fireEvent.change(screen.getByLabelText("Additional Fake-IP filters"), {
      target: { value: "*.internal.test\n" },
    });

    expect(screen.getByLabelText(/Bootstrap servers/)).toHaveValue(
      "223.5.5.5\n119.29.29.29\n",
    );
    expect(screen.getByLabelText("Static hosts (domain=IP)")).toHaveValue(
      "corp.internal=10.0.0.10",
    );

    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.applyDnsSettings).toHaveBeenCalledOnce());
    expect(api.applyDnsSettings.mock.calls[0][0]).toMatchObject({
      bootstrap: [
        { id: "bootstrap-1", endpoint: "223.5.5.5" },
        { id: "bootstrap-2", endpoint: "119.29.29.29" },
      ],
      hosts: [{ domain: "corp.internal", address: "10.0.0.10" }],
      fake_ip_filters: ["*.internal.test"],
    });
    expect(
      await screen.findByText("DNS settings were validated and applied."),
    ).toBeInTheDocument();
  });

  it("shows a validation error instead of silently dropping malformed static host lines", async () => {
    render(<DnsSettingsPanel />);

    expect(await screen.findByText("DNS control")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Static hosts (domain=IP)"), {
      target: { value: "malformed-host-line" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(api.applyDnsSettings).not.toHaveBeenCalled();
  });

  it("renders an error and refresh control when initial DNS load fails", async () => {
    api.getDnsSettings.mockRejectedValueOnce({
      code: "state_unavailable",
      message: "unavailable",
    });

    render(<DnsSettingsPanel />);

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Refresh status" }));
    expect(
      await screen.findByLabelText(/Bootstrap servers/),
    ).toBeInTheDocument();
  });
});
