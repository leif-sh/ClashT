import { describe, expect, it, vi } from "vitest";
import type { Update } from "@tauri-apps/plugin-updater";
import {
  createUpdateService,
  mapUpdateError,
  toUpdateMetadata,
} from "./updateService";

function fakeUpdate(overrides: Partial<Update> = {}): Update {
  return {
    version: "0.1.0-2",
    currentVersion: "0.1.0-1",
    body: "notes",
    close: vi.fn(),
    download: vi.fn(),
    install: vi.fn(),
    ...overrides,
  } as unknown as Update;
}

describe("update service", () => {
  it("closes a stale update before checking again", async () => {
    const first = fakeUpdate();
    const second = fakeUpdate({ version: "0.1.0-3" });
    const check = vi
      .fn()
      .mockResolvedValueOnce(first)
      .mockResolvedValueOnce(second);
    const service = createUpdateService({
      check,
      relaunch: vi.fn(),
      prepare: vi.fn(),
      abort: vi.fn(),
    });

    await service.check();
    await service.check();

    expect(first.close).toHaveBeenCalledOnce();
    expect(check).toHaveBeenCalledWith({ timeout: 15_000 });
  });

  it("aborts preparation when install fails", async () => {
    const update = fakeUpdate({
      install: vi.fn().mockRejectedValue(new Error("failed")),
    });
    const abort = vi.fn();
    const service = createUpdateService({
      check: vi.fn().mockResolvedValue(update),
      relaunch: vi.fn(),
      prepare: vi.fn(),
      abort,
    });

    await service.check();
    await expect(service.install()).rejects.toThrow("failed");
    expect(abort).toHaveBeenCalledOnce();
  });

  it("truncates release notes on a UTF-8 boundary", () => {
    const update = fakeUpdate({ body: "界".repeat(6_000) });
    const metadata = toUpdateMetadata(update);
    expect(
      new TextEncoder().encode(metadata.body).byteLength,
    ).toBeLessThanOrEqual(16 * 1024);
    expect(metadata.body).not.toContain("�");
    expect(metadata.bodyTruncated).toBe(true);
  });

  it("maps raw errors to stable public codes", () => {
    expect(mapUpdateError(new Error("request timed out"))).toBe(
      "update_timeout",
    );
    expect(mapUpdateError(new Error("invalid signature"))).toBe(
      "update_security_error",
    );
    expect(mapUpdateError("private detail")).toBe("update_unknown");
  });
});
