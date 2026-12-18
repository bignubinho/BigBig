//! BIGBIG's own update: the launcher checks the public Releases of the BIGBIG
//! repository (`bignubinho/BigBig`) on open and from the header button, and
//! installs a newer release in place. It never points at the upstream Clancy
//! repository: credit there is a read-only link, nothing is downloaded from it.
//!
//! An install downloads the release zip and its `.sha256`, verifies the hash
//! before changing anything, extracts to a temporary folder inside this one,
//! backs the current executables up as `.old`, swaps `BIGBIG.exe` and
//! `bin\BigBig.exe` (plus `VERSION`/`BIGBIG_VERSION`/`LICENSE`/`NOTICE` when
//! the zip carries them) and rolls back from the backup on any failure.
//! `launcher.ini`, `data\` and `cache\` are never touched by an install.
//!
//! V3.22 (the Victory/Bogdy launcher ideas, reimplemented in our own
//! code): a catalog of the published releases with each zip's SHA-256
//! shown before any click, and a one-click rollback to the previous
//! version. Before an install swaps anything, the version being
//! replaced -- its executables and the profile choices then in force --
//! is kept whole in `backups\previous-version\` with a manifest of
//! hashes; the rollback verifies that manifest, swaps the two versions
//! (so rolling back is itself reversible) and restores the profile
//! choices that version ran with. The shader cache and the saves are
//! never touched by either direction, and nothing here ever installs
//! without the player's click after a question.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::paths::{self, Root};

/// The latest-release endpoint of that repository (public, no token).
pub const UPDATE_API: &str = "https://api.github.com/repos/bignubinho/BigBig/releases/latest";
/// The catalog endpoint: the newest published releases, for the
/// versions list. Same repository, same pinning as the install.
pub const CATALOG_API: &str = "https://api.github.com/repos/bignubinho/BigBig/releases?per_page=10";
/// The releases page, for a human.
pub const UPDATE_PAGE: &str = "https://github.com/bignubinho/BigBig/releases";
/// Where a release asset is downloaded from: this repository's releases,
/// the tag's own folder, a plain file name. Anything else is not installed,
/// whatever the JSON says (the `.sha256` beside it would come from the same
/// place, so it cannot vouch for the origin). The redirect WinHTTP then
/// follows to GitHub's CDN (`objects.githubusercontent.com`) is GitHub's
/// own; the pinning is of the address asked for.
const RELEASE_DOWNLOAD: &str = "https://github.com/bignubinho/BigBig/releases/download/";

/// Whether `url` is an asset of release `tag` of this repository.
fn pinned_asset(url: &str, tag: &str) -> bool {
    let Some(rest) = url.strip_prefix(RELEASE_DOWNLOAD) else { return false };
    let Some((url_tag, name)) = rest.split_once('/') else { return false };
    url_tag == tag && !name.is_empty() && !name.contains(['/', '\\', '?', '#', '%'])
}

/// A published BIGBIG release, as the update needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub page: String,
    pub zip: Option<String>,
    pub sha256: Option<String>,
    /// The zip's SHA-256 as its `.sha256` asset states it, where the
    /// catalog fetched it: shown in the versions list, and the install
    /// verifies the download against the asset again regardless.
    pub hash: Option<String>,
}

/// `V2.13`, `v2.13.1` or `2.13` as comparable numbers; `None` for anything
/// else. A pre-release sorts before its release, and among pre-releases
/// by kind and number (`V2.24-beta1` < `V2.24-beta2` < `V2.24`): the
/// fourth number is the kind's rank (alpha/dev 0, beta 1, rc 2, the
/// release itself 3), the fifth its number. A fourth number or a word
/// in the core is not a version at all.
pub fn version_of(s: &str) -> Option<(u32, u32, u32, u8, u32)> {
    let s = s.trim();
    let s = s.strip_prefix(['V', 'v']).unwrap_or(s);
    let (core, pre) = match s.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, Some(pre)),
        Some(_) => return None,
        None => (s, None),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let (rank, number) = match pre {
        None => (3, 0),
        Some(pre) => pre_release(pre)?,
    };
    Some((major, minor, patch, rank, number))
}

