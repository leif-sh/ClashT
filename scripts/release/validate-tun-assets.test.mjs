import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import {
  validateTunAssets,
  validateTunInstallerConfig,
} from "./validate-tun-assets.mjs";

const target = "x86_64-pc-windows-msvc";
test("MSI cleanup survives missing installed service files and still checks failures", () => {
  const source = readFileSync(
    new URL(
      "../../src-tauri/windows/fragments/tun-service.wxs",
      import.meta.url,
    ),
    "utf8",
  );
  const action = source.match(
    /<CustomAction\s+Id="ClashTUninstallTunService"[\s\S]*?\/>/,
  )?.[0];
  assert.ok(action);
  assert.match(action, /BinaryKey="ClashTUninstallServiceBinary"/);
  assert.match(action, /ExeCommand="uninstall"/);
  assert.match(action, /Execute="deferred"/);
  assert.match(action, /Impersonate="no"/);
  assert.match(action, /Return="check"/);
  assert.doesNotMatch(action, /INSTALLDIR|Directory=|FileKey=/);
  assert.match(
    source,
    /<Binary\s+Id="ClashTUninstallServiceBinary"\s+SourceFile="\$\(sys\.SOURCEFILEDIR\)\.\.\\\.\.\\binaries\\clasht-service-x86_64-pc-windows-msvc\.exe"\s*\/>/,
  );
  assert.match(
    source,
    /<Custom Action="ClashTUninstallTunService" Before="RemoveFiles">\s*REMOVE~=&quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE\s*<\/Custom>/,
  );
});
test("service mihomo verification matches the packaged asset manifest", () => {
  const locked = JSON.parse(
    readFileSync(
      new URL("../../src-tauri/binaries/manifest.json", import.meta.url),
      "utf8",
    ),
  ).assets[target];
  const source = readFileSync(
    new URL("../../src-service/src/installer.rs", import.meta.url),
    "utf8",
  );
  const size = source.match(/const MIHOMO_SIZE: u64 = ([\d_]+);/);
  const hash = source.match(/const MIHOMO_SHA256: &str = "([A-Fa-f\d]+)";/);
  assert.ok(size);
  assert.ok(hash);
  assert.equal(Number(size[1].replaceAll("_", "")), locked.binarySize);
  assert.equal(hash[1].toUpperCase(), locked.binarySha256.toUpperCase());
});
const manifest = {
  version: "v1.19.27",
  assets: {
    [target]: {
      binaryFile: `mihomo-${target}.exe`,
      binarySize: 47_169_024,
      binarySha256:
        "77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D",
    },
  },
  tun: {
    serviceName: "clashTService",
    displayName: "clashT Experimental TUN Service",
    startType: "demand",
    account: "LocalSystem",
    serviceVersion: "0.1.0-1",
    wintun: {
      delivery: "embedded-in-mihomo",
      separateDll: false,
      upstream: "https://www.wintun.net/",
      license: "GPL-2.0-only",
    },
    assets: {
      [target]: {
        binaryFile: `clasht-service-${target}.exe`,
        binarySize: 1_234_567,
        binarySha256: "A".repeat(64),
      },
    },
  },
};

const files = new Map([
  [
    `mihomo-${target}.exe`,
    {
      size: 47_169_024,
      sha256:
        "77f8dee03001916c2b7c28c3094690bc5f78f0e8c2187f1488073214417dc44d",
    },
  ],
  [`clasht-service-${target}.exe`, { size: 1_234_567, sha256: "a".repeat(64) }],
]);

test("accepts the fixed service, mihomo and embedded Wintun contract", () => {
  assert.deepEqual(validateTunAssets({ manifest, target, files }), {
    target,
    serviceBinary: `clasht-service-${target}.exe`,
    mihomoBinary: `mihomo-${target}.exe`,
  });
});

