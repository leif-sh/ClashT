import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration } from "./format";

describe("monitoring formatters", () => {
  it("uses IEC units consistently", () => {
    expect(formatBytes(1024)).toBe("1 KiB");
    expect(formatBytes(1024 * 1024, true)).toBe("1 MiB/s");
  });

  it("does not display negative durations", () => {
    expect(formatDuration(new Date(Date.now() + 60_000).toISOString())).toBe(
      "0s",
    );
    expect(formatDuration(null)).toBe("—");
  });
});
