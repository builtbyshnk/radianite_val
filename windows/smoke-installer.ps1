param(
  [Parameter(Mandatory)]
  [string]$Setup,
  [Parameter(Mandatory)]
  [string]$Executable
)

$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:RUNNER_TEMP 'Radianite install smoke test'
$installedExe = Join-Path $installDir 'radianite.exe'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Radianite'
$first = Start-Process $Setup -ArgumentList "/S /D=$installDir" -Wait -PassThru
if ($first.ExitCode -ne 0 -or
    !(Test-Path $installedExe) -or
    (Get-FileHash $installedExe).Hash -ne (Get-FileHash $Executable).Hash) {
  throw 'Clean installation failed'
}
# A legacy NSIS install stored InstallLocation wrapped in quotes.
Set-ItemProperty $uninstallKey InstallLocation ('"' + $installDir + '"')
$expectedHash = (Get-FileHash $Executable).Hash
Set-Content $installedExe 'old executable'
$previousApp = Start-Process pwsh -ArgumentList '-NoProfile -Command "Start-Sleep -Seconds 5"' -PassThru
$upgrade = Start-Process $Setup -ArgumentList "/UPDATE /S /WAITPID=$($previousApp.Id)" -Wait -PassThru
if ($upgrade.ExitCode -ne 0 -or
    !$previousApp.HasExited -or
    (Get-FileHash $installedExe).Hash -ne $expectedHash -or
    (Get-ItemPropertyValue $uninstallKey InstallLocation) -ne $installDir) {
  throw 'Update did not wait for the previous app or replace the legacy installation'
}
$removal = Start-Process (Join-Path $installDir 'uninstall.exe') -ArgumentList '/S' -Wait -PassThru
if ($removal.ExitCode -ne 0 -or (Test-Path $installedExe) -or (Test-Path $uninstallKey)) {
  throw 'Uninstall failed'
}
