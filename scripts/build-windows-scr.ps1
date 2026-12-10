# Build MatrixDreams.scr, the Windows screensaver.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows-scr.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows-scr.ps1 -Install
#
# The result is dist\MatrixDreams.scr.  -Install copies it to %SystemRoot%\System32
# (needs an elevated prompt) or, without elevation, to %LOCALAPPDATA%\MatrixDreams
# and tells you how to pick it.  A .scr is just an .exe with another name.
param([switch]$Install)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

cargo build --profile dist -p matrix-dreams-scr
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\dist\matrix-dreams-scr.exe "dist\MatrixDreams.scr" -Force
Write-Host "built dist\MatrixDreams.scr"

if ($Install) {
    $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($isAdmin) {
        Copy-Item "dist\MatrixDreams.scr" (Join-Path $env:SystemRoot "System32\MatrixDreams.scr") -Force
        Write-Host "installed to System32; choose Matrix Dreams in Settings > Personalization > Lock screen > Screen saver settings"
    } else {
        $dest = Join-Path $env:LOCALAPPDATA "MatrixDreams"
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        Copy-Item "dist\MatrixDreams.scr" $dest -Force
        Write-Host "installed to $dest\MatrixDreams.scr"
        Write-Host "Right-click it and choose Install, or run it with /s to try it."
    }
}