test("rejects a missing service or mihomo binary", () => {
  for (const missing of files.keys()) {
    const incomplete = new Map(files);
    incomplete.delete(missing);
    assert.throws(
      () => validateTunAssets({ manifest, target, files: incomplete }),
      /missing/,
    );
  }
});

test("rejects size or hash drift", () => {
  const wrongHash = new Map(files);
  wrongHash.set(`clasht-service-${target}.exe`, {
    size: 1_234_567,
    sha256: "b".repeat(64),
  });
  assert.throws(
    () => validateTunAssets({ manifest, target, files: wrongHash }),
    /SHA-256/,
  );

  const wrongSize = new Map(files);
  wrongSize.set(`mihomo-${target}.exe`, {
    size: 1,
    sha256: files.get(`mihomo-${target}.exe`).sha256,
  });
  assert.throws(
    () => validateTunAssets({ manifest, target, files: wrongSize }),
    /size/,
  );
});

test("rejects incomplete service and Wintun metadata", () => {
  for (const mutate of [
    (copy) => delete copy.tun.serviceVersion,
    (copy) => (copy.tun.startType = "automatic"),
    (copy) => delete copy.tun.assets[target].binarySha256,
    (copy) => delete copy.tun.wintun.upstream,
    (copy) => (copy.tun.wintun.separateDll = true),
  ]) {
    const copy = structuredClone(manifest);
    mutate(copy);
    assert.throws(() => validateTunAssets({ manifest: copy, target, files }));
  }
});

