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
//! `launcher.ini`, `data\` and `cache\` are never touched.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::paths::{self, Root};

/// The latest-release endpoint of that repository (public, no token).
pub const UPDATE_API: &str = "https://api.github.com/repos/bignubinho/BigBig/releases/latest";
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
    // own checksum (`<zip>.sha256`), never another asset's.
    let zips: Vec<&String> = urls.iter().filter(|u| u.to_ascii_lowercase().ends_with(".zip")).collect();
    let zip = zips
        .iter()
        .find(|u| {
            u.rsplit('/').next().is_some_and(|name| {
                let name = name.to_ascii_lowercase();
                name.starts_with("bigbig") && name.contains(&tag.trim_start_matches(['V', 'v']).to_ascii_lowercase())
            })
        })
        .map(|u| (*u).clone());
    // Fail closed: no BIGBIG zip for this tag, or no checksum of its own,
    // is no installable update -- never the first zip or checksum a
    // release happens to carry.
    let sha256 = zip
        .as_ref()
        .and_then(|z| urls.iter().find(|u| u.eq_ignore_ascii_case(&format!("{z}.sha256"))).cloned());
    Ok(Release { tag, page, zip, sha256 })
}

/// The latest BIGBIG release, when it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>> {
    let json = clancy_net::text(UPDATE_API).context("checking for BIGBIG updates")?;
    let release = parse_release(&json)?;
    Ok(newer(&release.tag, current).then_some(release))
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
        rollback(dst);
        return Err(e).with_context(|| format!("installing {}", dst.display()));
    }
    Ok(())
}

fn rollback(dst: &Path) {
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
                rollback(dst);
            }
            return Err(e);
        }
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
        rollback(&dst);
        assert_eq!(std::fs::read_to_string(&dst).unwrap(), "old");
        // A file the zip brought new: after a rollback it is absent again,
        // not left behind in a mixed install.
        let fresh = dir.join("LICENSE");
        swap(&src, &fresh).unwrap();
        assert!(fresh.is_file());
        rollback(&fresh);
        assert!(!fresh.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
