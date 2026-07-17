import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const REQUIRED_EXACT = [
  "latest.json",
  "SHA256SUMS.txt",
  "release-metadata.json",
  "sbom-npm.cdx.json",
  "sbom-rust.cdx.json",
  "THIRD-PARTY-NPM.json",
  "THIRD-PARTY-NPM.txt",
  "THIRD-PARTY-RUST.html",
  "LICENSE",
  "SOURCE.md",
];

function unique(values, label) {
  const set = new Set(values);
  if (set.size !== values.length)
    throw new Error(`${label} contains duplicate assets`);
  return set;
}

function requireMatch(names, pattern, label) {
  const matches = [...names].filter((name) => pattern.test(name));
  if (matches.length !== 1)
    throw new Error(`expected exactly one ${label} asset`);
  return matches[0];
}

// Tauri v2 直接复用 Windows 安装器作为更新载荷；精确集合校验可阻止旧版 ZIP 与签名混入同一 Release。
export function validateReleaseAssets({ local, remote, latestReferenced }) {
  const localSet = unique(local, "local asset set");
  const remoteSet = unique(remote, "remote Draft asset set");
  if (
    localSet.size !== remoteSet.size ||
    [...localSet].some((name) => !remoteSet.has(name))
  ) {
    throw new Error("local and remote Draft asset sets differ");
  }
  for (const required of REQUIRED_EXACT) {
    if (!localSet.has(required))
      throw new Error(`required release asset is missing: ${required}`);
  }

  const msiInstaller = requireMatch(localSet, /\.msi$/i, "MSI installer");
  const nsisInstaller = requireMatch(
    localSet,
    /(?:setup|installer)\.exe$/i,
    "NSIS installer",
  );
  for (const installer of [msiInstaller, nsisInstaller]) {
    if (!localSet.has(`${installer}.sig`)) {
      throw new Error(`updater signature is missing: ${installer}.sig`);
    }
  }
  if (latestReferenced.length !== 1 || latestReferenced[0] !== nsisInstaller) {
    throw new Error("latest.json must reference exactly the NSIS installer");
  }

  const expected = new Set([
    ...REQUIRED_EXACT,
    msiInstaller,
    `${msiInstaller}.sig`,
    nsisInstaller,
    `${nsisInstaller}.sig`,
  ]);
  const unexpected = [...localSet].find((name) => !expected.has(name));
  if (unexpected || expected.size !== localSet.size) {
    throw new Error(`unexpected release asset: ${unexpected ?? "unknown"}`);
  }
  return { assetCount: localSet.size, msiInstaller, nsisInstaller };
}

async function main() {
  const [localPath, remotePath, latestPath] = process.argv.slice(2);
  if (!localPath || !remotePath || !latestPath) {
    throw new Error(
      "usage: validate-release-assets.mjs <local.json> <remote.json> <latest-refs.json>",
    );
  }
  const [local, remote, latestReferenced] = await Promise.all(
    [localPath, remotePath, latestPath].map((path) =>
      readFile(path, "utf8").then(JSON.parse),
    ),
  );
  process.stdout.write(
    `${JSON.stringify(validateReleaseAssets({ local, remote, latestReferenced }))}\n`,
  );
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "asset validation failed"}\n`,
    );
    process.exitCode = 1;
  });
}
