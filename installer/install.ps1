# One-Click Windows Installer für Screencraft (inkl. optionaler FFmpeg-Prüfung)
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\Screencraft",
    [string]$BinaryPath = ""
)

$ErrorActionPreference = "Stop"
$scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptRoot

if (-not $BinaryPath) {
    $candidates = @(
        (Join-Path $repoRoot "target\aarch64-pc-windows-gnullvm\release\screencraft.exe"),
        (Join-Path $repoRoot "target\release\screencraft.exe")
    )
    $BinaryPath = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
}

if (-not $BinaryPath -or -not (Test-Path $BinaryPath)) {
    throw "screencraft.exe nicht gefunden. Bitte zuerst mit 'cargo build --release' bauen."
}

Get-Process screencraft -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 600

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item $BinaryPath (Join-Path $InstallDir "screencraft.exe") -Force
$icoSrc = Join-Path $repoRoot "assets\screencraft.ico"
if (Test-Path $icoSrc) {
    Copy-Item $icoSrc (Join-Path $InstallDir "screencraft.ico") -Force
}

$ws = New-Object -ComObject WScript.Shell
$shortcuts = @(
    (Join-Path $env:USERPROFILE "Desktop\Screencraft.lnk"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Screencraft.lnk")
)
foreach ($lnkPath in $shortcuts) {
    $lnk = $ws.CreateShortcut($lnkPath)
    $lnk.TargetPath = Join-Path $InstallDir "screencraft.exe"
    $lnk.WorkingDirectory = $InstallDir
    $lnk.IconLocation = "$(Join-Path $InstallDir 'screencraft.ico'),0"
    $lnk.Description = "Screencraft - Open-Source Screen Recorder"
    $lnk.Save()
}

if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    Write-Host "Hinweis: FFmpeg wurde nicht im PATH gefunden. Installiere es mit: winget install Gyan.FFmpeg" -ForegroundColor Yellow
}

Write-Host "Screencraft wurde erfolgreich installiert in: $InstallDir" -ForegroundColor Green
