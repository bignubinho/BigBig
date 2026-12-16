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
# -ExeDir holds the two built executables, either under their internal
# build names (bigbig-launcher.exe + bigbig-game.exe, as Cargo makes them
# in target\release) or already staged (BIGBIG.exe + bin\BigBig.exe);
# staging renames the internal names to the packaged ones. A missing exe,
# a swapped pair (PE subsystem: launcher GUI=2, game console=3), two
# identical exes, or an exe older than the repo HEAD (a stale residual;
# -AllowStaleExe overrides explicitly) all refuse. Docs and version come
# from the repo (BIGBIG_VERSION + git describe, no version typed by hand).
# The zip and its .sha256 are a pair: built and verified under temporary
# names, moved into -OutDir together, and -VerifyOnly checks the pair
# (-AllowUnpaired verifies a lone zip). Deploying (copying into the
# install folder) stays a separate step, game closed, with a backup.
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
    [switch]$Force,
    [switch]$AllowStaleExe,
    [switch]$AllowUnpaired,
    [switch]$AllowDirty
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

# The PE subsystem of an exe (2 = GUI launcher, 3 = console game), or a
# throw where the file is not a PE at all. This is the identity check a
# name cannot give on NTFS, where BIGBIG.exe and BigBig.exe collide.
function Get-PeSubsystem([string]$path) {
    $bytes = [IO.File]::ReadAllBytes($path)
    if ($bytes.Length -lt 256 -or $bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
        throw "not a PE executable: $path"
    }
    $pe = [BitConverter]::ToInt32($bytes, 0x3C)
    if ($pe -lt 0 -or $pe + 24 + 70 -gt $bytes.Length -or
        $bytes[$pe] -ne 0x50 -or $bytes[$pe + 1] -ne 0x45) {
        throw "not a PE executable (no PE header): $path"
    }
    return [BitConverter]::ToUInt16($bytes, $pe + 24 + 68)
}

function Assert-ExeIdentity([string]$launcher, [string]$game) {
    $subLauncher = Get-PeSubsystem $launcher
    $subGame = Get-PeSubsystem $game
    if ($subLauncher -ne 2) { throw "launcher exe has PE subsystem $subLauncher, want 2 (GUI): $launcher" }
    if ($subGame -ne 3) { throw "game exe has PE subsystem $subGame, want 3 (console): $game" }
    $hLauncher = (Get-FileHash $launcher -Algorithm SHA256).Hash
    $hGame = (Get-FileHash $game -Algorithm SHA256).Hash
    if ($hLauncher -eq $hGame) {
        throw "launcher and game exes are identical (NTFS name collision?): $hLauncher"
    }
}

# The two source exes in -ExeDir: internal build names first, then an
# already-staged pair. A flat BigBig.exe counts as the game only beside
# bigbig-launcher.exe (beside BIGBIG.exe it would be the same NTFS file).
function Resolve-ExeSources([string]$exeDir) {
    if (-not (Test-Path -LiteralPath $exeDir -PathType Container)) {
        throw "ExeDir is not a folder: $exeDir"
    }
    $launcherCandidates = @('bigbig-launcher.exe', 'BIGBIG.exe')
    $launcher = $null
    foreach ($name in $launcherCandidates) {
        $candidate = Join-Path $exeDir $name
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $launcher = $candidate; break }
    }
    $gameCandidates = @('bigbig-game.exe', 'bin\BigBig.exe')
    if ($launcher -and (Split-Path -Leaf $launcher) -eq 'bigbig-launcher.exe') {
        $gameCandidates += 'BigBig.exe'
    }
    $game = $null
    foreach ($name in $gameCandidates) {
        $candidate = Join-Path $exeDir $name
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $game = $candidate; break }
    }
    if (-not $launcher -or -not $game) {
        throw "missing executable(s) in ${exeDir}: launcher=$launcher game=$game (looked for $($launcherCandidates -join ', ') and $($gameCandidates -join ', '))"
    }
    if ([IO.Path]::GetFullPath($launcher) -ieq [IO.Path]::GetFullPath($game)) {
        throw "launcher and game resolve to the same file: $launcher"
    }
    Assert-ExeIdentity $launcher $game
    return @{ Launcher = $launcher; Game = $game }
}

