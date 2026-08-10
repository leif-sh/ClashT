Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repositoryRoot = [System.IO.Path]::GetFullPath(
    (Join-Path $PSScriptRoot "..\..\..\..")
)
$npmCache = Join-Path ([System.IO.Path]::GetTempPath()) "clasht-npm-cache"

function Invoke-CiStep {
    param(
        [Parameter(Mandatory)]
        [string] $Name,
        [Parameter(Mandatory)]
        [scriptblock] $Command
    )

    Write-Host "`n==> $Name" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Name failed with exit code $LASTEXITCODE"
    }
}

function Install-FrontendDependencies {
    Write-Host "`n==> Install frontend dependencies" -ForegroundColor Cyan
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        npm.cmd ci --cache $npmCache
        $exitCode = $LASTEXITCODE
        if ($exitCode -eq 0) {
            return
        }
        if ($attempt -lt 3) {
            Write-Warning "npm ci failed with exit code $exitCode; retrying transient Windows filesystem failure ($attempt/3)."
            Start-Sleep -Seconds 1
        }
    }
    throw "Install frontend dependencies failed with exit code $exitCode"
}

Push-Location -LiteralPath $repositoryRoot
try {
    Invoke-CiStep "Configure Rust target" { rustup target add x86_64-pc-windows-msvc }
    Install-FrontendDependencies
    Invoke-CiStep "Validate version contract" { npm.cmd run release:version }
    Invoke-CiStep "Validate release scripts" { npm.cmd run release:test }
    Invoke-CiStep "Check frontend" { npm.cmd run check }
    Invoke-CiStep "Check Rust formatting" { cargo fmt --manifest-path src-tauri/Cargo.toml -- --check }
    Invoke-CiStep "Lint Rust" { cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings }
    Invoke-CiStep "Test Rust" { cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc }
    Invoke-CiStep "Compile TUN service release" { cargo build --release --locked --manifest-path src-service/Cargo.toml --target x86_64-pc-windows-msvc }
    Invoke-CiStep "Compile Tauri release without signing or bundles" { npm.cmd run tauri build -- --target x86_64-pc-windows-msvc --no-bundle }
} finally {
    Pop-Location
}

Write-Host "`nLocal CI-equivalent gate passed." -ForegroundColor Green