/// A pre-release's (rank, number): `beta1`, `beta.2` and `rc-1` alike.
/// Build metadata (`+...`) does not order. Anything with characters a
/// pre-release cannot have is no version at all.
fn pre_release(pre: &str) -> Option<(u8, u32)> {
    let pre = pre.split('+').next().unwrap_or(pre).to_ascii_lowercase();
    let mut ids = pre.split(['.', '-']);
    let first = ids.next()?;
    let word_len = first.find(|c: char| c.is_ascii_digit()).unwrap_or(first.len());
    let (word, digits) = first.split_at(word_len);
    if word.is_empty() || !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let rank = match word {
        "alpha" | "a" | "dev" | "nightly" | "snapshot" => 0,
        "beta" | "b" => 1,
        "rc" | "pre" | "preview" => 2,
        // Another word (`hotfix`, `test`): a pre-release still, ranked
        // with the betas rather than refused or taken as the release.
        _ => 1,
    };
    // The number: the first identifier's digits (`beta2`), else the
    // next identifier whole (`beta.2`), else 0 (`beta` before `beta1`).
    let mut number = if digits.is_empty() { None } else { Some(digits.parse().ok()?) };
    for id in ids {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        if number.is_none() {
            number = Some(id.parse().ok()?);
        }
    }
    Some((rank, number.unwrap_or(0)))
}

/// Whether `tag` is a newer BIGBIG than `current` (the display version).
pub fn newer(tag: &str, current: &str) -> bool {
    match (version_of(tag), version_of(current)) {
        (Some(t), Some(c)) => t > c,
        _ => false,
    }
}

/// The string value of `"key": "..."` in a JSON text, unescaped; the first one.
fn json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let at = json.find(&needle)? + needle.len();
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '/' => out.push('/'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                // A `\uXXXX` escape: the character it names. A surrogate
                // half (or bad hex) is no character: the value is refused
                // whole rather than read as something else (asset
                // addresses are ASCII, so nothing real is lost).
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        Some(c) => out.push(c),
                        None => return None,
                    }
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

/// The `assets` array of a release's JSON, brackets and all: the one
/// place asset addresses are read from. The release body is text a
/// human wrote and can quote a `browser_download_url` (a planted one
/// included); scoped to the array, it collects nothing. `None` where
/// there is no array (`"assets": null`, or no such key).
fn assets_array(json: &str) -> Option<&str> {
    let mut rest = json;
    loop {
        let at = rest.find("\"assets\"")?;
        let before = &rest[..at];
        // A key, not the word inside a string (the body): there its
        // quotes are escaped, and a real key follows `{` or `,`.
        let is_key = !before.ends_with('\\') && before.trim_end().ends_with(['{', ',']);
        let after = rest[at + "\"assets\"".len()..].trim_start();
        if is_key && let Some(after) = after.strip_prefix(':') {
            let after = after.trim_start();
            // The real key with no array after it: no assets, and no
            // later look-alike in the body is taken instead.
            return after.starts_with('[').then(|| array_span(after)).flatten();
        }
        rest = &rest[at + "\"assets\"".len()..];
    }
}

/// `s` up to the `]` that closes its first `[`, strings (and their
/// escapes and brackets) passed over whole.
fn array_span(s: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '[' | '{' => depth += 1,
            ']' | '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&s[..i + c.len_utf8()]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Every `browser_download_url` of a release's `assets` array, in order.
fn asset_urls(json: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let Some(mut rest) = assets_array(json) else { return urls };
    while let Some(at) = rest.find("\"browser_download_url\"") {
        // Inside a string value of the array its quotes are escaped:
        // that is a name quoting the key, not an asset's address.
        if at > 0 && rest.as_bytes()[at - 1] == b'\\' {
            rest = &rest[at + "\"browser_download_url\"".len()..];
            continue;
        }
        rest = &rest[at..];
        match json_string(rest, "browser_download_url") {
            Some(url) => {
                urls.push(url);
                rest = &rest["\"browser_download_url\"".len()..];
            }
            None => break,
        }
    }
    urls
}

/// A release from the GitHub API's JSON.
pub fn parse_release(json: &str) -> Result<Release> {
    let tag = json_string(json, "tag_name").context("the release has no tag_name")?;
    // The page is shown and opened, never downloaded from; still, only this
    // repository's own release page is taken from the JSON.
    let page = json_string(json, "html_url")
        .filter(|p| p.starts_with(&format!("{UPDATE_PAGE}/tag/")))
        .unwrap_or_else(|| UPDATE_PAGE.to_owned());
    // Only this tag's assets of this repository ([`pinned_asset`]): a
    // planted or renamed asset elsewhere is not an update.
    let urls: Vec<String> = asset_urls(json).into_iter().filter(|u| pinned_asset(u, &tag)).collect();
    // The BIGBIG zip, not just the first zip a release may carry; and its
    // own checksum (`<zip>.sha256`), never another asset's. The exact
    // standard name `BIGBIG-<tag>.zip` wins first, so a separately
    // marked build asset (V4.36: `BIGBIG-<tag>-x86-64-v3.zip`, AVX2)
    // is never picked as the compatible update, whatever the order.
    let zips: Vec<&String> = urls.iter().filter(|u| u.to_ascii_lowercase().ends_with(".zip")).collect();
    let exact = format!("bigbig-{}.zip", tag.to_ascii_lowercase());
    let zip = zips
        .iter()
        .find(|u| {
            u.rsplit('/').next().is_some_and(|name| name.to_ascii_lowercase() == exact)
        })
        .or_else(|| {
            zips.iter().find(|u| {
                u.rsplit('/').next().is_some_and(|name| {
                    let name = name.to_ascii_lowercase();
                    name.starts_with("bigbig") && name.contains(&tag.trim_start_matches(['V', 'v']).to_ascii_lowercase())
                })
            })
        })
        .map(|u| (*u).clone());
    // Fail closed: no BIGBIG zip for this tag, or no checksum of its own,
    // is no installable update -- never the first zip or checksum a
    // release happens to carry.
    let sha256 = zip
        .as_ref()
        .and_then(|z| urls.iter().find(|u| u.eq_ignore_ascii_case(&format!("{z}.sha256"))).cloned());
    Ok(Release { tag, page, zip, sha256, hash: None })
}

/// The latest BIGBIG release, when it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>> {
    let json = clancy_net::text(UPDATE_API).context("checking for BIGBIG updates")?;
    let release = parse_release(&json)?;
    Ok(newer(&release.tag, current).then_some(release))
}