# An exe older than the repo HEAD is a stale residual of an earlier build,
# not this version: refuse unless -AllowStaleExe says otherwise out loud.
function Assert-ExeFresh([string[]]$paths, [string]$repoDir, [bool]$allowStale) {
    $headTime = $null
    try {
        $raw = (git -C $repoDir log -1 --format=%ct 2>$null)
        if ($raw) { $headTime = [long]($raw.Trim()) }
    } catch { $headTime = $null }
    if (-not $headTime) {
        Write-Warning "could not read HEAD time in $repoDir; exe freshness not checked"
        return
    }
    foreach ($path in $paths) {
        $mtime = [DateTimeOffset]::new((Get-Item -LiteralPath $path).LastWriteTimeUtc).ToUnixTimeSeconds()
        if ($mtime -lt $headTime) {
            $msg = "stale executable (older than repo HEAD): $path"
            if ($allowStale) { Write-Warning "$msg (-AllowStaleExe given)" } else { throw "$msg; rebuild, or pass -AllowStaleExe explicitly" }
        }
    }
}

# A zip and its .sha256 as a pair: the sidecar exists, names this zip and
# matches its hash. A lone zip only passes with -AllowUnpaired.
function Test-ZipPair([string]$zip, [bool]$allowUnpaired) {
    $sidecar = "$zip.sha256"
    if (-not (Test-Path -LiteralPath $sidecar -PathType Leaf)) {
        if ($allowUnpaired) { Write-Warning "no $sidecar (-AllowUnpaired given)"; return }
        throw "zip without its .sha256 pair: $sidecar (or pass -AllowUnpaired)"
    }
    $parts = ((Get-Content -LiteralPath $sidecar -Raw).Trim() -split '\s+')
    $want = $parts[0].ToLower()
    if ($parts.Count -gt 1 -and $parts[1] -ne (Split-Path -Leaf $zip)) {
        throw ".sha256 names $($parts[1]), not $(Split-Path -Leaf $zip): the pair is mismatched"
    }
    $got = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $want) { throw "zip hash $got does not match its .sha256 $want" }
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
    Assert-ExeIdentity (Join-Path $stage 'BIGBIG.exe') (Join-Path $stage 'bin\BigBig.exe')
}

# The version a package may be named for: V<major>.<minor>[.<patch>],
# nothing else -- it becomes folder and zip names, so a stray token in
# BIGBIG_VERSION must refuse here, not build a path out of it.
function Assert-VersionFormat([string]$version) {
    if ($version -notmatch '^V\d+\.\d+(\.\d+)?$') {
        throw "BIGBIG_VERSION '$version' is not V<major>.<minor>[.<patch>]; refusing to package"
    }
}

# A dirty tree packages code no commit names, and the VERSION then
# lies about what is inside: refuse unless -AllowDirty says so out
# loud (the same shape as -AllowStaleExe). Untracked files count:
# they are exactly what a hand-assembled staging used to ship.
function Assert-CleanTree([string]$repoDir, [bool]$allowDirty) {
    $dirty = @(git -C $repoDir status --porcelain 2>$null)
    if ($LASTEXITCODE -ne 0) {
        throw "could not read git status in $repoDir; refusing to package an unverified tree"
    }
    if ($dirty.Count -gt 0) {
        $msg = "working tree is dirty in ${repoDir}: $($dirty -join '; ')"
        if ($allowDirty) { Write-Warning "$msg (-AllowDirty given)" }
        else { throw "$msg; commit or stash first, or pass -AllowDirty explicitly" }
    }
}

