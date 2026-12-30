$ErrorActionPreference = 'Stop'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Set-Location (Join-Path (Split-Path $PSScriptRoot -Parent) "rust")

cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$exe = Join-Path $PWD "target\release\TrayDock.exe"
$outDir = Join-Path (Split-Path $PSScriptRoot -Parent) "dist\rust-native"
New-Item -ItemType Directory -Path $outDir -Force | Out-Null
$dest = Join-Path $outDir "TrayDock.exe"
Copy-Item $exe $dest -Force

$hash = (Get-FileHash $dest -Algorithm SHA256).Hash.ToLower()
"$hash  TrayDock.exe" | Set-Content "$dest.sha256" -Encoding ASCII
$sizeMB = [math]::Round((Get-Item $dest).Length / 1MB, 2)
Write-Output "Built $dest ($sizeMB MB) | SHA256: $hash"
