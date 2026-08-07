import { createHash, createPublicKey, verify } from "node:crypto";
import { readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repositoryRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);
const ROUTING_PUBLIC_KEY = "FSqKAsc7phOhWe7BfG0SiXWV4DQreVMm/Tx3+8Jqw3s=";
const ED25519_SPKI_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

export async function validateRoutingAssets(directory) {
  const manifestPath = path.join(directory, "manifest.json");
  const manifestBytes = await readFile(manifestPath);
  const manifest = JSON.parse(manifestBytes.toString("utf8"));
  const signature = Buffer.from(
    (await readFile(path.join(directory, "manifest.sig"), "utf8")).trim(),
    "base64",
  );
  const publicKey = createPublicKey({
    key: Buffer.concat([
      ED25519_SPKI_PREFIX,
      Buffer.from(ROUTING_PUBLIC_KEY, "base64"),
    ]),
    format: "der",
    type: "spki",
  });
  if (
    signature.length !== 64 ||
    !verify(null, manifestBytes, publicKey, signature)
  ) {
    throw new Error("routing manifest signature is invalid");
  }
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
  for (const license of ["geosite.txt", "country-mmdb.txt"]) {
    const source = await readFile(
      path.join(directory, "LICENSES", license),
      "utf8",
    );
    if (!source.trim()) throw new Error(`routing license is empty: ${license}`);
  }
  return manifest;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const directory = path.join(repositoryRoot, "src-tauri/resources/routing");
  const manifest = await validateRoutingAssets(directory);
  process.stdout.write(`routing assets ${manifest.version} verified\n`);
}
