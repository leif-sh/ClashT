# Numeric Beta Version Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace `beta.N` versions with MSI-compatible numeric prerelease versions while preserving GitHub Beta Prerelease and the fixed updater channel.

**Architecture:** Keep one application version across npm, Cargo, Tauri, both lockfiles, installers, updater manifests, and Git tags. A strict release script validates `vMAJOR.MINOR.PATCH-N` before expensive Windows builds; GitHub Actions uses a broad tag glob only to enter this validator.

**Tech Stack:** Node.js 24, SemVer, Tauri 2, Rust 1.96, GitHub Actions, WiX 3.14, NSIS 3.11.

## Global Constraints

- The first Beta version is exactly `0.1.0-1`; its Git tag is `v0.1.0-1`.
- `N` is a decimal integer from `1` through `65535` with no leading zero.
- GitHub Releases remain Prereleases named Beta; the rolling endpoint remains `beta-channel/latest.json`.
- Tauri v2 reuses the MSI and NSIS installers as updater payloads; each installer has a same-name `.sig` and `latest.json` prefers NSIS.
- The private key and password never enter the repository, command arguments, or logs.

---

### Task 1: Enforce the numeric version contract

**Files:**

- Modify: `package.json`
- Modify: `package-lock.json`
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/Cargo.lock`
- Modify: `src-tauri/tauri.conf.json`
- Modify: `scripts/release/version-contract.mjs`
- Test: `scripts/release/version-contract.test.mjs`

**Interfaces:**

- Consumes: the five project version sources and optional `GITHUB_REF_NAME`.
- Produces: `parseBetaTag(tag): string` and `validateVersionContract(input): { version: string, tag: string | null }`.

- [x] **Step 1: Add failing numeric boundary tests**

```js
for (const tag of ["v0.1.0-0", "v0.1.0-01", "v0.1.0-65536", "v0.1.0-beta.1"]) {
  assert.throws(() => parseBetaTag(tag), /tag must match/);
}
assert.equal(parseBetaTag("v0.1.0-65535"), "0.1.0-65535");
```

- [x] **Step 2: Implement strict numeric parsing**

```js
const BETA_TAG = /^v(?<version>\d+\.\d+\.\d+-(?<sequence>[1-9]\d*))$/;
const MSI_MAX_PRERELEASE = 65_535;
```

Validate both tagged releases and untagged branch builds so an invalid application version fails before WiX starts.

- [x] **Step 3: Synchronize all version sources**

Set each root application version to `0.1.0-1` without changing dependency versions.

- [x] **Step 4: Run the contract tests**

```powershell
node --test scripts/release/*.test.mjs
node scripts/release/version-contract.mjs
```

Expected: 16 release tests pass and the contract prints `{"version":"0.1.0-1","tag":null}`.

### Task 2: Synchronize release automation and evidence

**Files:**

- Modify: `.github/workflows/release-beta.yml`
- Modify: `scripts/release/validate-latest-json.test.mjs`
- Modify: `scripts/release/validate-release-assets.test.mjs`
- Modify: `scripts/release/generate-release-metadata.test.mjs`
- Modify: `scripts/release/generate-npm-notices.test.mjs`
- Modify: `src-tauri/src/app_update/guard.rs`
- Modify: `src/features/updates/*.test.ts*`
- Modify: `docs/stage-6-release-update-plan.md`
- Modify: `docs/validation/stage-6/*.md`
- Modify: `docs/superpowers/specs/2026-07-17-stage-6-windows-beta-release-design.md`

**Interfaces:**

- Consumes: the numeric contract from Task 1.
- Produces: tag-triggered Beta automation and fixtures whose asset names match Tauri output.

- [x] **Step 1: Change the workflow candidate glob**

```yaml
on:
  push:
    tags: ["v*-*"]
```

The Node validator remains authoritative and rejects every non-numeric candidate.

- [x] **Step 2: Update updater and asset fixtures**

Use `0.1.0-1` for the installed version and `0.1.0-2` for the newer version. Expected asset names include `clashT_0.1.0-1_x64_en-US.msi` and `clashT_0.1.0-1_x64-setup.exe`.

- [x] **Step 3: Update release documentation**

Document five synchronized version sources, the `1..65535` range, strict rejection examples, and continued `beta-channel` behavior.

- [x] **Step 4: Run frontend and Rust quality gates**

```powershell
node node_modules/prettier/bin/prettier.cjs --check "src/**/*.{ts,tsx,css,json}" "scripts/release/*.mjs" ".github/workflows/*.yml"
node node_modules/eslint/bin/eslint.js .
node node_modules/vitest/vitest.mjs run src
node node_modules/typescript/bin/tsc
node node_modules/vite/bin/vite.js build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
```

Expected: formatting and lint pass, 21 frontend tests pass, 138 Rust tests pass, and clippy reports no warnings.

### Task 3: Enforce the Tauri v2 Windows asset contract

**Files:**

- Modify: `scripts/release/validate-release-assets.mjs`
- Test: `scripts/release/validate-release-assets.test.mjs`
- Modify: `docs/stage-6-release-update-plan.md`
- Modify: `docs/validation/stage-6/implementation.md`
- Modify: `docs/validation/stage-6/release-runbook.md`
- Modify: `docs/superpowers/plans/2026-07-18-numeric-beta-version.md`

**Interfaces:**

- Consumes: local Draft asset names, remote Draft asset names, and installer names referenced by `latest.json`.
- Produces: `validateReleaseAssets(input): { assetCount: number, msiInstaller: string, nsisInstaller: string }`.

- [x] **Step 1: Replace ZIP fixtures with direct installer signatures**

```js
const msiInstaller = "clashT_0.1.0-1_x64_en-US.msi";
const nsisInstaller = "clashT_0.1.0-1_x64-setup.exe";
const requiredComplianceAssets = [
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
const complete = [
  msiInstaller,
  `${msiInstaller}.sig`,
  nsisInstaller,
  `${nsisInstaller}.sig`,
  ...requiredComplianceAssets,
];
```

Add a rejection case containing `.msi.zip` and `.nsis.zip` so v1-compatible assets cannot silently re-enter the contract.

- [x] **Step 2: Run the focused test and confirm the old validator fails**

```powershell
node --test scripts/release/validate-release-assets.test.mjs
```

Expected before implementation: FAIL because the validator still requires `.msi.zip` and `.nsis.zip`.

- [x] **Step 3: Validate direct Tauri v2 installers and signatures**

```js
for (const installer of [msiInstaller, nsisInstaller]) {
  if (!localSet.has(`${installer}.sig`)) {
    throw new Error(`updater signature is missing: ${installer}.sig`);
  }
}
if (latestReferenced.length !== 1 || latestReferenced[0] !== nsisInstaller) {
  throw new Error("latest.json must reference exactly the NSIS installer");
}
```

Build the exact expected asset set from compliance assets, both installers, and both signatures. Reject every unexpected file, including v1 ZIP artifacts.

- [x] **Step 4: Run release tests**

```powershell
node --test scripts/release/*.test.mjs
```

Expected: all release contract tests pass, including direct installer selection, missing signatures, Draft drift, incomplete latest references, and ZIP rejection.

- [x] **Step 5: Synchronize asset documentation**

Replace `.msi.zip/.nsis.zip` requirements with `.msi/.exe + .sig`, retain `updaterJsonPreferNsis: true`, and state that `"v1Compatible"` is intentionally disabled because no Tauri v1 clients exist.

### Task 4: Verify real updater signing and close the release gate

**Files:**

- Modify: `docs/validation/stage-6/verification.md`
- Modify: `docs/validation/stage-6/summary.md`
- Read only: `%USERPROFILE%\.tauri\clasht-updater.key`
- Delete after use: `%TEMP%\clasht-updater-password.dpapi`

**Interfaces:**

- Consumes: the Tauri private key, DPAPI-encrypted password, and `0.1.0-1` build configuration.
- Produces: signed MSI/NSIS updater payloads and release-readiness evidence.

- [x] **Step 1: Decrypt the password only in memory**

Use `ConvertTo-SecureString`, convert it to a BSTR only long enough to populate `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and zero the BSTR in `finally`.

- [x] **Step 2: Build both signed Windows bundles**

```powershell
node node_modules/@tauri-apps/cli/tauri.js build --target x86_64-pc-windows-msvc --ci
```

Expected: MSI, NSIS, `.msi.sig`, and `.exe.sig` are generated under `src-tauri/target/x86_64-pc-windows-msvc/release/bundle`.

- [x] **Step 3: Verify artifacts without printing signatures**

Check exact names, nonzero sizes, SHA-256 values, and the existence of nonempty signature files. Do not print signature contents.

- [x] **Step 4: Delete the temporary DPAPI credential**

Resolve the exact file under `%TEMP%`, delete only that file, and clear both signing environment variables.

- [x] **Step 5: Update evidence and commit**

Record the successful real-key build, GitHub Environment Secret names, artifact set, and remaining requirement to push the implementation before creating `v0.1.0-1`.
