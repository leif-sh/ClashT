import assert from "node:assert/strict";
import test from "node:test";
import {
  extractCargoPackageVersion,
  parseBetaTag,
  resolveGitHubTag,
  validateVersionContract,
} from "./version-contract.mjs";

const sources = {
  declared: {
    "package.json": "0.1.0-1",
    "Cargo.toml": "0.1.0-1",
    "tauri.conf.json": "0.1.0-1",
  },
  locked: {
    "package-lock.json": "0.1.0-1",
    "Cargo.lock": "0.1.0-1",
  },
};

test("accepts a matching strict beta version contract", () => {
  assert.deepEqual(validateVersionContract({ ...sources, tag: "v0.1.0-1" }), {
    version: "0.1.0-1",
    tag: "v0.1.0-1",
  });
  assert.equal(parseBetaTag("v0.1.0-65535"), "0.1.0-65535");
});

test("uses the GitHub ref name only for tag workflows", () => {
  assert.equal(
    resolveGitHubTag({ GITHUB_REF_TYPE: "branch", GITHUB_REF_NAME: "master" }),
    undefined,
  );
  assert.equal(
    resolveGitHubTag({
      GITHUB_REF_TYPE: "tag",
      GITHUB_REF_NAME: "v0.1.0-1",
    }),
    "v0.1.0-1",
  );
});

test("rejects non-beta and malformed tags", () => {
  for (const tag of [
    "0.1.0-1",
    "v0.1.0",
    "v0.1.0-0",
    "v0.1.0-01",
    "v0.1.0-65536",
    "v0.1.0-beta.1",
    "v0.1.0-rc.1",
  ]) {
    assert.throws(() => parseBetaTag(tag), /tag must match/);
  }
});

test("rejects a mismatched declaration or lockfile", () => {
  assert.throws(
    () =>
      validateVersionContract({
        declared: { ...sources.declared, "Cargo.toml": "0.1.0-2" },
        locked: sources.locked,
        tag: "v0.1.0-1",
      }),
    /Cargo\.toml version 0\.1\.0-2 does not match/,
  );
});

test("extracts only the requested Cargo.lock package", () => {
  const lock = `version = 4

[[package]]
name = "dependency"
version = "9.9.9"

[[package]]
name = "clasht"
version = "0.1.0-1"
`;
  assert.equal(
    extractCargoPackageVersion(lock, "Cargo.lock", "clasht"),
    "0.1.0-1",
  );
});

test("extracts the version only from the Cargo.toml package section", () => {
  const manifest = `[package]
name = "clasht"
version = "0.1.0-1"

[dependencies]
version = "9.9.9"
`;
  assert.equal(extractCargoPackageVersion(manifest, "Cargo.toml"), "0.1.0-1");
});

test("rejects loose semantic versions", () => {
  assert.throws(
    () =>
      validateVersionContract({
        declared: { ...sources.declared, "package.json": "v0.1.0-1" },
        locked: sources.locked,
      }),
    /strict semantic version/,
  );
});

test("rejects non-numeric or out-of-range application versions without a tag", () => {
  for (const version of ["0.1.0", "0.1.0-beta.1", "0.1.0-65536"]) {
    assert.throws(
      () =>
        validateVersionContract({
          declared: Object.fromEntries(
            Object.keys(sources.declared).map((source) => [source, version]),
          ),
          locked: Object.fromEntries(
            Object.keys(sources.locked).map((source) => [source, version]),
          ),
        }),
      /tag must match/,
    );
  }
});
