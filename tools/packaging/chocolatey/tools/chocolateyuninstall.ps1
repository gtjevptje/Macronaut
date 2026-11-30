$ErrorActionPreference = 'Stop'

# Chocolatey removes the package folder (and the exe) itself; only the shortcut
# is outside it. Scripts and settings in %USERPROFILE%\.macronaut are kept.
$shortcut = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Macronaut.lnk'
if (Test-Path $shortcut) { Remove-Item $shortcut -Force }
