param(
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$CargoPath = 'cargo',
    [string]$NodePath = 'node'
)

$ErrorActionPreference = 'Stop'
$repositoryRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$manifestPath = Join-Path $repositoryRoot 'src-tauri\binaries\manifest.json'
$assetsDirectory = Join-Path $repositoryRoot 'src-tauri\binaries'
$serviceManifest = Join-Path $repositoryRoot 'src-service\Cargo.toml'
$builtService = Join-Path $repositoryRoot "src-service\target\$Target\release\clasht-service.exe"
$lockedService = Join-Path $assetsDirectory "clasht-service-$Target.exe"
$validator = Join-Path $repositoryRoot 'scripts\release\validate-tun-assets.mjs'
$tauriConfig = Join-Path $repositoryRoot 'src-tauri\tauri.conf.json'
$nsisHooks = Join-Path $repositoryRoot 'src-tauri\windows\hooks.nsh'
$wixFragment = Join-Path $repositoryRoot 'src-tauri\windows\fragments\tun-service.wxs'

& $CargoPath build --release --locked --target $Target --manifest-path $serviceManifest
if ($LASTEXITCODE -ne 0) { throw 'clashTService release build failed' }

# 先比较再复制，避免一次失败的准备命令悄悄覆盖已锁定、已写入清单的发布资产。
$builtHash = (Get-FileHash -LiteralPath $builtService -Algorithm SHA256).Hash
$lockedHash = (Get-FileHash -LiteralPath $lockedService -Algorithm SHA256).Hash
if ($builtHash -ne $lockedHash) {
    throw "service build differs from the locked asset; review the binary and refresh manifest.json explicitly"
}

& $NodePath $validator $manifestPath $assetsDirectory $Target $tauriConfig $nsisHooks $wixFragment
if ($LASTEXITCODE -ne 0) { throw 'TUN release asset validation failed' }
