param(
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$CargoPath = 'cargo',
    [string]$NodePath = 'node',
    [switch]$ValidateLockedAssetsOnly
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
$nsisTemplate = Join-Path $repositoryRoot 'src-tauri\windows\installer.nsi'

function Get-Sha256Hash([string]$Path) {
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $sha256 = [System.Security.Cryptography.SHA256]::Create()
        try {
            return [System.BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '')
        } finally {
            $sha256.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

if (-not $ValidateLockedAssetsOnly) {
    & $CargoPath build --release --locked --target $Target --manifest-path $serviceManifest
    if ($LASTEXITCODE -ne 0) { throw 'clashTService release build failed' }

    # 发布验证仍要求当前构建与已审核资产逐字节一致；普通 CI 会分开编译源码和校验锁定资产。
    $builtHash = Get-Sha256Hash $builtService
    $lockedHash = Get-Sha256Hash $lockedService
    if ($builtHash -ne $lockedHash) {
        throw "service build differs from the locked asset; review the binary and refresh manifest.json explicitly"
    }
}

& $NodePath $validator $manifestPath $assetsDirectory $Target $tauriConfig $nsisHooks $wixFragment $nsisTemplate
if ($LASTEXITCODE -ne 0) { throw 'TUN release asset validation failed' }
