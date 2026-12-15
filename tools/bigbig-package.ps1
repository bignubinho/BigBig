# BIGBIG release zip, with an explicit whitelist.
#
# The zip used to be assembled by hand in a deploy script outside the repo:
# the whitelist was implicit (whatever had been copied into staging) and
# nothing checked the final entries, so a stray launcher.ini, data\ or
# .bak in staging would have shipped. This script is that packaging, in
# the repo, fail-closed:
#
#   powershell -File tools\bigbig-package.ps1 -ExeDir target\staging-vXXX
#   powershell -File tools\bigbig-package.ps1 -VerifyOnly target\BIGBIG-V2.26.zip
#   powershell -File tools\bigbig-package.ps1 -SelfTest
#
# -ExeDir holds the two built executables: a cargo build folder
# (bigbig-launcher.exe + bigbig-game.exe, renamed into staging) or
# a staged folder (BIGBIG.exe, bin\BigBig.exe). The build output
# wins where both sit in one folder, so a stale BigBig.exe left by
# an older build is never packaged;
# docs and version come from the repo (BIGBIG_VERSION + git describe, no
# version typed by hand). The zip and its .sha256 land in -OutDir
# (default: <repo>\target). Deploying (copying into the install folder)
# stays a separate step, with the game closed and a backup, as before.
#
# Note: the launcher's updater installs only the two exes + VERSION,
# BIGBIG_VERSION, LICENSE, NOTICE from the zip; README*/CHANGELOG*/
# LEIA-ME.txt serve a fresh install. That is known, not a bug.
[CmdletBinding()]
param(
    [string]$ExeDir,
    [string]$RepoDir = '',
    [string]$OutDir,
    [string]$Note = '',
    [string]$VerifyOnly,
    [switch]$SelfTest,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
if (-not $RepoDir) {
    $RepoDir = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { (Get-Location).Path }
}

# The whole whitelist: exact paths inside the zip, nothing else ships.
$script:Whitelist = @(
    'BIGBIG.exe',
    'bin/BigBig.exe',
    'VERSION',
    'BIGBIG_VERSION',
    'LICENSE',
    'NOTICE',
    'README.md',
    'README.en.md',
    'README.pt-BR.md',
    'CHANGELOG.md',
    'CHANGELOG.en.md',
    'LEIA-ME.txt'
)

# Refused even if a future whitelist edit names one by mistake: the
# player's own files, caches, logs, backups and game files never ship.
function Test-Forbidden([string]$rel) {
    $p = $rel -replace '\\', '/'
    $name = Split-Path -Leaf $p
    if ($name -like 'launcher.ini*') { return $true }
    if ($name -eq 'controls.ini') { return $true }
    if ($name -like '*.bak*') { return $true }
    if ($name -like '*.old') { return $true }
    if ($name -like 'RTX*') { return $true }
    if ($name -eq 'donors-cache.txt') { return $true }
    if ($name -like 'game_scarlett*') { return $true }
    if ($name -like '*.dll') { return $true }  # no DLL is whitelisted
    foreach ($dir in @('data/', 'cache/', 'logs/', 'backups/')) {
        if ($p -eq $dir.TrimEnd('/') -or $p.StartsWith($dir)) { return $true }
    }
    return $false
}

function Assert-WhitelistSane {
    foreach ($entry in $script:Whitelist) {
        if (Test-Forbidden $entry) { throw "whitelist names a forbidden entry: $entry" }
    }
    $dupes = $script:Whitelist | Group-Object | Where-Object { $_.Count -gt 1 }
    if ($dupes) { throw "whitelist has duplicates: $($dupes.Name -join ', ')" }
}

# A staging folder holds exactly the whitelist, each file non-empty.
function Test-Staging([string]$stage) {
    $found = @()
    foreach ($file in Get-ChildItem $stage -Recurse -File) {
        $rel = $file.FullName.Substring((Resolve-Path $stage).Path.Length + 1) -replace '\\', '/'
        $found += $rel
        if (Test-Forbidden $rel) { throw "forbidden file in staging: $rel" }
        if ($file.Length -le 0) { throw "empty file in staging: $rel" }
    }
    $extra = @($found | Where-Object { $script:Whitelist -notcontains $_ })
    $missing = @($script:Whitelist | Where-Object { $found -notcontains $_ })
    if ($extra -or $missing) {
        throw "staging is not the whitelist. extra: [$($extra -join ', ')] missing: [$($missing -join ', ')]"
    }
    $hLauncher = (Get-FileHash (Join-Path $stage 'BIGBIG.exe') -Algorithm SHA256).Hash
    $hGame = (Get-FileHash (Join-Path $stage 'bin\BigBig.exe') -Algorithm SHA256).Hash
    if ($hLauncher -eq $hGame) {
        throw "staging has identical BIGBIG.exe and bin\BigBig.exe (NTFS collision): $hLauncher"
    }
}

# A zip holds exactly the whitelist (folder entries aside), non-empty.
function Test-Zip([string]$zip) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $zip).Path)
    try {
        $found = @()
        foreach ($entry in $archive.Entries) {
            $rel = $entry.FullName -replace '\\', '/'
            if ($rel.EndsWith('/')) { continue }
            $found += $rel
            if (Test-Forbidden $rel) { throw "forbidden entry in zip: $rel" }
            if ($entry.Length -le 0) { throw "empty entry in zip: $rel" }
        }
    } finally {
        $archive.Dispose()
    }
    $extra = @($found | Where-Object { $script:Whitelist -notcontains $_ })
    $missing = @($script:Whitelist | Where-Object { $found -notcontains $_ })
    if ($extra -or $missing) {
        throw "zip is not the whitelist. extra: [$($extra -join ', ')] missing: [$($missing -join ', ')]"
    }
    return $found
}

