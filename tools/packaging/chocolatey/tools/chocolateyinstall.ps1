$ErrorActionPreference = 'Stop'

$toolsDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$exe      = Join-Path $toolsDir 'Macronaut.exe'

# The portable exe from the GitHub release, checked against its SHA-256.
$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileFullPath   = $exe
  url64bit       = 'https://github.com/gtjevptje/Macronaut/releases/download/v2.3.7/Macronaut.exe'
  checksum64     = '8e29cbb3d0b1d04566dd166745128f162b243af6afa0039048393937fb601f78'
  checksumType64 = 'sha256'
}
Get-ChocolateyWebFile @packageArgs

# Macronaut is a windowed app: the .gui file tells the shim not to wait for it.
Set-Content -Path "$exe.gui" -Value '' -Encoding Ascii

$programs = [Environment]::GetFolderPath('CommonPrograms')
Install-ChocolateyShortcut -ShortcutFilePath (Join-Path $programs 'Macronaut.lnk') `
  -TargetPath $exe -WorkingDirectory $toolsDir -Description 'Macronaut'
