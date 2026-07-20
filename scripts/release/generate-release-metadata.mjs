import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { basename, isAbsolute } from "node:path";
import { pathToFileURL } from "node:url";
import { loadVersionContract } from "./version-contract.mjs";

const SHA256 = /^[a-f0-9]{64}$/;

export function sha256(content) {
  return createHash("sha256").update(content).digest("hex");
}

function safeAsset(asset) {
  if (
    typeof asset?.name !== "string" ||
    basename(asset.name) !== asset.name ||
    isAbsolute(asset.name) ||
    !SHA256.test(asset.sha256)
  ) {
    throw new Error("release asset names and SHA-256 values must be safe");
  }
  return { name: asset.name, sha256: asset.sha256, size: asset.size };
}

export function buildReleaseMetadata(input) {
  if (!input.tag || !input.commit || !input.builtAt || !input.runner) {
    throw new Error("release metadata is missing public build identity");
  }
  const assets = input.assets
    .map(safeAsset)
    .sort((a, b) => a.name.localeCompare(b.name));
  return {
    schemaVersion: 1,
    version: input.version,
    tag: input.tag,
    commit: input.commit,
    builtAt: input.builtAt,
    runner: input.runner,
    tools: input.tools,
    lockfiles: input.lockfiles,
    mihomo: input.mihomo,
    assets,
  };
}

async function main() {
  const assetsPath = process.argv[2];
  const outputPath = process.argv[3] ?? "release-metadata.json";
  if (!assetsPath)
    throw new Error(
      "usage: generate-release-metadata.mjs <assets.json> [output]",
    );
  const contract = await loadVersionContract(
    process.cwd(),
    process.env.GITHUB_REF_NAME,
  );
  const [cargoLock, packageLock, mihomo, assetList] = await Promise.all([
    readFile("src-tauri/Cargo.lock"),
    readFile("package-lock.json"),
    readFile("src-tauri/binaries/manifest.json", "utf8").then(JSON.parse),
    readFile(assetsPath, "utf8").then(JSON.parse),
  ]);
  const x64 = mihomo.assets["x86_64-pc-windows-msvc"];
  const metadata = buildReleaseMetadata({
    version: contract.version,
    tag: contract.tag,
    commit: process.env.GITHUB_SHA,
    builtAt: process.env.RELEASE_BUILT_AT,
    runner: process.env.ImageOS
      ? `${process.env.ImageOS}-${process.env.ImageVersion ?? "unknown"}`
      : process.env.RUNNER_IMAGE,
    tools: {
      node: process.env.RELEASE_NODE_VERSION,
      npm: process.env.RELEASE_NPM_VERSION,
      rust: process.env.RELEASE_RUST_VERSION,
      tauriCli: process.env.RELEASE_TAURI_CLI_VERSION,
    },
    lockfiles: {
      cargo: sha256(cargoLock),
      npm: sha256(packageLock),
    },
    mihomo: {
      version: mihomo.version,
      sourceUrl: x64.sourceUrl,
      binarySha256: x64.binarySha256.toLowerCase(),
    },
    assets: assetList,
  });
  await writeFile(outputPath, `${JSON.stringify(metadata, null, 2)}\n`, "utf8");
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "metadata generation failed"}\n`,
    );
    process.exitCode = 1;
  });
}