/// The top-level objects of a JSON array text, each whole (strings and
/// their escapes passed over), for the catalog's list of releases.
fn array_objects(json: &str) -> Vec<&str> {
    let Some(start) = json.find('[') else { return Vec::new() };
    let mut out = Vec::new();
    let mut rest = &json[start + 1..];
    loop {
        let Some(at) = rest.find('{') else { break };
        let span = &rest[at..];
        // `array_span` closes a bracketed span; an object is the same
        // walk from its `{`.
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        let mut end = None;
        for (i, c) in span.char_indices() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_string = false;
                }
                continue;
            }
            match c {
                '"' => in_string = true,
                '{' | '[' => depth += 1,
                '}' | ']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = Some(i + c.len_utf8());
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        out.push(&span[..end]);
        rest = &span[end..];
    }
    out
}

/// The catalog from the releases list's JSON: every release that names
/// a version, newest first, a tag once. A release without its BIGBIG
/// zip or checksum stays listed (its page can be opened) but carries
/// no install, exactly as [`parse_release`] leaves it.
pub fn parse_catalog(json: &str) -> Vec<Release> {
    let mut out: Vec<Release> = Vec::new();
    for object in array_objects(json) {
        let Ok(release) = parse_release(object) else { continue };
        if version_of(&release.tag).is_none() || out.iter().any(|r| r.tag == release.tag) {
            continue;
        }
        out.push(release);
    }
    out.sort_by_key(|r| std::cmp::Reverse(version_of(&r.tag)));
    out
}

/// The published releases with each zip's stated SHA-256 fetched, for
/// the versions list. Reading only: nothing is downloaded but the
/// checksum texts, and installing stays a separate click.
pub fn catalog() -> Result<Vec<Release>> {
    let json = clancy_net::text(CATALOG_API).context("listing BIGBIG releases")?;
    let mut releases = parse_catalog(&json);
    for release in &mut releases {
        if let Some(sha_url) = &release.sha256
            && pinned_asset(sha_url, &release.tag)
            && let Ok(text) = clancy_net::text(sha_url)
        {
            let hash = text.split_whitespace().next().unwrap_or_default();
            if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                release.hash = Some(hash.to_ascii_lowercase());
            }
        }
    }
    Ok(releases)
}

fn old_of(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// `src` over `dst`, the old `dst` kept as `dst.old` for the rollback.
fn swap(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let old = old_of(dst);
    let _ = std::fs::remove_file(&old);
    if dst.is_file() {
        std::fs::rename(dst, &old).with_context(|| format!("backing up {}", dst.display()))?;
    }
    if let Err(e) = std::fs::copy(src, dst) {
        // Never leave dst missing: put the backup back before failing.
        rollback_file(dst);
        return Err(e).with_context(|| format!("installing {}", dst.display()));
    }
    Ok(())
}

fn rollback_file(dst: &Path) {
    let old = old_of(dst);
    if old.is_file() {
        let _ = std::fs::remove_file(dst);
        let _ = std::fs::rename(&old, dst);
    } else {
        // There was no `dst` before the swap (a file the zip brought new,
        // or a copy that failed partway): restoring it is it not being
        // there, not leaving the new file in a mixed install. Only ever
        // called for a `dst` already swapped or whose copy failed, and a
        // `dst` that is a folder makes `remove_file` fail harmlessly.
        let _ = std::fs::remove_file(dst);
    }
}

/// Where the extracted zip keeps the launcher: its root, or one folder down.
fn extracted_root(dir: &Path) -> Option<PathBuf> {
    if dir.join(paths::LAUNCHER_EXE).is_file() {
        return Some(dir.to_path_buf());
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.is_dir() && p.join(paths::LAUNCHER_EXE).is_file())
}


/// The files an install swaps, relative to the install folder: the
/// rollback bundle keeps exactly these, no more (the cache, the saves
/// and the settings files of the title are never versioned here).
const SWAPPED: [&str; 6] = [
    paths::LAUNCHER_EXE,
    "bin\\BigBig.exe",
    "VERSION",
    "BIGBIG_VERSION",
    "LICENSE",
    "NOTICE",
];

/// Where the previous version is kept whole, beside the saves' backups.
pub fn previous_dir(root: &Root) -> PathBuf {
    root.dir.join("backups").join("previous-version")
}

/// The previous version a rollback would restore, as its manifest says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Previous {
    pub version: String,
}

