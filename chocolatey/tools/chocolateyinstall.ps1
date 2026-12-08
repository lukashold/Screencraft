$ErrorActionPreference = 'Stop'

$isArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64

if ($isArm64) {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.3.0/Screencraft-Setup-0.3.0-arm64.exe'
  $checksum = '9586AFC6E33DEA33C160773FF2ECDA47EFDD0EE2D7A84D75ED88CFB9C674231F'
} else {
  $url      = 'https://github.com/lukashold/Screencraft/releases/download/v0.3.0/Screencraft-Setup-0.3.0-x64.exe'
  $checksum = '76F5F4E96B95FCA36AB9B423BBD3738F0609463468FBC65B54E3790E79160D20'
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
