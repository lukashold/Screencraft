$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.1/Screencraft-Setup-0.2.1-arm64.exe'
  $checksum = '634C5B2598899E6DEE157EB9F3DEA8D12E623606F17503A0CF4076E36D7CC677'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.1/Screencraft-Setup-0.2.1-x64.exe'
  $checksum = '0A1B8F072992895B9A063D93D77618C4CC8D2887EB461D5B6259E8534315F0C3'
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
