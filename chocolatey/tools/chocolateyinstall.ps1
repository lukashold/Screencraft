$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.5/Screencraft-Setup-0.2.5-arm64.exe'
  $checksum = '6B75EEABAA608FC4F879002EB00763357B7AA7D2D4EDDC446B8CA9A7821DC206'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.5/Screencraft-Setup-0.2.5-x64.exe'
  $checksum = 'F81F27CFBC4C684E84FBAF200A096DD3B6FAE80B34B46BBCABF01A87562681F2'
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
