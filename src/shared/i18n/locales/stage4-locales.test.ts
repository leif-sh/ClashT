import { describe, expect, it } from "vitest";
import en from "./en.json";
import zh from "./zh-CN.json";

function keys(value: unknown, prefix = ""): string[] {
  if (!value || typeof value !== "object") return [prefix];
  return Object.entries(value).flatMap(([key, child]) =>
    keys(child, prefix ? `${prefix}.${key}` : key),
  );
}

describe("stage 4 locales", () => {
  it("keeps English and Chinese translation shapes aligned", () => {
    expect(keys(en).sort()).toEqual(keys(zh).sort());
  });
});
