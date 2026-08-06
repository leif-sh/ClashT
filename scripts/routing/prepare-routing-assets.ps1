param(
  [string]$Destination = (Join-Path $PSScriptRoot '..\..\src-tauri\resources\routing')
)

$ErrorActionPreference = 'Stop'
$destinationPath = [System.IO.Path]::GetFullPath($Destination)
$manifestPath = Join-Path $destinationPath 'manifest.json'
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json

foreach ($asset in $manifest.assets) {
  $target = Join-Path $destinationPath $asset.filename
  $valid = Test-Path -LiteralPath $target
  if ($valid) {
    $file = Get-Item -LiteralPath $target
    $hash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash
    $valid = $file.Length -eq $asset.size -and $hash -eq $asset.sha256
  }
  if ($valid) {
    Write-Host "$($asset.filename) already matches the fixed manifest."
    continue
  }

  $temporary = "$target.download"
  try {
    Invoke-WebRequest `
      -Headers @{ Accept = 'application/octet-stream'; 'User-Agent' = 'clashT-build' } `
      -Uri "https://api.github.com/repos/MetaCubeX/meta-rules-dat/releases/assets/$($asset.asset_id)" `
      -OutFile $temporary
    $file = Get-Item -LiteralPath $temporary
    $hash = (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash
    if ($file.Length -ne $asset.size -or $hash -ne $asset.sha256) {
      throw "$($asset.filename) does not match the fixed manifest"
    }
    Move-Item -LiteralPath $temporary -Destination $target -Force
  } finally {
    Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue
  }
}
