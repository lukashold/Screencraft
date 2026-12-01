$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.1.0/Screencraft-Setup-0.1.0-arm64.exe'
  $checksum = '016F371F6EE52231ED965308935CB9B744C1A4BBFF15C5CBD15CFFA3A21FE5DD'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.1.0/Screencraft-Setup-0.1.0-x64.exe'
  $checksum = '95B58390CEF66F18A14190B491D88ECFB42EAE3D27159959B41C6D3A976C9F52'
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