fn manifest_of(dir: &Path) -> Option<Vec<(String, String)>> {
    let text = std::fs::read_to_string(dir.join("manifest.ini")).ok()?;
    Some(
        text.lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .collect(),
    )
}

/// The kept previous version, where a bundle with a manifest is there.
pub fn previous(root: &Root) -> Option<Previous> {
    let manifest = manifest_of(&previous_dir(root))?;
    let version = manifest.iter().find(|(k, _)| k == "version").map(|(_, v)| v.clone())?;
    (!version.is_empty()).then_some(Previous { version })
}

/// The version label of the install as it is on disk (its VERSION
/// file's first token), for a bundle kept in the same session as the
/// install that replaced it, where the window's display version is
/// still the old one.
fn version_label(root: &Root) -> String {
    for name in ["BIGBIG_VERSION", "VERSION"] {
        if let Ok(text) = std::fs::read_to_string(root.dir.join(name))
            && let Some(token) = text.split_whitespace().next()
            && version_of(token).is_some()
        {
            return token.to_owned();
        }
    }
    root.display_version.clone()
}

/// The install as it is now -- the swapped files and the profile
/// choices in force -- kept whole in `into` (a fresh folder), with a
/// manifest of SHA-256 hashes. A file that is not there is recorded
/// absent, so a rollback removes what the newer version brought.
fn snapshot_previous(root: &Root, version: &str, into: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(into);
    std::fs::create_dir_all(into.join("files")).with_context(|| format!("creating {}", into.display()))?;
    let mut manifest = format!("version = {version}\r\n");
    for rel in SWAPPED {
        let src = root.dir.join(rel);
        if src.is_file() {
            let dst = into.join("files").join(rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&src, &dst).with_context(|| format!("keeping {}", src.display()))?;
            let hash = clancy_net::sha256_file(&dst)?;
            manifest.push_str(&format!("file.{} = {hash}\r\n", rel.replace('\\', "/")));
        } else {
            manifest.push_str(&format!("file.{} = absent\r\n", rel.replace('\\', "/")));
        }
    }
    // The profile choices this version ran with (and the chip's name):
    // a rollback restores binary and profile together, never a new
    // binary over a degraded profile or the other way round.
    let settings = crate::settings::Settings::load(&root.ini());
    let mut profile = String::new();
    for key in crate::settings::PROFILE_KEYS {
        profile.push_str(&format!("{key} = {}\r\n", settings.get(key)));
    }
    profile.push_str(&format!("profile = {}\r\n", settings.get("profile")));
    std::fs::write(into.join("profile.ini"), profile)?;
    std::fs::write(into.join("manifest.ini"), manifest)?;
    Ok(())
}

/// A bundle checked against its manifest: every kept file present with
/// its hash, every absent one absent. A bundle that fails is refused
/// whole -- a half-restored version is worse than staying put.
fn verify_bundle(dir: &Path) -> Result<String> {
    let manifest = manifest_of(dir).context("the previous version has no manifest")?;
    let version = manifest
        .iter()
        .find(|(k, _)| k == "version")
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
        .context("the previous version's manifest names no version")?;
    for rel in SWAPPED {
        let key = format!("file.{}", rel.replace('\\', "/"));
        let want = manifest
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
            .with_context(|| format!("the manifest does not name {rel}"))?;
        let kept = dir.join("files").join(rel);
        if want == "absent" {
            if kept.is_file() {
                bail!("the previous version's bundle holds {rel} its manifest calls absent");
            }
        } else {
            let got = clancy_net::sha256_file(&kept)
                .with_context(|| format!("reading the kept {rel}"))?;
            if !got.eq_ignore_ascii_case(want) {
                bail!("the kept {rel} does not match its SHA-256 (wanted {want}, got {got}); not restored");
            }
        }
    }
    Ok(version)
}

