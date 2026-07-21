import { describe, expect, it } from "vitest";
import {
  systemProxyDescriptionKey,
  systemProxyStateKey,
} from "./systemProxyPresentation";

describe("system proxy presentation", () => {
  it("makes ownership loss explicit without implying an enabled proxy stopped", () => {
    const enabled = { state: "ownership_lost", enabled: true } as const;
    const disabled = { state: "ownership_lost", enabled: false } as const;

    expect(systemProxyStateKey(enabled)).toBe("ownership_lost_enabled");
    expect(systemProxyDescriptionKey(enabled)).toBe(
      "systemProxyChangedEnabled",
    );
    expect(systemProxyStateKey(disabled)).toBe("ownership_lost_disabled");
    expect(systemProxyDescriptionKey(disabled)).toBe(
      "systemProxyChangedDisabled",
    );
  });

  it("keeps ordinary proxy states and descriptions unchanged", () => {
    const managed = { state: "managed", enabled: true } as const;
    const disabled = { state: "disabled", enabled: false } as const;

    expect(systemProxyStateKey(managed)).toBe("managed");
    expect(systemProxyDescriptionKey(managed)).toBe("systemProxyManaged");
    expect(systemProxyStateKey(disabled)).toBe("disabled");
    expect(systemProxyDescriptionKey(disabled)).toBe("systemProxyIdle");
  });
});
