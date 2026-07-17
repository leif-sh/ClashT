import assert from "node:assert/strict";
import test from "node:test";
import { validateReleaseAssets } from "./validate-release-assets.mjs";

const msiInstaller = "clashT_0.1.0-1_x64_en-US.msi";
const nsisInstaller = "clashT_0.1.0-1_x64-setup.exe";
const complete = [
  msiInstaller,
  `${msiInstaller}.sig`,
  nsisInstaller,
  `${nsisInstaller}.sig`,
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

test("requires a complete matching local and Draft asset set", () => {
  const result = validateReleaseAssets({
    local: complete,
    remote: [...complete].reverse(),
    latestReferenced: [nsisInstaller],
  });
  assert.equal(result.assetCount, complete.length);
  assert.equal(result.msiInstaller, msiInstaller);
  assert.equal(result.nsisInstaller, nsisInstaller);
});

test("rejects missing signatures, remote drift and incomplete latest references", () => {
  const withoutSignature = complete.filter(
    (name) => name !== `${msiInstaller}.sig`,
  );
  assert.throws(() =>
    validateReleaseAssets({
      local: withoutSignature,
      remote: withoutSignature,
      latestReferenced: [nsisInstaller],
    }),
  );
  assert.throws(() =>
    validateReleaseAssets({
      local: complete,
      remote: complete.slice(1),
      latestReferenced: [nsisInstaller],
    }),
  );
  assert.throws(() =>
    validateReleaseAssets({
      local: complete,
      remote: complete,
      latestReferenced: [msiInstaller],
    }),
  );
  assert.throws(() =>
    validateReleaseAssets({
      local: [...complete, "stale-asset.txt"],
      remote: [...complete, "stale-asset.txt"],
      latestReferenced: [nsisInstaller],
    }),
  );
});

test("rejects legacy v1-compatible updater archives", () => {
  const legacy = [
    ...complete,
    "clashT_0.1.0-1_x64_en-US.msi.zip",
    "clashT_0.1.0-1_x64_en-US.msi.zip.sig",
    "clashT_0.1.0-1_x64-setup.nsis.zip",
    "clashT_0.1.0-1_x64-setup.nsis.zip.sig",
  ];
  assert.throws(() =>
    validateReleaseAssets({
      local: legacy,
      remote: legacy,
      latestReferenced: [nsisInstaller],
    }),
  );
});