# The two executables to stage from -ExeDir, as (launcher, game):
# the renamed cargo build output where it is there, else the
# staged names. Fail-closed: half a pair is an error naming both.
function Resolve-ExePair([string]$exeDir) {
    $launcher = Join-Path $exeDir 'bigbig-launcher.exe'
    $game = Join-Path $exeDir 'bigbig-game.exe'
    if ((Test-Path $launcher) -or (Test-Path $game)) {
        if (-not (Test-Path $launcher)) { throw "build output incomplete: $game without bigbig-launcher.exe" }
        if (-not (Test-Path $game)) { throw "build output incomplete: $launcher without bigbig-game.exe" }
        return @($launcher, $game)
    }
    $launcher = Join-Path $exeDir 'BIGBIG.exe'
    $game = Join-Path $exeDir 'bin\BigBig.exe'
    if (-not (Test-Path $launcher)) { throw "no launcher in $exeDir (bigbig-launcher.exe or BIGBIG.exe)" }
    if (-not (Test-Path $game)) { throw "no game in $exeDir (bigbig-game.exe or bin\BigBig.exe)" }
    return @($launcher, $game)
}

function Invoke-SelfTest {
    $root = Join-Path ([IO.Path]::GetTempPath()) ("bigbig-package-test-" + [guid]::NewGuid().ToString('N'))
    try {
        $stage = Join-Path $root 'stage'
        New-Item -ItemType Directory -Force (Join-Path $stage 'bin') | Out-Null
        foreach ($entry in $script:Whitelist) {
            $path = Join-Path $stage ($entry -replace '/', '\')
            Set-Content -Encoding ascii $path "fake $entry"
        }
        Test-Staging $stage
        $zip = Join-Path $root 'ok.zip'
        Compress-Archive -Path "$stage\*" -DestinationPath $zip
        [void](Test-Zip $zip)
        Write-Output 'selftest: valid staging and zip pass'

        Set-Content -Encoding ascii (Join-Path $stage 'launcher.ini') 'extra = secret'
        $refused = $false
        try { Test-Staging $stage } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: staging with launcher.ini was not refused' }
        $badZip = Join-Path $root 'bad.zip'
        Compress-Archive -Path "$stage\*" -DestinationPath $badZip
        $refused = $false
        try { [void](Test-Zip $badZip) } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: zip with launcher.ini was not refused' }
        Write-Output 'selftest: launcher.ini refused in staging and in zip'

        Remove-Item (Join-Path $stage 'launcher.ini') -Force
        Copy-Item (Join-Path $stage 'BIGBIG.exe') (Join-Path $stage 'bin\BigBig.exe') -Force
        $refused = $false
        try { Test-Staging $stage } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: identical BIGBIG.exe and bin\BigBig.exe was not refused' }
        Set-Content -Encoding ascii (Join-Path $stage 'bin\BigBig.exe') 'fake bin/BigBig.exe'
        Write-Output 'selftest: binary collision refused'

        # A cargo build folder resolves to the renamed output, even
        # with a stale BigBig.exe beside it; half a pair is refused.
        $build = Join-Path $root 'build'
        New-Item -ItemType Directory -Force $build | Out-Null
        Set-Content -Encoding ascii (Join-Path $build 'bigbig-launcher.exe') 'launcher'
        Set-Content -Encoding ascii (Join-Path $build 'bigbig-game.exe') 'game'
        Set-Content -Encoding ascii (Join-Path $build 'BigBig.exe') 'stale'
        $pair = Resolve-ExePair $build
        if ((Split-Path -Leaf $pair[0]) -ne 'bigbig-launcher.exe' -or (Split-Path -Leaf $pair[1]) -ne 'bigbig-game.exe') {
            throw "selftest: build output not preferred: $($pair -join ', ')"
        }
        Remove-Item (Join-Path $build 'bigbig-game.exe') -Force
        $refused = $false
        try { [void](Resolve-ExePair $build) } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: half a build pair was not refused' }
        Write-Output 'selftest: renamed build output preferred, half pair refused'

        Remove-Item (Join-Path $stage 'NOTICE') -Force
        $refused = $false
        try { Test-Staging $stage } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: staging missing NOTICE was not refused' }
        Write-Output 'selftest: missing whitelist file refused'
        Write-Output 'selftest: PASS'
    } finally {
        if ($root.StartsWith([IO.Path]::GetTempPath()) -and (Test-Path $root)) {
            Remove-Item $root -Recurse -Force
        }
    }
}

Assert-WhitelistSane

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

if ($VerifyOnly) {
    $entries = Test-Zip $VerifyOnly
    Write-Output "verify: $VerifyOnly holds exactly the $($entries.Count) whitelist entries"
    $entries | ForEach-Object { Write-Output "  $_" }
    exit 0
}

if (-not $ExeDir) { throw 'give -ExeDir (a build folder with bigbig-launcher.exe + bigbig-game.exe, or a staged folder with BIGBIG.exe and bin\BigBig.exe), -VerifyOnly <zip>, or -SelfTest' }
if (-not $OutDir) { $OutDir = Join-Path $RepoDir 'target' }

$version = (Get-Content (Join-Path $RepoDir 'BIGBIG_VERSION') -Raw).Trim().Split()[0]
if (-not $version) { throw 'BIGBIG_VERSION is empty' }
$describe = ''
try { $describe = (git -C $RepoDir describe --tags --long 2>$null).Trim() } catch { $describe = '' }

$stage = Join-Path $OutDir ("release-" + $version)
if (Test-Path $stage) {
    # Only ever recreate our own staging name under the output folder.
    if ((Split-Path -Leaf $stage) -notlike 'release-*') { throw "refusing to clear $stage" }
    Remove-Item $stage -Recurse -Force
}
New-Item -ItemType Directory -Force (Join-Path $stage 'bin') | Out-Null
$pair = Resolve-ExePair $ExeDir
Copy-Item $pair[0] (Join-Path $stage 'BIGBIG.exe')
Copy-Item $pair[1] (Join-Path $stage 'bin\BigBig.exe')
if ($describe) { "$version ($describe)" | Set-Content -Encoding ascii (Join-Path $stage 'VERSION') }
else { $version | Set-Content -Encoding ascii (Join-Path $stage 'VERSION') }
$version | Set-Content -Encoding ascii (Join-Path $stage 'BIGBIG_VERSION')
foreach ($doc in @('LICENSE', 'NOTICE', 'README.md', 'README.en.md', 'README.pt-BR.md', 'CHANGELOG.md', 'CHANGELOG.en.md')) {
    Copy-Item (Join-Path $RepoDir $doc) (Join-Path $stage $doc)
}
$leia = @(
    "BIGBIG $version - Projeto de BigNubinho",
    'Fork do Clancy (creditos em NOTICE, GPL-3.0). Sem arquivos do jogo.',
    'Abra BIGBIG.exe, aponte para sua copia do jogo e jogue.',
    'Atualizacoes: botao Atualizacoes ao lado do idioma (github.com/bignubinho/BigBig).',
    'Apoie: https://livepix.gg/bignubinho'
)
if ($Note) { $leia += $Note }
$leia | Set-Content -Encoding utf8 (Join-Path $stage 'LEIA-ME.txt')

Test-Staging $stage

$zip = Join-Path $OutDir ("BIGBIG-" + $version + '.zip')
if ((Test-Path $zip) -and -not $Force) { throw "$zip already exists; -Force replaces it" }
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path "$stage\*" -DestinationPath $zip
$entries = Test-Zip $zip
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
$again = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
if ($hash -ne $again) { throw 'zip changed while hashing it' }
"$hash  $(Split-Path -Leaf $zip)" | Set-Content -Encoding ascii "$zip.sha256"
Write-Output "packaged: $zip ($($entries.Count) whitelist entries)"
Write-Output "zip_sha256=$hash"
