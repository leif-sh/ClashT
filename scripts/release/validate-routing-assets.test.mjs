import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { validateRoutingAssets } from "./validate-routing-assets.mjs";

async function fixture() {
  const directory = await mkdtemp(path.join(os.tmpdir(), "clasht-routing-"));
  const files = [
    ["GeoSite.dat", Buffer.from("site")],
    ["Country.mmdb", Buffer.from("country")],
  ];
  const assets = [];
  for (const [filename, bytes] of files) {
    await writeFile(path.join(directory, filename), bytes);
    assets.push({
      filename,
      size: bytes.length,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    });
  }
  await writeFile(
    path.join(directory, "manifest.json"),
    JSON.stringify({ schema_version: 1, version: "test", assets }),
  );
  return directory;
}

test("accepts exactly matching fixed routing assets", async () => {
  const directory = await fixture();
  const manifest = await validateRoutingAssets(directory);
  assert.equal(manifest.version, "test");
});

test("rejects a truncated routing asset", async () => {
  const directory = await fixture();
  await writeFile(path.join(directory, "GeoSite.dat"), "x");
  await assert.rejects(
    validateRoutingAssets(directory),
    /GeoSite\.dat size mismatch/,
  );
});
