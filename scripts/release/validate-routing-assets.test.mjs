import assert from "node:assert/strict";
import { cp, mkdtemp, readFile, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { validateRoutingAssets } from "./validate-routing-assets.mjs";

async function fixture() {
  const directory = await mkdtemp(path.join(os.tmpdir(), "clasht-routing-"));
  const repositoryRoot = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../..",
  );
  await cp(
    path.join(repositoryRoot, "src-tauri/resources/routing"),
    directory,
    {
      recursive: true,
    },
  );
  return directory;
}

test("accepts exactly matching fixed routing assets", async () => {
  const directory = await fixture();
  const manifest = await validateRoutingAssets(directory);
  assert.equal(manifest.version, "2026-08-06.0728");
});

test("rejects a modified signed manifest", async () => {
  const directory = await fixture();
  const manifestPath = path.join(directory, "manifest.json");
  const source = await readFile(manifestPath, "utf8");
  await writeFile(
    manifestPath,
    source.replace("2026-08-06.0728", "2026-08-06.0729"),
  );
  await assert.rejects(
    validateRoutingAssets(directory),
    /signature is invalid/,
  );
});

test("rejects a truncated routing asset", async () => {
  const directory = await fixture();
  await writeFile(path.join(directory, "GeoSite.dat"), "x");
  await assert.rejects(
    validateRoutingAssets(directory),
    /GeoSite\.dat size mismatch/,
  );
});
