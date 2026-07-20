import { readFile } from "node:fs/promises";
import { basename } from "node:path";
import { pathToFileURL } from "node:url";
import semver from "semver";
import { parseBetaTag } from "./version-contract.mjs";

const TOP_LEVEL_FIELDS = new Set(["version", "notes", "pub_date", "platforms"]);
const PLATFORM_FIELDS = new Set(["url", "signature"]);
const REPOSITORY_PATH = "/leif-sh/clashT/releases/download/";

function exactFields(value, allowed, label) {
  const unexpected = Object.keys(value).find((key) => !allowed.has(key));
  if (unexpected)
    throw new Error(`${label} contains unsupported field ${unexpected}`);
}

export function validateLatestJson({
  latest,
  tag,
  baseline,
  assets,
  signatures,
}) {
  exactFields(latest, TOP_LEVEL_FIELDS, "latest.json");
  const version = parseBetaTag(tag);
  if (latest.version !== version || !semver.gt(version, baseline)) {
    throw new Error("latest.json version does not match a newer Beta tag");
  }
  if (
    typeof latest.notes !== "string" ||
    Buffer.byteLength(latest.notes) > 64 * 1024
  ) {
    throw new Error("latest.json notes must be a bounded string");
  }
  if (!latest.platforms || typeof latest.platforms !== "object") {
    throw new Error("latest.json platforms are missing");
  }

  const selected = ["windows-x86_64"];
  const keys = Object.keys(latest.platforms);
  if (keys.length !== 1 || keys[0] !== selected[0]) {
    throw new Error("latest.json must contain only the Windows x64 updater");
  }

  const referenced = [];
  for (const key of selected) {
    const platform = latest.platforms[key];
    exactFields(platform, PLATFORM_FIELDS, key);
    if (typeof platform.signature !== "string" || !platform.signature.trim()) {
      throw new Error(`${key} signature is empty`);
    }
    const url = new URL(platform.url);
    const prefix = `${REPOSITORY_PATH}${tag}/`;
    if (
      url.protocol !== "https:" ||
      url.hostname !== "github.com" ||
      !url.pathname.startsWith(prefix)
    ) {
      throw new Error(`${key} URL is outside the immutable clashT release`);
    }
    if (url.search || url.hash)
      throw new Error(`${key} URL must not contain query or fragment data`);
    const name = decodeURIComponent(basename(url.pathname));
    if (!assets.includes(name))
      throw new Error(`${key} references an unknown release asset`);
    if (signatures[name] !== platform.signature.trim()) {
      throw new Error(
        `${key} signature does not match the local signature artifact`,
      );
    }
    referenced.push(name);
  }
  return { version, referenced };
}

async function main() {
  const [latestPath, contractPath, tag, baseline = "0.0.0"] =
    process.argv.slice(2);
  if (!latestPath || !contractPath || !tag) {
    throw new Error(
      "usage: validate-latest-json.mjs <latest.json> <assets.json> <tag> [baseline]",
    );
  }
  const [latest, contract] = await Promise.all([
    readFile(latestPath, "utf8").then(JSON.parse),
    readFile(contractPath, "utf8").then(JSON.parse),
  ]);
  const result = validateLatestJson({ latest, tag, baseline, ...contract });
  process.stdout.write(`${JSON.stringify(result)}\n`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "latest.json validation failed"}\n`,
    );
    process.exitCode = 1;
  });
}