/// The bundle in `dir` put in place over the install, and its profile
/// choices restored into `launcher.ini`. The caller has verified the
/// bundle and kept the current version aside first.
fn restore_bundle(root: &Root, dir: &Path) -> Result<()> {
    for rel in SWAPPED {
        let kept = dir.join("files").join(rel);
        let dst = root.dir.join(rel);
        if kept.is_file() {
            swap(&kept, &dst)?;
            // The `.old` is the version just left, already kept whole
            // as the new previous bundle; leaving it would only be
            // tidied away at the next open, saying nothing.
            let _ = std::fs::remove_file(old_of(&dst));
        } else if dst.is_file() {
            std::fs::remove_file(&dst).with_context(|| format!("removing {}", dst.display()))?;
        }
    }
    let profile = crate::settings::Settings::parse(
        &std::fs::read_to_string(dir.join("profile.ini")).unwrap_or_default(),
    );
    let mut settings = crate::settings::Settings::load(&root.ini());
    for key in crate::settings::PROFILE_KEYS {
        settings.set(key, profile.get(key));
    }
    settings.set("profile", profile.get("profile"));
    settings.save(&root.ini())?;
    Ok(())
}

/// One click back: the kept previous version restored (binaries and
/// profile together, hashes verified first), the version left kept in
/// its place, so the rollback itself can be rolled back. The cache
/// and the saves are not touched. The restored version's name.
fn rollback_files(root: &Root) -> Result<String> {
    let bundle = previous_dir(root);
    let version = verify_bundle(&bundle)?;
    let staging = root.dir.join("backups").join(".rollback-staging");
    snapshot_previous(root, &version_label(root), &staging)
        .context("keeping the current version before rolling back")?;
    if let Err(e) = restore_bundle(root, &bundle) {
        // Put the current version back before failing: a mixed install
        // is the one outcome worse than not rolling back.
        let _ = restore_bundle(root, &staging);
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&bundle);
    std::fs::rename(&staging, &bundle)
        .with_context(|| format!("keeping the version left in {}", bundle.display()))?;
    Ok(version)
}

/// [`rollback_files`] with the game-closed guard an install has: the
/// game's exe is swapped, so it cannot be running.
pub fn rollback(root: &Root) -> Result<String> {
    if let Some(info) = paths::game_running_info() {
        bail!("the game is running {}: close it before rolling back", info.describe());
    }
    rollback_files(root)
}