# A zip holds exactly the whitelist (folder entries aside), non-empty,
# with no entry twice -- not even as a case variant: on NTFS
# BIGBIG.exe and bigbig.exe are one file, and the second extracted
# would silently replace the first.
function Test-Zip([string]$zip) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $zip).Path)
    try {
        $found = @()
        $seen = @{}
        foreach ($entry in $archive.Entries) {
            $rel = $entry.FullName -replace '\\', '/'
            if ($rel.EndsWith('/')) { continue }
            $key = $rel.ToLowerInvariant()
            if ($seen.ContainsKey($key)) {
                throw "duplicate entry in zip (case-insensitive): $rel"
            }
            $seen[$key] = $true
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

# A minimal PE with the given subsystem, for the self-test's fake exes.
function New-FakeExe([string]$path, [int]$subsystem, [string]$tag) {
    $bytes = [byte[]]::new(512)
    $bytes[0] = 0x4D; $bytes[1] = 0x5A
    [BitConverter]::GetBytes(128).CopyTo($bytes, 0x3C)
    $bytes[128] = 0x50; $bytes[129] = 0x45
    [BitConverter]::GetBytes([uint16]0x20B).CopyTo($bytes, 128 + 24)
    [BitConverter]::GetBytes([uint16]$subsystem).CopyTo($bytes, 128 + 24 + 68)
    $tagBytes = [Text.Encoding]::ASCII.GetBytes($tag)
    $tagBytes.CopyTo($bytes, 300)
    [IO.File]::WriteAllBytes($path, $bytes)
}

function Invoke-SelfTest {
    $root = Join-Path ([IO.Path]::GetTempPath()) ("bigbig-package-test-" + [guid]::NewGuid().ToString('N'))
    try {
        $stage = Join-Path $root 'stage'
        New-Item -ItemType Directory -Force (Join-Path $stage 'bin') | Out-Null
        foreach ($entry in $script:Whitelist) {
            $path = Join-Path $stage ($entry -replace '/', '\')
            if ($entry -eq 'BIGBIG.exe') { New-FakeExe $path 2 'launcher' }
            elseif ($entry -eq 'bin/BigBig.exe') { New-FakeExe $path 3 'game' }
            else { Set-Content -Encoding ascii $path "fake $entry" }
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
        New-FakeExe (Join-Path $stage 'bin\BigBig.exe') 3 'game'
        Write-Output 'selftest: binary collision refused'

        # Swapped pair: the game where the launcher belongs (and back).
        New-FakeExe (Join-Path $stage 'BIGBIG.exe') 3 'game-as-launcher'
        $refused = $false
        try { Test-Staging $stage } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: swapped exes were not refused' }
        New-FakeExe (Join-Path $stage 'BIGBIG.exe') 2 'launcher'
        Write-Output 'selftest: swapped exes refused by PE subsystem'

        # Internal build names resolve and rename; a missing exe refuses.
        $build = Join-Path $root 'release'
        New-Item -ItemType Directory -Force $build | Out-Null
        New-FakeExe (Join-Path $build 'bigbig-launcher.exe') 2 'launcher'
        $refused = $false
        try { [void](Resolve-ExeSources $build) } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: missing game exe was not refused' }
        New-FakeExe (Join-Path $build 'bigbig-game.exe') 3 'game'
        $sources = Resolve-ExeSources $build
        if ((Split-Path -Leaf $sources.Launcher) -ne 'bigbig-launcher.exe' -or
            (Split-Path -Leaf $sources.Game) -ne 'bigbig-game.exe') {
            throw 'selftest: internal build names did not resolve'
        }
        Write-Output 'selftest: internal names resolve, missing exe refused'

        # A stale exe (older than HEAD) refuses; -AllowStaleExe is explicit.
        (Get-Item (Join-Path $build 'bigbig-game.exe')).LastWriteTimeUtc = [DateTime]::UtcNow.AddDays(-30)
        $refused = $false
        try { Assert-ExeFresh @($sources.Game) $RepoDir $false } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: stale exe was not refused' }
        Assert-ExeFresh @($sources.Game) $RepoDir $true
        Write-Output 'selftest: stale exe refused, explicit override allowed'

        # Zip + sha256 are a pair: missing or mismatched sidecar refuses.
        $refused = $false
        try { Test-ZipPair $zip $false } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: unpaired zip was not refused' }
        $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
        "$hash  $(Split-Path -Leaf $zip)" | Set-Content -Encoding ascii "$zip.sha256"
        Test-ZipPair $zip $false
        "$('0' * 64)  $(Split-Path -Leaf $zip)" | Set-Content -Encoding ascii "$zip.sha256"
        $refused = $false
        try { Test-ZipPair $zip $false } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: mismatched sha256 was not refused' }
        Write-Output 'selftest: zip+sha256 pair enforced'

        # A duplicate entry, and a case variant of one, refuse: the
        # set comparison alone passed both before.
        foreach ($dupeName in @('BIGBIG.exe', 'bigbig.exe')) {
            $dupeZip = Join-Path $root ("dupe-" + $dupeName + '.zip')
            $fs = [IO.File]::Create($dupeZip)
            $zipOut = [IO.Compression.ZipArchive]::new($fs, [IO.Compression.ZipArchiveMode]::Create)
            try {
                foreach ($entry in $script:Whitelist) {
                    $e = $zipOut.CreateEntry($entry)
                    $w = [IO.StreamWriter]::new($e.Open()); $w.Write("fake $entry"); $w.Dispose()
                }
                $e = $zipOut.CreateEntry($dupeName)
                $w = [IO.StreamWriter]::new($e.Open()); $w.Write('dupe'); $w.Dispose()
            } finally { $zipOut.Dispose(); $fs.Dispose() }
            $refused = $false
            try { [void](Test-Zip $dupeZip) } catch { $refused = $true }
            if (-not $refused) { throw "selftest: zip with duplicate $dupeName was not refused" }
        }
        Write-Output 'selftest: duplicate and case-variant zip entries refused'

        # The version format: only V<major>.<minor>[.<patch>] packages.
        Assert-VersionFormat 'V3.18'
        Assert-VersionFormat 'V3.18.1'
        foreach ($badVersion in @('', '3.18', 'V3', 'V3.18-x', '../V3.18', 'V3.18;rm')) {
            $refused = $false
            try { Assert-VersionFormat $badVersion } catch { $refused = $true }
            if (-not $refused) { throw "selftest: version '$badVersion' was not refused" }
        }
        Write-Output 'selftest: version format enforced'

        # A dirty tree refuses; -AllowDirty is explicit. A scratch repo
        # of our own: the real tree is never dirtied for a test.
        $scratchRepo = Join-Path $root 'repo'
        New-Item -ItemType Directory -Force $scratchRepo | Out-Null
        git -C $scratchRepo init -q
        Set-Content -Encoding ascii (Join-Path $scratchRepo 'untracked.txt') 'x'
        $refused = $false
        try { Assert-CleanTree $scratchRepo $false } catch { $refused = $true }
        if (-not $refused) { throw 'selftest: dirty tree was not refused' }
        Assert-CleanTree $scratchRepo $true
        Remove-Item (Join-Path $scratchRepo 'untracked.txt') -Force
        Assert-CleanTree $scratchRepo $false
        Write-Output 'selftest: dirty tree refused, explicit override allowed'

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
    Test-ZipPair $VerifyOnly ([bool]$AllowUnpaired)
    Write-Output "verify: $VerifyOnly holds exactly the $($entries.Count) whitelist entries and its sha256 pair matches"
    $entries | ForEach-Object { Write-Output "  $_" }
    exit 0
}

if (-not $ExeDir) { throw 'give -ExeDir (bigbig-launcher.exe + bigbig-game.exe, or BIGBIG.exe + bin\BigBig.exe), -VerifyOnly <zip>, or -SelfTest' }
if (-not $OutDir) { $OutDir = Join-Path $RepoDir 'target' }

$version = (Get-Content (Join-Path $RepoDir 'BIGBIG_VERSION') -Raw).Trim().Split()[0]
if (-not $version) { throw 'BIGBIG_VERSION is empty' }
Assert-VersionFormat $version
Assert-CleanTree $RepoDir ([bool]$AllowDirty)
$describe = ''
try { $describe = (git -C $RepoDir describe --tags --long --dirty 2>$null).Trim() } catch { $describe = '' }

$stage = Join-Path $OutDir ("release-" + $version)
if (Test-Path $stage) {
    # Only ever recreate our own staging name under the output folder.
    if ((Split-Path -Leaf $stage) -notlike 'release-*') { throw "refusing to clear $stage" }
    Remove-Item $stage -Recurse -Force
}
$sources = Resolve-ExeSources $ExeDir
Assert-ExeFresh @($sources.Launcher, $sources.Game) $RepoDir ([bool]$AllowStaleExe)
Write-Output "launcher exe: $($sources.Launcher)"
Write-Output "game exe: $($sources.Game)"
New-Item -ItemType Directory -Force (Join-Path $stage 'bin') | Out-Null
Copy-Item -LiteralPath $sources.Launcher (Join-Path $stage 'BIGBIG.exe')
Copy-Item -LiteralPath $sources.Game (Join-Path $stage 'bin\BigBig.exe')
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
# Build and verify the pair under temporary names first: a failure here
# leaves any previous zip+sha256 pair untouched, never a mismatched one.
$tmpZip = Join-Path $OutDir (".BIGBIG-" + $version + '-' + [guid]::NewGuid().ToString('N') + '.zip')
try {
    Compress-Archive -Path "$stage\*" -DestinationPath $tmpZip
    $entries = Test-Zip $tmpZip
    $hash = (Get-FileHash $tmpZip -Algorithm SHA256).Hash.ToLower()
    "$hash  $(Split-Path -Leaf $zip)" | Set-Content -Encoding ascii "$tmpZip.sha256"
    # The sidecar names the final zip; check the hash against the temp file.
    $sidecarHash = (((Get-Content -LiteralPath "$tmpZip.sha256" -Raw).Trim() -split '\s+')[0]).ToLower()
    if ($sidecarHash -ne $hash) { throw 'temporary zip+sha256 pair does not match' }
    Move-Item -LiteralPath $tmpZip -Destination $zip -Force
    Move-Item -LiteralPath "$tmpZip.sha256" -Destination "$zip.sha256" -Force
} finally {
    Remove-Item -LiteralPath $tmpZip, "$tmpZip.sha256" -Force -ErrorAction SilentlyContinue
}
Test-ZipPair $zip $false
Write-Output "packaged: $zip ($($entries.Count) whitelist entries) + $zip.sha256"
Write-Output "zip_sha256=$hash"
