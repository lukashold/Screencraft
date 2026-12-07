$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.2/Screencraft-Setup-0.2.2-arm64.exe'
  $checksum = '0F38C6D0F85F99A8CA2CA8C4C88B6DF560D366C0987C5B755A473C1941458D0A'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.2.2/Screencraft-Setup-0.2.2-x64.exe'
  $checksum = '2610AD18F2E19D3B54AD00DDAB39C4AEC250765DD852F4261A2F8A3647914CBC'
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
