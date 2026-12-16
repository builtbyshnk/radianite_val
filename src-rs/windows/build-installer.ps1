param(
  [Parameter(Mandatory)]
  [ValidateSet('debug', 'release')]
  [string]$BuildProfile
)

$ErrorActionPreference = 'Stop'

$metadata = cargo metadata --manifest-path src-rs/Cargo.toml --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Could not read Cargo metadata' }
$version = ($metadata.packages | Where-Object name -eq 'radianite').version
if ($BuildProfile -eq 'release' -and $env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version") {
  throw "The release tag must match Cargo version $version"
}

$nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
if (!(Test-Path $nsis)) {
  choco install nsis --yes --no-progress
  if ($LASTEXITCODE -ne 0) { throw 'Could not install NSIS' }
}
$exe = Join-Path $metadata.target_directory "$BuildProfile/radianite.exe"
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Missing executable $exe" }
$debugOptions = @()
$suffix = ''
if ($BuildProfile -eq 'debug') {
  $debugOptions = @('/DDEBUG_INSTALLER')
  $suffix = '_debug'
}
$setup = Join-Path $env:RUNNER_TEMP "Radianite_${version}_windows_x64${suffix}.exe"
& $nsis /WX @debugOptions "/DVERSION=$version" "/DAPP_EXE=$exe" "/DOUTPUT=$setup" src-rs/windows/installer.nsi
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $setup -PathType Leaf)) {
  throw 'NSIS did not produce an installer'
}
"version=$version" >> $env:GITHUB_OUTPUT
"setup=$setup" >> $env:GITHUB_OUTPUT
"exe=$exe" >> $env:GITHUB_OUTPUT
