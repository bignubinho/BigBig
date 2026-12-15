# BIGBIG release build + package, one command.
#
# Builds the two executables under their internal names
# (bigbig-launcher.exe, bigbig-game.exe -- distinct on NTFS, unlike the
# packaged BIGBIG.exe / bin\BigBig.exe pair), then hands the release
# folder to tools\bigbig-package.ps1, which renames them into staging,
# checks identity/freshness and writes the zip + .sha256 pair.
#
#   powershell -File tools\bigbig-build.ps1
#   powershell -File tools\bigbig-build.ps1 -TargetDir D:\canct\build-target\bigbig -OutDir D:\canct\releases
#
# The version is never typed here: the build stamps BIGBIG_VERSION from
# the repo (apps\clancy\build.rs), and the package reads the same file.
# Deploying stays separate (game closed, backup first); this script
# never copies into an install folder and never starts the game.
[CmdletBinding()]
param(
    [string]$RepoDir = '',
    [string]$TargetDir = '',
    [string]$OutDir = '',
    [string]$Note = '',
    [switch]$Force,
    [switch]$SkipPackage
)
$ErrorActionPreference = 'Stop'
if (-not $RepoDir) {
    $RepoDir = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { (Get-Location).Path }
}
if (-not $TargetDir) { $TargetDir = Join-Path $RepoDir 'target' }
$version = (Get-Content (Join-Path $RepoDir 'BIGBIG_VERSION') -Raw).Trim().Split()[0]
if (-not $version) { throw 'BIGBIG_VERSION is empty' }
Write-Output "building BIGBIG $version (target: $TargetDir)"

$env:CARGO_TARGET_DIR = $TargetDir
Push-Location $RepoDir
try {
    & cargo build --release -p clancy-launcher -p clancy
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$release = Join-Path $TargetDir 'release'
foreach ($name in @('bigbig-launcher.exe', 'bigbig-game.exe')) {
    $exe = Join-Path $release $name
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "build did not produce $exe (internal names changed?)"
    }
    Write-Output "built: $exe ($((Get-Item -LiteralPath $exe).Length) bytes)"
}
if ($SkipPackage) {
    Write-Output "skip-package: stage with tools\bigbig-package.ps1 -ExeDir $release"
    exit 0
}
$packageArgs = @{ ExeDir = $release; RepoDir = $RepoDir }
if ($OutDir) { $packageArgs.OutDir = $OutDir }
if ($Note) { $packageArgs.Note = $Note }
if ($Force) { $packageArgs.Force = $true }
& (Join-Path $RepoDir 'tools\bigbig-package.ps1') @packageArgs
if ($LASTEXITCODE -ne 0) { throw "bigbig-package.ps1 failed with exit code $LASTEXITCODE" }
