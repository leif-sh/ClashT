import { mkdir, readFile, writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const ALLOWED_LICENSES = new Set([
  "0BSD",
  "Apache-2.0",
  "Apache-2.0 OR MIT",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BlueOak-1.0.0",
  "CC-BY-4.0",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MIT OR Apache-2.0",
  "MIT-0",
  "MPL-2.0",
]);

function packageName(path) {
  return path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
}

export function collectNpmNotices(lockfile) {
  const packages = Object.entries(lockfile.packages ?? {})
    .filter(([path]) => path.includes("node_modules/"))
    .map(([path, value]) => {
      const name = packageName(path);
      if (
        !value.version ||
        !value.license ||
        !ALLOWED_LICENSES.has(value.license)
      ) {
        throw new Error(
          `dependency ${name} has a missing or unapproved license`,
        );
      }
      const source = value.resolved;
      if (
        typeof source !== "string" ||
        ![
          "https://registry.npmjs.org/",
          "https://registry.npmmirror.com/",
        ].some((prefix) => source.startsWith(prefix))
      ) {
        throw new Error(`dependency ${name} has an unapproved source`);
      }
      return { name, version: value.version, license: value.license, source };
    })
    .sort(
      (a, b) =>
        a.name.localeCompare(b.name) || a.version.localeCompare(b.version),
    );
  if (!packages.length)
    throw new Error("package-lock.json contains no npm dependencies");
  return { schemaVersion: 1, packages };
}

export function renderNpmNotices(notices) {
  return [
    "clashT npm third-party dependency summary",
    "",
    ...notices.packages.map(
      (entry) =>
        `${entry.name}@${entry.version} | ${entry.license} | ${entry.source}`,
    ),
    "",
  ].join("\n");
}

async function main() {
  const outputDirectory = process.argv[2] ?? ".";
  const lockfile = JSON.parse(await readFile("package-lock.json", "utf8"));
  const notices = collectNpmNotices(lockfile);
  await mkdir(outputDirectory, { recursive: true });
  await Promise.all([
    writeFile(
      `${outputDirectory}/THIRD-PARTY-NPM.json`,
      `${JSON.stringify(notices, null, 2)}\n`,
      "utf8",
    ),
    writeFile(
      `${outputDirectory}/THIRD-PARTY-NPM.txt`,
      renderNpmNotices(notices),
      "utf8",
    ),
  ]);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "npm notice generation failed"}\n`,
    );
    process.exitCode = 1;
  });
}
