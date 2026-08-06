import { createHash } from "node:crypto";
import { readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repositoryRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);

export async function validateRoutingAssets(directory) {
  const manifestPath = path.join(directory, "manifest.json");
  const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
  if (
    manifest.schema_version !== 1 ||
    typeof manifest.version !== "string" ||
    !manifest.version ||
    !Array.isArray(manifest.assets) ||
    manifest.assets.length !== 2
  ) {
    throw new Error("routing manifest schema is invalid");
  }
  for (const asset of manifest.assets) {
    if (!["GeoSite.dat", "Country.mmdb"].includes(asset.filename)) {
      throw new Error(`unexpected routing asset: ${asset.filename}`);
    }
    const assetPath = path.join(directory, asset.filename);
    const metadata = await stat(assetPath);
    if (metadata.size !== asset.size) {
      throw new Error(`${asset.filename} size mismatch`);
    }
    const digest = createHash("sha256")
      .update(await readFile(assetPath))
      .digest("hex");
    if (digest !== asset.sha256) {
      throw new Error(`${asset.filename} SHA-256 mismatch`);
    }
  }
  return manifest;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const directory = path.join(repositoryRoot, "src-tauri/resources/routing");
  const manifest = await validateRoutingAssets(directory);
  process.stdout.write(`routing assets ${manifest.version} verified\n`);
}
