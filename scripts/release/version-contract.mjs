import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import semver from "semver";

const BETA_TAG = /^v(?<version>\d+\.\d+\.\d+-(?<sequence>[1-9]\d*))$/;
const MSI_MAX_PRERELEASE = 65_535;

export function resolveGitHubTag(env = process.env) {
  return env.GITHUB_REF_TYPE === "tag" ? env.GITHUB_REF_NAME : undefined;
}

async function readJson(path) {
  return JSON.parse(await readFile(path, "utf8"));
}

function requireVersion(source, value) {
  if (typeof value !== "string" || semver.valid(value) !== value) {
    throw new Error(`${source} does not contain a strict semantic version`);
  }
  return value;
}

export function parseBetaTag(tag) {
  const match = BETA_TAG.exec(tag);
  const sequence = Number(match?.groups?.sequence);
  // WiX 将数字预发布段写入 MSI ProductVersion；提前限制范围，避免在耗时构建末尾才失败。
  if (
    !match?.groups?.version ||
    semver.valid(match.groups.version) !== match.groups.version ||
    !Number.isSafeInteger(sequence) ||
    sequence > MSI_MAX_PRERELEASE
  ) {
    throw new Error(`tag must match vMAJOR.MINOR.PATCH-N (1-65535): ${tag}`);
  }
  return match.groups.version;
}

export function validateVersionContract({ declared, locked, tag }) {
  const entries = [...Object.entries(declared), ...Object.entries(locked)];
  const normalized = entries.map(([source, version]) => [
    source,
    requireVersion(source, version),
  ]);
  const expected = normalized[0]?.[1];
  if (!expected) {
    throw new Error("version contract has no sources");
  }

  const mismatch = normalized.find(([, version]) => version !== expected);
  if (mismatch) {
    throw new Error(
      `${mismatch[0]} version ${mismatch[1]} does not match ${expected}`,
    );
  }

  // 普通分支 CI 没有标签，也必须拒绝会在 MSI 打包阶段失败的应用版本。
  parseBetaTag(`v${expected}`);

  if (tag !== undefined) {
    const tagVersion = parseBetaTag(tag);
    if (tagVersion !== expected) {
      throw new Error(`tag version ${tagVersion} does not match ${expected}`);
    }
  }

  return { version: expected, tag: tag ?? null };
}

export async function loadVersionContract(
  root = process.cwd(),
  tag = resolveGitHubTag(),
) {
  const packageJson = await readJson(`${root}/package.json`);
  const packageLock = await readJson(`${root}/package-lock.json`);
  const tauriConfig = await readJson(`${root}/src-tauri/tauri.conf.json`);
  const cargoManifest = await readFile(`${root}/src-tauri/Cargo.toml`, "utf8");
  const cargoLock = await readFile(`${root}/src-tauri/Cargo.lock`, "utf8");

  const cargoVersion = extractCargoPackageVersion(cargoManifest, "Cargo.toml");
  const cargoLockVersion = extractCargoPackageVersion(
    cargoLock,
    "Cargo.lock",
    "clasht",
  );

  return validateVersionContract({
    declared: {
      "package.json": packageJson.version,
      "Cargo.toml": cargoVersion,
      "tauri.conf.json": tauriConfig.version,
    },
    locked: {
      "package-lock.json": packageLock.packages?.[""]?.version,
      "Cargo.lock": cargoLockVersion,
    },
    tag,
  });
}

// Cargo.lock 含有全部依赖包；只读取指定包块，避免误用第一个依赖版本作为应用版本。
export function extractCargoPackageVersion(content, source, packageName) {
  const packageBlocks = content.split(/\r?\n\[\[package\]\]\r?\n/);
  const block = packageName
    ? packageBlocks.find((candidate) =>
        new RegExp(`^name = "${packageName}"$`, "m").test(candidate),
      )
    : extractTomlSection(content, "package");
  const version = block?.match(/^version = "([^"]+)"$/m)?.[1];
  return requireVersion(source, version);
}

// TOML 允许后续出现任意命名的顶层节；逐行定位可避免跨节误读同名 version 字段。
function extractTomlSection(content, sectionName) {
  const lines = content.split(/\r?\n/);
  const section = [];
  let collecting = false;

  for (const line of lines) {
    const heading = /^\[([^\]]+)\]\s*$/.exec(line);
    if (heading) {
      if (collecting) break;
      collecting = heading[1] === sectionName;
    } else if (collecting) {
      section.push(line);
    }
  }

  return collecting ? section.join("\n") : undefined;
}

async function main() {
  const result = await loadVersionContract();
  process.stdout.write(`${JSON.stringify(result)}\n`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "version contract failed"}\n`,
    );
    process.exitCode = 1;
  });
}
