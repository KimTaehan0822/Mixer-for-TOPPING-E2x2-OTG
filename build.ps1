# Builds the installer: .\build.ps1, or .\build.ps1 --features no-48v for tests on a real device.
# Without the remap the program would carry the path of the user's folder, and so the name of the Windows account.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
Push-Location "$PSScriptRoot\app"
try { npx -y '@tauri-apps/cli@2.13.1' build @args } finally { Pop-Location; Remove-Item Env:RUSTFLAGS }
exit $LASTEXITCODE
