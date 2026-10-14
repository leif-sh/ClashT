import { createHash } from "node:crypto";
import { readFile, stat } from "node:fs/promises";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

const SHA256_PATTERN = /^[a-f\d]{64}$/i;

function requireText(value, label) {
  if (typeof value !== "string" || value.trim() === "") {
    throw new Error(`${label} is missing`);
  }
  return value;
}

function requireAsset(asset, label) {
  if (!asset || typeof asset !== "object") {
    throw new Error(`${label} metadata is missing`);
  }
  const binaryFile = requireText(asset.binaryFile, `${label} binaryFile`);
  if (basename(binaryFile) !== binaryFile) {
    throw new Error(`${label} binaryFile must be a file name`);
  }
  if (!Number.isSafeInteger(asset.binarySize) || asset.binarySize <= 0) {
    throw new Error(`${label} binarySize is missing`);
  }
  if (!SHA256_PATTERN.test(asset.binarySha256 ?? "")) {
    throw new Error(`${label} binarySha256 is missing`);
  }
  return asset;
}

function verifyFile(files, asset, label) {
  const actual = files.get(asset.binaryFile);
  if (!actual)
    throw new Error(`${label} binary is missing: ${asset.binaryFile}`);
  if (actual.size !== asset.binarySize) {
    throw new Error(`${label} binary size does not match the manifest`);
  }
  if (actual.sha256.toLowerCase() !== asset.binarySha256.toLowerCase()) {
    throw new Error(`${label} binary SHA-256 does not match the manifest`);
  }
}

// 发布前把安装器真正打包的两个可执行文件与同一份固定清单对账，避免服务与核心来自不同构建。
export function validateTunAssets({ manifest, target, files }) {
  const tun = manifest?.tun;
  if (!tun || typeof tun !== "object")
    throw new Error("tun metadata is missing");
  if (tun.serviceName !== "clashTService") {
    throw new Error("tun serviceName must be clashTService");
  }
  requireText(tun.displayName, "tun displayName");
  requireText(tun.serviceVersion, "tun serviceVersion");
  if (tun.startType !== "demand" || tun.account !== "LocalSystem") {
    throw new Error("tun service must use LocalSystem demand start");
  }

  const wintun = tun.wintun;
  if (
    !wintun ||
    wintun.delivery !== "embedded-in-mihomo" ||
    wintun.separateDll !== false
  ) {
    throw new Error("Wintun must be supplied only by the fixed mihomo binary");
  }
  requireText(wintun.upstream, "Wintun upstream");
  requireText(wintun.license, "Wintun license");

  const service = requireAsset(tun.assets?.[target], "service");
  const mihomo = requireAsset(manifest?.assets?.[target], "mihomo");
  verifyFile(files, service, "service");
  verifyFile(files, mihomo, "mihomo");
  return {
    target,
    serviceBinary: service.binaryFile,
    mihomoBinary: mihomo.binaryFile,
  };
}

