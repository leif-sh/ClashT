import assert from "node:assert/strict";
import test from "node:test";
import { validateLatestJson } from "./validate-latest-json.mjs";

const tag = "v0.1.0-2";
const nsis = "clashT_0.1.0-2_x64-setup.exe";
const msi = "clashT_0.1.0-2_x64_en-US.msi";
const signatures = { [nsis]: "nsis-signature", [msi]: "msi-signature" };
const latest = {
  version: "0.1.0-2",
  notes: "Beta update",
  pub_date: "2026-07-17T00:00:00Z",
  platforms: {
    "windows-x86_64": {
      url: `https://github.com/leif-sh/clashT/releases/download/${tag}/${nsis}`,
      signature: signatures[nsis],
    },
  },
};

test("accepts the immutable preferred NSIS updater entry", () => {
  assert.deepEqual(
    validateLatestJson({
      latest,
      tag,
      baseline: "0.1.0-1",
      assets: [nsis, msi],
      signatures,
    }).referenced,
    [nsis],
  );
});

test("rejects an external URL, empty signature, missing installer and extra field", () => {
  const input = {
    tag,
    baseline: "0.1.0-1",
    assets: [nsis, msi],
    signatures,
  };
  for (const invalid of [
    {
      ...latest,
      platforms: {},
    },
    {
      ...latest,
      platforms: {
        ...latest.platforms,
        "windows-x86_64": {
          ...latest.platforms["windows-x86_64"],
          url: "https://evil.example/update.zip",
        },
      },
    },
    {
      ...latest,
      platforms: {
        ...latest.platforms,
        "windows-x86_64": {
          ...latest.platforms["windows-x86_64"],
          signature: "",
        },
      },
    },
    {
      ...latest,
      platforms: {
        ...latest.platforms,
        "windows-x86_64-msi": {
          url: `https://github.com/leif-sh/clashT/releases/download/${tag}/${msi}`,
          signature: signatures[msi],
        },
      },
    },
    { ...latest, token: "secret" },
  ]) {
    assert.throws(() => validateLatestJson({ latest: invalid, ...input }));
  }
});

test("rejects a mismatched or non-newer version", () => {
  assert.throws(() =>
    validateLatestJson({
      latest: { ...latest, version: "0.1.0-1" },
      tag,
      baseline: "0.1.0-1",
      assets: [nsis, msi],
      signatures,
    }),
  );
});