test("requires per-machine NSIS and rollback-aware MSI service hooks", () => {
  const config = {
    version: "0.1.0-1",
    build: {
      beforeBuildCommand:
        "npm run build && powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/tun/prepare-assets.ps1 -ValidateLockedAssetsOnly",
    },
    bundle: {
      targets: ["nsis", "msi"],
      externalBin: ["binaries/mihomo", "binaries/clasht-service"],
      resources: {
        "resources/routing/GeoSite.dat": "routing/GeoSite.dat",
        "resources/routing/Country.mmdb": "routing/Country.mmdb",
        "resources/routing/manifest.json": "routing/manifest.json",
        "resources/routing/manifest.sig": "routing/manifest.sig",
        "resources/routing/LICENSES/geosite.txt":
          "routing/LICENSES/geosite.txt",
        "resources/routing/LICENSES/country-mmdb.txt":
          "routing/LICENSES/country-mmdb.txt",
      },
      windows: {
        nsis: {
          installMode: "perMachine",
          template: "./windows/installer.nsi",
          installerHooks: "./windows/hooks.nsh",
        },
        wix: {
          fragmentPaths: ["./windows/fragments/tun-service.wxs"],
          componentRefs: ["ClashTTunServiceInstaller"],
        },
      },
    },
  };
  const hookSource = `
    !macro NSIS_HOOK_POSTINSTALL
      ExecWait '"$INSTDIR\\clasht-service.exe" repair --registered-user-sid "$RegisteredUserSid"' $0
      ExecWait '"$INSTDIR\\uninstall.exe" /S _?=$INSTDIR' $1
      SetErrorLevel 1603
      Abort "service installation failed"
    !macroend
    !macro NSIS_HOOK_PREUNINSTALL
      ExecWait '"$INSTDIR\\clasht-service.exe" uninstall' $0
    !macroend
    !macro CLASHT_BOOTSTRAP_INSTALLER SOURCE
      ReadRegDWORD $0 HKLM "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System" "EnableLUA"
      Abort "clashT requires an administrator token when UAC is disabled"
      MessageBox MB_OK|MB_ICONSTOP "UAC is required"
      ExecWait '"\${EXECUTABLE}" \${COMMAND}
      clasht-bootstrap-value.txt
      --installer-current-user-sid
      --installer-token-is-elevated
      ExecShellWait "runas"
    !macroend
    !macro CLASHT_BOOTSTRAP_UNINSTALLER
      CLASHT_CAPTURE_UNINSTALL_BOOTSTRAP_VALUE
    !macroend
  `;
  const templateSource = `
    RequestExecutionLevel user
    \${UnStrTrimNewLines}
    !insertmacro CLASHT_BOOTSTRAP_INSTALLER "\${MAINBINARYSRCPATH}"
    !insertmacro CLASHT_BOOTSTRAP_UNINSTALLER
  `;
  const wixSource = `
    <CustomAction Id="ClashTInstallTunService" Return="check" Execute="deferred"
      HideTarget="yes"
      ExeCommand="repair --registered-user-sid &quot;[UserSID]&quot; --retain-install-receipt" />
    <CustomAction Id="ClashTRollbackTunService" Execute="rollback"
      ExeCommand="rollback-msi-install" />
    <CustomAction Id="ClashTCommitTunServiceInstall" Execute="commit"
      ExeCommand="commit-msi-install" />
    <Binary Id="ClashTUninstallServiceBinary"
      SourceFile="$(sys.SOURCEFILEDIR)..\\..\\binaries\\clasht-service-x86_64-pc-windows-msvc.exe" />
    <CustomAction Id="ClashTUninstallTunService" Return="check"
      BinaryKey="ClashTUninstallServiceBinary" ExeCommand="uninstall" />
  `;
  assert.doesNotThrow(() =>
    validateTunInstallerConfig({
      config,
      manifest,
      hookSource,
      wixSource,
      templateSource,
    }),
  );

  for (const mutate of [
    ({ config: copy }) =>
      (copy.build.beforeBuildCommand = copy.build.beforeBuildCommand.replace(
        " -ValidateLockedAssetsOnly",
        "",
      )),
    ({ config: copy }) =>
      (copy.bundle.windows.nsis.installMode = "currentUser"),
    ({ config: copy }) => copy.bundle.externalBin.pop(),
    ({ config: copy }) =>
      delete copy.bundle.resources["resources/routing/GeoSite.dat"],
    ({ config: copy }) => delete copy.bundle.windows.nsis.template,
    ({ hookSource: source }) => ({
      hookSource: source.replaceAll("Abort", ""),
    }),
    ({ hookSource: source }) => ({
      hookSource: source.replace('"EnableLUA"', '"ConsentPromptBehaviorAdmin"'),
    }),
    ({ hookSource: source }) => ({
      hookSource: source.replace("MessageBox MB_OK|MB_ICONSTOP", "DetailPrint"),
    }),
    ({ wixSource: source }) => ({
      wixSource: source.replace('Execute="rollback"', ""),
    }),
    ({ wixSource: source }) => ({
      wixSource: source.replace('Execute="commit"', ""),
    }),
    ({ wixSource: source }) => ({
      wixSource: source.replace(
        'BinaryKey="ClashTUninstallServiceBinary"',
        'Directory="INSTALLDIR"',
      ),
    }),
    ({ wixSource: source }) => ({
      wixSource: source.replace("[UserSID]", "S-1-5-18"),
    }),
    ({ hookSource: source }) => ({
      hookSource: source.replace("$RegisteredUserSid", "$USERNAME"),
    }),
    ({ templateSource: source }) => ({
      templateSource: source.replace(
        "RequestExecutionLevel user",
        "RequestExecutionLevel admin",
      ),
    }),
  ]) {
    const candidate = {
      config: structuredClone(config),
      manifest,
      hookSource,
      wixSource,
      templateSource,
    };
    Object.assign(candidate, mutate(candidate));
    assert.throws(() => validateTunInstallerConfig(candidate));
  }
});

test("rejects a service built for a different client version", () => {
  const config = { version: "0.1.0-2" };
  assert.throws(
    () =>
      validateTunInstallerConfig({
        config,
        manifest,
        hookSource: "",
        wixSource: "",
        templateSource: "",
      }),
    /version/,
  );
});
