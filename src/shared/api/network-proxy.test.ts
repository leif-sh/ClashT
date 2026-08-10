import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

import {
  applyDnsSettings,
  flushDnsCache,
  prepareDnsLeakTest,
  setAllowLan,
  setRoutingPolicy,
  testDnsServer,
  updateProxyBypass,
  validateDnsSettings,
  type DnsSettings,
} from "./network";
import { cancelDelayTest, selectProxy, startDelayTest } from "./proxy";

beforeEach(() => invoke.mockReset());

describe("network command contracts", () => {
  it("keeps persisted field names explicit", async () => {
    invoke.mockResolvedValue({});

    await setRoutingPolicy("global_proxy");
    await setAllowLan(true, true);
    await updateProxyBypass(["localhost", "10.0.0.0/8"]);

    expect(invoke).toHaveBeenNthCalledWith(1, "set_routing_policy", {
      input: { routing_policy: "global_proxy" },
    });
    expect(invoke).toHaveBeenNthCalledWith(2, "set_allow_lan", {
      input: { allow_lan: true, confirmed: true },
    });
    expect(invoke).toHaveBeenNthCalledWith(3, "update_proxy_bypass", {
      input: { bypass: ["localhost", "10.0.0.0/8"] },
    });
  });

  it("keeps DNS diagnostics constrained to saved server IDs", async () => {
    invoke.mockResolvedValue({});
    const settings: DnsSettings = {
      schema_version: 1,
      source: "managed",
      ipv6: false,
      enhanced_mode: "fake_ip",
      ecs: null,
      cache_ttl: null,
      bootstrap: [{ id: "bootstrap-1", endpoint: "1.1.1.1" }],
      direct: [],
      proxy: [],
      final_servers: [],
      hosts: [],
      fake_ip_filters: [],
    };
    await validateDnsSettings(settings);
    await applyDnsSettings(settings);
    await testDnsServer("bootstrap-1");
    await flushDnsCache();
    await prepareDnsLeakTest();
    expect(invoke).toHaveBeenNthCalledWith(1, "validate_dns_settings", {
      input: { settings },
    });
    expect(invoke).toHaveBeenNthCalledWith(2, "apply_dns_settings", {
      input: { settings },
    });
    expect(invoke).toHaveBeenNthCalledWith(3, "test_dns_server", {
      input: { server_id: "bootstrap-1" },
    });
    expect(invoke).toHaveBeenNthCalledWith(4, "flush_dns_cache");
    expect(invoke).toHaveBeenNthCalledWith(5, "prepare_dns_leak_test");
  });
});

describe("proxy command contracts", () => {
  it("passes active profile context to selections and delay jobs", async () => {
    invoke.mockResolvedValue({});

    await selectProxy("profile-1", "Proxy", "Node A");
    await startDelayTest("profile-1", "Proxy");
    await cancelDelayTest("job-1");

    expect(invoke).toHaveBeenNthCalledWith(1, "select_proxy", {
      input: { profile_id: "profile-1", group: "Proxy", node: "Node A" },
    });
    expect(invoke).toHaveBeenNthCalledWith(2, "start_delay_test", {
      input: { profile_id: "profile-1", group: "Proxy" },
    });
    expect(invoke).toHaveBeenNthCalledWith(3, "cancel_delay_test", {
      jobId: "job-1",
    });
  });
});