export function validateTunInstallerConfig({
  config,
  manifest,
  hookSource,
  wixSource,
  templateSource,
}) {
  if (
    typeof config?.version !== "string" ||
    config.version !== manifest?.tun?.serviceVersion
  ) {
    throw new Error("client and TUN service versions must match exactly");
  }
  const beforeBuildCommand = config?.build?.beforeBuildCommand;
  if (
    typeof beforeBuildCommand !== "string" ||
    !beforeBuildCommand.includes("scripts/tun/prepare-assets.ps1") ||
    !beforeBuildCommand.includes("-ValidateLockedAssetsOnly")
  ) {
    throw new Error(
      "Tauri packaging must validate the locked TUN service without rebuilding it",
    );
  }
  const bundle = config?.bundle;
  if (
    !Array.isArray(bundle?.targets) ||
    !bundle.targets.includes("msi") ||
    !bundle.targets.includes("nsis")
  ) {
    throw new Error("both MSI and NSIS installers are required");
  }
  for (const binary of ["binaries/mihomo", "binaries/clasht-service"]) {
    if (!bundle.externalBin?.includes(binary)) {
      throw new Error(`required external binary is missing: ${binary}`);
    }
  }
  const requiredRoutingResources = {
    "resources/routing/GeoSite.dat": "routing/GeoSite.dat",
    "resources/routing/Country.mmdb": "routing/Country.mmdb",
    "resources/routing/manifest.json": "routing/manifest.json",
    "resources/routing/manifest.sig": "routing/manifest.sig",
    "resources/routing/LICENSES/geosite.txt": "routing/LICENSES/geosite.txt",
    "resources/routing/LICENSES/country-mmdb.txt":
      "routing/LICENSES/country-mmdb.txt",
  };
  for (const [source, destination] of Object.entries(
    requiredRoutingResources,
  )) {
    if (bundle.resources?.[source] !== destination) {
      throw new Error(`required routing resource is missing: ${source}`);
    }
  }
  const windows = bundle.windows;
  if (
    windows?.nsis?.installMode !== "perMachine" ||
    windows.nsis.installerHooks !== "./windows/hooks.nsh" ||
    windows.nsis.template !== "./windows/installer.nsi"
  ) {
    throw new Error(
      "NSIS must use the fixed per-machine bootstrap template and service hook",
    );
  }
  if (
    !windows?.wix?.fragmentPaths?.includes(
      "./windows/fragments/tun-service.wxs",
    ) ||
    !windows.wix.componentRefs?.includes("ClashTTunServiceInstaller")
  ) {
    throw new Error("MSI must link the fixed TUN service fragment");
  }
  for (const required of [
    "NSIS_HOOK_POSTINSTALL",
    "NSIS_HOOK_PREUNINSTALL",
    "clasht-service.exe",
    "uninstall.exe",
    "SetErrorLevel 1603",
    "Abort",
    "CLASHT_BOOTSTRAP_INSTALLER",
    "CLASHT_BOOTSTRAP_UNINSTALLER",
    "CLASHT_CAPTURE_UNINSTALL_BOOTSTRAP_VALUE",
    "clasht-bootstrap-value.txt",
    `ExecWait '"\${EXECUTABLE}" \${COMMAND}`,
    "--installer-current-user-sid",
    "--installer-token-is-elevated",
    '--registered-user-sid "$RegisteredUserSid"',
    'ExecShellWait "runas"',
    "ExecWait",
    'HKLM "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System" "EnableLUA"',
    "requires an administrator token when UAC is disabled",
    "MessageBox MB_OK|MB_ICONSTOP",
  ]) {
    if (!hookSource.includes(required)) {
      throw new Error(`NSIS failure contract is missing: ${required}`);
    }
  }
  for (const forbidden of ["$USERNAME", "UserInfo::GetName", "repair' $0"]) {
    if (hookSource.includes(forbidden)) {
      throw new Error(
        "NSIS hooks must use only the SID captured before elevation",
      );
    }
  }
  for (const required of [
    "RequestExecutionLevel user",
    "${UnStrTrimNewLines}",
    'CLASHT_BOOTSTRAP_INSTALLER "${MAINBINARYSRCPATH}"',
    "CLASHT_BOOTSTRAP_UNINSTALLER",
  ]) {
    if (!templateSource?.includes(required)) {
      throw new Error(`NSIS bootstrap template is missing: ${required}`);
    }
  }
  if (templateSource.includes("RequestExecutionLevel admin")) {
    throw new Error(
      "NSIS must not elevate before the registered user SID bootstrap",
    );
  }
  for (const required of [
    'Id="ClashTInstallTunService"',
    'Id="ClashTRollbackTunService"',
    'Id="ClashTCommitTunServiceInstall"',
    'Id="ClashTUninstallTunService"',
    'Id="ClashTUninstallServiceBinary"',
    'BinaryKey="ClashTUninstallServiceBinary"',
    'SourceFile="$(sys.SOURCEFILEDIR)..\\..\\binaries\\clasht-service-x86_64-pc-windows-msvc.exe"',
    'ExeCommand="uninstall"',
    'Execute="rollback"',
    'Execute="commit"',
    'Return="check"',
    "--registered-user-sid",
    "--retain-install-receipt",
    "rollback-msi-install",
    "commit-msi-install",
    "[UserSID]",
    'HideTarget="yes"',
  ]) {
    if (!wixSource.includes(required)) {
      throw new Error(`MSI rollback contract is missing: ${required}`);
    }
  }
}

async function inspectFile(path) {
  const [metadata, bytes] = await Promise.all([stat(path), readFile(path)]);
  return {
    size: metadata.size,
    sha256: createHash("sha256").update(bytes).digest("hex"),
  };
}

async function main() {
  const [
    manifestPath,
    assetsDirectory,
    target,
    configPath,
    hookPath,
    wixPath,
    templatePath,
  ] = process.argv.slice(2);
  if (
    !manifestPath ||
    !assetsDirectory ||
    !target ||
    !configPath ||
    !hookPath ||
    !wixPath ||
    !templatePath
  ) {
    throw new Error(
      "usage: validate-tun-assets.mjs <manifest.json> <assets-directory> <target> <tauri.conf.json> <hooks.nsh> <tun-service.wxs> <installer.nsi>",
    );
  }
  const [manifestSource, configSource, hookSource, wixSource, templateSource] =
    await Promise.all([
      readFile(manifestPath, "utf8"),
      readFile(configPath, "utf8"),
      readFile(hookPath, "utf8"),
      readFile(wixPath, "utf8"),
      readFile(templatePath, "utf8"),
    ]);
  const manifest = JSON.parse(manifestSource);
  const service = requireAsset(manifest.tun?.assets?.[target], "service");
  const mihomo = requireAsset(manifest.assets?.[target], "mihomo");
  const files = new Map(
    await Promise.all(
      [service.binaryFile, mihomo.binaryFile].map(async (name) => [
        name,
        await inspectFile(join(assetsDirectory, name)),
      ]),
    ),
  );
  validateTunInstallerConfig({
    config: JSON.parse(configSource),
    manifest,
    hookSource,
    wixSource,
    templateSource,
  });
  process.stdout.write(
    `${JSON.stringify(validateTunAssets({ manifest, target, files }))}\n`,
  );
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((error) => {
    process.stderr.write(
      `${error instanceof Error ? error.message : "TUN asset validation failed"}\n`,
    );
    process.exitCode = 1;
  });
}
