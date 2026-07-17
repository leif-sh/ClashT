import assert from "node:assert/strict";
import test from "node:test";
import { buildReleaseMetadata, sha256 } from "./generate-release-metadata.mjs";

const hash = "a".repeat(64);

test("builds deterministic metadata with sorted relative assets", () => {
  const value = buildReleaseMetadata({
    version: "0.1.0-1",
    tag: "v0.1.0-1",
    commit: "abc123",
    builtAt: "2026-07-17T00:00:00Z",
    runner: "Windows-2025",
    tools: { node: "24" },
    lockfiles: { npm: hash, cargo: hash },
    mihomo: { version: "v1.19.27", binarySha256: hash },
    assets: [
      { name: "z.msi", sha256: hash, size: 2 },
      { name: "a.exe", sha256: hash, size: 1 },
    ],
  });
  assert.deepEqual(
    value.assets.map((asset) => asset.name),
    ["a.exe", "z.msi"],
  );
  assert.equal(
    sha256("clashT"),
    "1ca328021602fedb819fd372f0c11160597095f579bcb70581963d9a8bf097ff",
  );
});

test("rejects absolute paths and malformed hashes", () => {
  const base = {
    version: "0.1.0-1",
    tag: "v0.1.0-1",
    commit: "abc",
    builtAt: "2026-07-17T00:00:00Z",
    runner: "Windows",
    tools: {},
    lockfiles: {},
    mihomo: {},
  };
  assert.throws(
    () =>
      buildReleaseMetadata({
        ...base,
        assets: [{ name: "C:\\secret.exe", sha256: hash }],
      }),
    /safe/,
  );
  assert.throws(
    () =>
      buildReleaseMetadata({
        ...base,
        assets: [{ name: "safe.exe", sha256: "bad" }],
      }),
    /safe/,
  );
});
