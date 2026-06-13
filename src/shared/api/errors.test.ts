import { describe, expect, it } from "vitest";
import { normalizeCommandError } from "./errors";

describe("normalizeCommandError", () => {
  it("keeps structured command errors", () => {
    expect(
      normalizeCommandError({
        code: "core_already_running",
        message: "core is already running",
      }),
    ).toEqual({
      code: "core_already_running",
      message: "core is already running",
    });
  });

  it("wraps unknown values", () => {
    expect(normalizeCommandError("offline")).toEqual({
      code: "unknown",
      message: "offline",
    });
  });
});
