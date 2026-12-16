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
    [switch]$SkipPackage,
    [switch]$AllowDirty
)
$ErrorActionPreference = 'Stop'
if (-not $RepoDir) {
    $RepoDir = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { (Get-Location).Path }
}
if (-not $TargetDir) { $TargetDir = Join-Path $RepoDir 'target' }
$version = (Get-Content (Join-Path $RepoDir 'BIGBIG_VERSION') -Raw).Trim().Split()[0]
if (-not $version) { throw 'BIGBIG_VERSION is empty' }
if ($version -notmatch '^V\d+\.\d+(\.\d+)?$') {
    throw "BIGBIG_VERSION '$version' is not V<major>.<minor>[.<patch>]; refusing to build"
}
# A dirty tree builds code no commit names and the package would
# label it as HEAD: refuse unless -AllowDirty says so out loud
# (bigbig-package.ps1 enforces the same at packaging time).
$dirty = @(git -C $RepoDir status --porcelain 2>$null)
if ($LASTEXITCODE -ne 0) { throw "could not read git status in $RepoDir; refusing to build an unverified tree" }
if ($dirty.Count -gt 0) {
    $msg = "working tree is dirty in ${RepoDir}: $($dirty -join '; ')"
    if ($AllowDirty) { Write-Warning "$msg (-AllowDirty given)" }
    else { throw "$msg; commit or stash first, or pass -AllowDirty explicitly" }
}
Write-Output "building BIGBIG $version (target: $TargetDir)"

$env:CARGO_TARGET_DIR = $TargetDir
Push-Location $RepoDir
try {
    & cargo build --release --locked -p clancy-launcher -p clancy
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
if ($AllowDirty) { $packageArgs.AllowDirty = $true }
& (Join-Path $RepoDir 'tools\bigbig-package.ps1') @packageArgs
if ($LASTEXITCODE -ne 0) { throw "bigbig-package.ps1 failed with exit code $LASTEXITCODE" }
