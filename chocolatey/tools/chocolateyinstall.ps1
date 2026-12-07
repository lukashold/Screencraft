$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.4/Screencraft-Setup-0.2.4-arm64.exe'
  $checksum = '4EE28050728E026D01BA42CC0724637FF9764542B7BB919FEA6F57E489B38137'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.4/Screencraft-Setup-0.2.4-x64.exe'
  $checksum = '016647CF052B7B19433DC943729728A15A55639F3CB054688B8FDD1CE431B3D2'
}

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileType       = 'exe'
  url64bit       = $url
  softwareName   = 'Screencraft*'
  checksum64     = $checksum
  checksumType64 = 'sha256'
  silentArgs     = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-'
  validExitCodes = @(0)
}

Install-ChocolateyPackage @packageArgs