/// Downloads and installs `release` over this folder; the installed tag.
/// The game must be closed (its exe is swapped); the running launcher's own
/// exe is renamed aside, which Windows allows, and the new one is copied in.
/// `progress` is told each step in plain words.
pub fn apply(root: &Root, release: &Release, progress: &dyn Fn(&str)) -> Result<String> {
    if let Some(info) = paths::game_running_info() {
        bail!("the game is running {}: close it before updating", info.describe());
    }
    let zip_url = release.zip.as_deref().context("the release has no zip to install")?;
    // Defence in depth: `parse_release` already keeps only pinned assets,
    // but an install never downloads from anywhere else.
    if !pinned_asset(zip_url, &release.tag) {
        bail!("the update zip is not a BIGBIG release asset");
    }
    let work = root.dir.join(".bigbig-update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
    let done = (|| -> Result<String> {
        let zip = work.join("bigbig.zip");
        progress("downloading");
        clancy_net::download(zip_url, &zip, |_, _| {}).context("downloading the update")?;
        // SHA-256 is mandatory: a release without its checksum is not
        // installed unverified.
        let sha_url = release.sha256.as_deref().context("the release has no .sha256 to verify")?;
        if !pinned_asset(sha_url, &release.tag) {
            bail!("the update checksum is not a BIGBIG release asset");
        }
        progress("verifying");
        let want = clancy_net::text(sha_url).context("fetching the update checksum")?;
        let want = want.split_whitespace().next().unwrap_or_default();
        let got = clancy_net::sha256_file(&zip)?;
        if want.is_empty() || !want.eq_ignore_ascii_case(&got) {
            bail!("the update zip does not match its SHA-256 (wanted {want}, got {got})");
        }
        progress("extracting");
        let extract = work.join("extract");
        clancy_net::unzip(&zip, &extract, &[]).context("extracting the update")?;
        let from = extracted_root(&extract).context("the update zip holds no BIGBIG.exe")?;
        let game_src = from.join("bin").join("BigBig.exe");
        if !game_src.is_file() {
            bail!("the update zip holds no bin\\BigBig.exe");
        }
        if let Some(info) = paths::game_running_info() {
            bail!("the game started during the download {}: close it before updating", info.describe());
        }
        // The version being replaced, kept whole before anything is
        // swapped: this is the one-click rollback's bundle. Failing to
        // keep it stops the install here, with nothing changed yet.
        let kept = work.join("previous-staging");
        snapshot_previous(root, &version_label(root), &kept)
            .context("keeping the current version for rollback")?;
        progress("installing");
        let mut swapped: Vec<PathBuf> = Vec::new();
        let mut install = |src: &Path, dst: PathBuf| -> Result<()> {
            swap(src, &dst)?;
            swapped.push(dst);
            Ok(())
        };
        let result = (|| -> Result<()> {
            install(&from.join(paths::LAUNCHER_EXE), root.dir.join(paths::LAUNCHER_EXE))?;
            install(&game_src, root.dir.join("bin").join("BigBig.exe"))?;
            for name in ["VERSION", "BIGBIG_VERSION", "LICENSE", "NOTICE"] {
                let src = from.join(name);
                if src.is_file() {
                    install(&src, root.dir.join(name))?;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            for dst in &swapped {
                rollback_file(dst);
            }
            return Err(e);
        }
        // The kept version becomes the rollback bundle. Best effort
        // after a good install: the new version is in place either
        // way, and a bundle that could not be moved is simply absent
        // (the button then does not offer a rollback).
        let bundle = previous_dir(root);
        if let Some(parent) = bundle.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::remove_dir_all(&bundle);
        let _ = std::fs::rename(&kept, &bundle);
        Ok(release.tag.clone())
    })();
    let _ = std::fs::remove_dir_all(&work);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(version_of("V2.13"), Some((2, 13, 0, 3, 0)));
        assert_eq!(version_of("v2.13.1"), Some((2, 13, 1, 3, 0)));
        assert_eq!(version_of("1.8.3"), Some((1, 8, 3, 3, 0)));
        assert_eq!(version_of("latest"), None);
        assert_eq!(version_of("V2.13.1.4"), None);
        assert_eq!(version_of("V2.13junk"), None);
        assert!(newer("V2.19", "V2.19-beta"), "a release beats its pre-release");
        assert!(!newer("V2.19-beta", "V2.19"));
        assert!(newer("V2.19-beta", "V2.18"));
        // Pre-releases order among themselves: beta1 < beta2 < final,
        // in either spelling, and a later beta is an update over an
        // earlier one (the V2.24 line's own case).
        assert!(version_of("V2.24-beta1") < version_of("V2.24-beta2"));
        assert!(version_of("V2.24-beta2") < version_of("V2.24"));
        assert_eq!(version_of("V2.24-beta.2"), version_of("V2.24-beta2"));
        assert!(newer("V2.24-beta2", "V2.24-beta1"));
        assert!(!newer("V2.24-beta1", "V2.24-beta2"));
        assert!(newer("V2.24", "V2.24-beta2"));
        assert!(version_of("V2.24-alpha9") < version_of("V2.24-beta1"));
        assert!(version_of("V2.24-beta9") < version_of("V2.24-rc1"));
        assert!(version_of("V2.24-beta") < version_of("V2.24-beta1"));
        assert_eq!(version_of("V2.24-beta!"), None);
        assert!(newer("V2.13", "V2.12"));
        assert!(newer("V3.0", "V2.99"));
        assert!(!newer("V2.12", "V2.12"));
        assert!(!newer("V2.9", "V2.12"));
        assert!(!newer("junk", "V2.12"));
    }

    #[test]
    fn a_release_json_gives_tag_page_and_assets() {
        let json = r#"{"tag_name":"V2.13","html_url":"https://github.com/bignubinho/BigBig/releases/tag/V2.13","assets":[{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.13/BIGBIG-V2.13.zip"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.13/BIGBIG-V2.13.zip.sha256"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.tag, "V2.13");
        assert!(r.zip.unwrap().ends_with("BIGBIG-V2.13.zip"));
        assert!(r.sha256.unwrap().ends_with(".zip.sha256"));
        assert!(UPDATE_API.contains("bignubinho/BigBig"));
        assert!(!UPDATE_API.contains("ka1qux"));
    }

    #[test]
    fn the_zip_and_its_own_checksum_are_paired() {
        // Another zip first, and its checksum first: the BIGBIG pair wins.
        let json = r#"{"tag_name":"V2.19","assets":[{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.19/other.zip"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.19/other.zip.sha256"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.19/BIGBIG-V2.19.zip"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V2.19/BIGBIG-V2.19.zip.sha256"}]}"#;
        let r = parse_release(json).unwrap();
        assert!(r.zip.unwrap().ends_with("BIGBIG-V2.19.zip"));
        assert!(r.sha256.unwrap().ends_with("BIGBIG-V2.19.zip.sha256"));
    }

    #[test]
    fn the_standard_zip_wins_over_a_marked_v3_asset() {
        // V4.36: the x86-64-v3 build is a separate, clearly marked
        // asset; even listed first it is never the update zip.
        let json = r#"{"tag_name":"V4.36","assets":[{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V4.36/BIGBIG-V4.36-x86-64-v3.zip"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V4.36/BIGBIG-V4.36-x86-64-v3.zip.sha256"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V4.36/BIGBIG-V4.36.zip"},{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/V4.36/BIGBIG-V4.36.zip.sha256"}]}"#;
        let r = parse_release(json).unwrap();
        assert!(r.zip.unwrap().ends_with("/BIGBIG-V4.36.zip"));
        assert!(r.sha256.unwrap().ends_with("/BIGBIG-V4.36.zip.sha256"));
    }

    #[test]
    fn an_unpaired_or_foreign_asset_is_no_update() {
        let rel = |assets: &str| {
            parse_release(&format!(r#"{{"tag_name":"V2.19","assets":[{assets}]}}"#)).unwrap()
        };
        let asset = |url: &str| format!(r#"{{"browser_download_url":"{url}"}}"#);
        let base = "https://github.com/bignubinho/BigBig/releases/download/V2.19";
        // Only another zip and its checksum: not the BIGBIG pair, no fallback.
        let r = rel(&format!("{},{}", asset(&format!("{base}/other.zip")), asset(&format!("{base}/other.zip.sha256"))));
        assert_eq!((r.zip, r.sha256), (None, None));
        // The BIGBIG zip with only another asset's checksum: no checksum.
        let r = rel(&format!("{},{}", asset(&format!("{base}/BIGBIG-V2.19.zip")), asset(&format!("{base}/other.zip.sha256"))));
        assert!(r.zip.is_some() && r.sha256.is_none());
        // The right names from another host, another repository, or
        // another tag's folder: pinned out, however they are named.
        for url in [
            "https://x/BIGBIG-V2.19.zip",
            "https://github.com/other/BigBig/releases/download/V2.19/BIGBIG-V2.19.zip",
            "https://github.com/bignubinho/BigBig/releases/download/V2.18/BIGBIG-V2.19.zip",
            "https://github.com/bignubinho/BigBig/releases/download/V2.19/sub/BIGBIG-V2.19.zip",
            "https://github.com/bignubinho/BigBig/releases/download/V2.19/BIGBIG-V2.19.zip?x=1",
        ] {
            let r = rel(&asset(url));
            assert_eq!((r.zip, r.sha256), (None, None), "{url}");
        }
        // A `\u0026`-escaped address is read as the address it names, and
        // a surrogate escape refuses the value instead of mangling it.
        let json = r#"{"tag_name":"V2.19","html_url":"https://github.com/bignubinho/BigBig/releases/tag/V2.19"}"#;
        assert!(parse_release(json).unwrap().page.ends_with("/tag/V2.19"));
        assert_eq!(json_string(r#"{"k":"a\u0026b"}"#, "k").as_deref(), Some("a&b"));
        assert_eq!(json_string(r#"{"k":"\uD83D\uDE00"}"#, "k"), None);
    }

    #[test]
    fn asset_addresses_come_from_the_assets_array_not_the_body() {
        let base = "https://github.com/bignubinho/BigBig/releases/download/V2.19";
        // The body quotes the BIGBIG pair (before and after the array):
        // only the array's own asset is collected, so no installable
        // pair is made out of body text.
        let fake = format!(
            r#"see \"assets\": [{{\"browser_download_url\": \"{base}/BIGBIG-V2.19.zip\"}}] and \"browser_download_url\": \"{base}/BIGBIG-V2.19.zip\" and \"browser_download_url\": \"{base}/BIGBIG-V2.19.zip.sha256\""#
        );
        let json = format!(
            r#"{{"tag_name":"V2.19","body":"{fake}","assets":[{{"name":"x[1].zip","browser_download_url":"{base}/other.zip"}}],"body2":"{fake}"}}"#
        );
        assert_eq!(asset_urls(&json), vec![format!("{base}/other.zip")]);
        let r = parse_release(&json).unwrap();
        assert_eq!((r.zip, r.sha256), (None, None));
        // No array, or a null one: nothing, whatever the body quotes.
        for json in [
            format!(r#"{{"tag_name":"V2.19","body":"{fake}"}}"#),
            format!(r#"{{"tag_name":"V2.19","assets":null,"body":"{fake}"}}"#),
            format!(r#"{{"tag_name":"V2.19","assets":[],"body":"{fake}"}}"#),
        ] {
            assert!(asset_urls(&json).is_empty(), "{json}");
        }
        // The real pair in the array still wins beside a quoting body.
        let json = format!(
            r#"{{"tag_name":"V2.19","assets":[{{"browser_download_url":"{base}/BIGBIG-V2.19.zip"}},{{"browser_download_url":"{base}/BIGBIG-V2.19.zip.sha256"}}],"body":"{fake}"}}"#
        );
        let r = parse_release(&json).unwrap();
        assert!(r.zip.unwrap().ends_with("BIGBIG-V2.19.zip"));
        assert!(r.sha256.unwrap().ends_with("BIGBIG-V2.19.zip.sha256"));
    }

    #[test]
    fn a_rollback_restores_what_was_there_and_removes_what_was_not() {
        let dir = std::env::temp_dir().join(format!("bigbig-update-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A file that was there: its old contents come back.
        let dst = dir.join("BIGBIG_VERSION");
        std::fs::write(&dst, "old").unwrap();
        let src = dir.join("new");
        std::fs::write(&src, "new").unwrap();
        swap(&src, &dst).unwrap();
        assert_eq!(std::fs::read_to_string(&dst).unwrap(), "new");
        rollback_file(&dst);
        assert_eq!(std::fs::read_to_string(&dst).unwrap(), "old");
        // A file the zip brought new: after a rollback it is absent again,
        // not left behind in a mixed install.
        let fresh = dir.join("LICENSE");
        swap(&src, &fresh).unwrap();
        assert!(fresh.is_file());
        rollback_file(&fresh);
        assert!(!fresh.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_catalog_lists_versions_newest_first_with_their_pairs() {
        let rel = |tag: &str| {
            format!(
                r#"{{"tag_name":"{tag}","html_url":"https://github.com/bignubinho/BigBig/releases/tag/{tag}","assets":[{{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/{tag}/BIGBIG-{tag}.zip"}},{{"browser_download_url":"https://github.com/bignubinho/BigBig/releases/download/{tag}/BIGBIG-{tag}.zip.sha256"}}]}}"#
            )
        };
        // Out of order, a duplicate and a non-version: sorted, once, kept out.
        let json = format!("[{},{},{},{}]", rel("V3.20"), rel("V3.22"), rel("V3.20"), rel("nightly"));
        let catalog = parse_catalog(&json);
        assert_eq!(catalog.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(), ["V3.22", "V3.20"]);
        assert!(catalog.iter().all(|r| r.zip.is_some() && r.sha256.is_some() && r.hash.is_none()));
        assert!(parse_catalog("[]").is_empty());
        assert!(parse_catalog("not json").is_empty());
        assert!(CATALOG_API.contains("bignubinho/BigBig"));
    }

    #[test]
    fn a_rollback_restores_binary_and_profile_and_can_itself_be_undone() {
        let dir = std::env::temp_dir().join(format!("bigbig-rollback-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let root = Root {
            dir: dir.clone(),
            layer: None,
            packaged: true,
            version: "V3.22".into(),
            display_version: "V3.22".into(),
        };
        // The old version, with the profile it ran.
        std::fs::write(dir.join(paths::LAUNCHER_EXE), "launcher-321").unwrap();
        std::fs::write(dir.join("bin").join("BigBig.exe"), "game-321").unwrap();
        std::fs::write(dir.join("VERSION"), "V3.21").unwrap();
        let mut s = crate::settings::Settings::default();
        s.set("texture_detail", "full");
        s.set("extra", "CLANCY_POOL_NATIVE=1");
        s.set("profile", "V320");
        s.save(&root.ini()).unwrap();
        snapshot_previous(&root, "V3.21", &previous_dir(&root)).unwrap();
        assert_eq!(previous(&root).map(|p| p.version), Some("V3.21".to_owned()));
        // The new version over it, a degraded profile, a file it brought.
        std::fs::write(dir.join(paths::LAUNCHER_EXE), "launcher-322").unwrap();
        std::fs::write(dir.join("bin").join("BigBig.exe"), "game-322").unwrap();
        std::fs::write(dir.join("VERSION"), "V3.22").unwrap();
        std::fs::write(dir.join("LICENSE"), "new").unwrap();
        s.set("texture_detail", "1 level down");
        s.save(&root.ini()).unwrap();
        // One click back: binaries and profile together, the brought
        // file gone, the cache (never in the bundle) untouched.
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        std::fs::write(dir.join("cache").join("keep"), "warm").unwrap();
        assert_eq!(rollback_files(&root).unwrap(), "V3.21");
        assert_eq!(std::fs::read_to_string(dir.join("bin").join("BigBig.exe")).unwrap(), "game-321");
        assert!(!dir.join("LICENSE").exists());
        assert!(dir.join("cache").join("keep").is_file());
        let back = crate::settings::Settings::load(&root.ini());
        assert_eq!(back.get("texture_detail"), "full");
        assert_eq!(back.get("profile"), "V320");
        // And back again: the version left was kept in its place.
        assert_eq!(previous(&root).map(|p| p.version), Some("V3.22".to_owned()));
        assert_eq!(rollback_files(&root).unwrap(), "V3.22");
        assert_eq!(std::fs::read_to_string(dir.join("bin").join("BigBig.exe")).unwrap(), "game-322");
        // A tampered bundle is refused whole, nothing restored.
        let kept = previous_dir(&root).join("files").join("bin").join("BigBig.exe");
        std::fs::write(&kept, "tampered").unwrap();
        assert!(rollback_files(&root).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("bin").join("BigBig.exe")).unwrap(), "game-322");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
