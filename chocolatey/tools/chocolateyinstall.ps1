$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.0/Screencraft-Setup-0.2.0-arm64.exe'
  $checksum = '79B4B04F80459FB10661DF652BDFD305C9714C6FBD91D0F5EE4FCB8D19302672'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.0/Screencraft-Setup-0.2.0-x64.exe'
  $checksum = '472FBA22610A9EA8467D9CE9450F553D386A5F0CE9E7AB9D8FDB030290823EF2'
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
