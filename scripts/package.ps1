$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$runtime = 'node_modules/electron/dist'
if ((node -p "process.platform + '-' + process.arch") -ne 'win32-x64') { throw 'Build on Windows x64' }
if (!(Test-Path "$runtime/electron.exe")) { throw 'Run npm ci first' }
$stage = New-Item -ItemType Directory -Path "dist/build-$([guid]::NewGuid())/TrayDock" -Force
Get-ChildItem $runtime -Exclude resources,electron.exe | Copy-Item -Destination $stage.FullName -Recurse
Copy-Item "$runtime/electron.exe" "$stage/TrayDock.exe"
New-Item -ItemType Directory "$stage/resources/app" -Force | Out-Null
Copy-Item src,package.json,README.md,LICENSE "$stage/resources/app" -Recurse
$zip = "dist/TrayDock-v1.0-win-x64.zip"
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($stage.FullName, (Join-Path $PWD $zip), 'Optimal', $true)
"$(node -p "require('crypto').createHash('sha256').update(require('fs').readFileSync(process.argv[1])).digest('hex')" $zip)  $(Split-Path $zip -Leaf)" | Set-Content "$zip.sha256" -Encoding ASCII
