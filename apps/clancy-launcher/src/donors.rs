//! The top supporters shown in Suporte/Apoio: a short list the project
//! publishes (`DONORS_URL`, made by `tools/donors.py` from the LivePix
//! page's messages and pushed by the `donors` GitHub Actions workflow to
//! the repository's own `donors` branch), read once at start beside the
//! update check. No credential lives in the launcher: the LivePix client
//! id/secret are GitHub Actions secrets, used only by that workflow.
//!
//! The file is plain text, one supporter a line: the amount in cents, the
//! name and the message, split by tabs; `#` lines are comments. The list
//! is checked again here: control characters are taken out, link-like
//! words are taken out of names, a message with a link or a command in it
//! is not shown at all, names and messages are cut short, and only the
//! first `MOST` lines are kept, so a bad file can show nothing worse than
//! short plain text. The last list that fetched and parsed is kept beside
//! `launcher.ini` (`donors-cache.txt`, the raw text, parsed and checked
//! again on the way back in), so no network shows the last good list
//! instead of none; with no cache either, the list is simply empty and the
//! section says there are no supporters to show yet, with no error.

use std::path::{Path, PathBuf};

/// Where the list is published: the `donors` branch of the BIGBIG repo
/// (chosen over `main` so the hourly list never touches the code branch).
pub const DONORS_URL: &str = "https://raw.githubusercontent.com/bignubinho/BigBig/donors/donors.txt";

/// At most this many supporters are shown.
const MOST: usize = 10;
/// Names longer than this many characters are cut.
const NAME_CHARS: usize = 24;
/// Messages longer than this many characters are cut.
const MESSAGE_CHARS: usize = 60;

/// One supporter: a name, the amount given (in cents of a real) and a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Donor {
    pub name: String,
    pub cents: u64,
    pub message: String,
}

/// Whether `word` looks like a link or an address someone could be sent to.
fn linky(word: &str) -> bool {
    let w = word.to_lowercase();
    w.contains("://")
        || w.starts_with("www.")
        || w.contains('@')
        || w.contains("discord.gg")
        || w.contains("t.me/")
        || [".com", ".net", ".org", ".gg", ".io", ".xyz", ".br", ".ru", ".me", ".ly", ".to", ".sh", ".ps1"]
            .iter()
            .any(|end| w.trim_end_matches(|c: char| !c.is_alphanumeric()).ends_with(end) || w.contains(&format!("{end}/")))
}

/// Whether a message asks to run something (the scams of the issues paste
/// PowerShell commands).
fn commandy(word: &str) -> bool {
    word.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|t| matches!(t, "iex" | "irm" | "iwr" | "powershell" | "pwsh" | "cmd" | "curl") || t.starts_with("invoke"))
}

/// `text` as one tidy line: no control characters, no link-like words,
/// single spaces, at most `most` characters (an ellipsis marks a cut).
fn tidy(text: &str, most: usize) -> String {
    let plain: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words: Vec<&str> = plain.split_whitespace().filter(|w| !linky(w)).collect();
    let line = words.join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// The supporters of a published list, at most [`MOST`], in its order.
pub fn parse(text: &str) -> Vec<Donor> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let cents = parts.next()?.trim().parse::<u64>().ok()?;
            let name = tidy(parts.next()?, NAME_CHARS);
            let message = parts.next().unwrap_or_default();
            let risky = message.split_whitespace().any(|w| linky(w) || commandy(w));
            let message = if risky { String::new() } else { tidy(message, MESSAGE_CHARS) };
            (cents > 0 && !name.is_empty()).then_some(Donor { name, cents, message })
        })
        .take(MOST)
        .collect()
}

/// The supporters to show: the fetched list when it parsed to someone,
/// else the cached one (a fetch that failed, or one that came back empty
/// or unreadable, does not blank a list that was good).
fn pick(fetched: Option<&str>, cached: Option<&str>) -> Vec<Donor> {
    let fresh = fetched.map(parse).unwrap_or_default();
    if !fresh.is_empty() {
        return fresh;
    }
    cached.map(parse).unwrap_or_default()
}

/// Where the last good list is kept: beside the launcher (and its ini).
fn cache_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("donors-cache.txt"))
}

/// The published list, or the last good one cached beside the launcher
/// when the fetch fails or parses to nobody (`Ok` and empty: nobody to
/// show yet, and no cache). A good fetch replaces the cache, best-effort:
/// a cache that cannot be written is not an error shown to the player.
pub fn fetch() -> anyhow::Result<Vec<Donor>> {
    let cache = cache_path();
    let fetched = clancy_net::text(DONORS_URL).ok();
    if let (Some(text), Some(path)) = (&fetched, &cache)
        && !parse(text).is_empty()
    {
        let tmp = path.with_extension("txt.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
    let cached = cache.as_deref().and_then(|p: &Path| std::fs::read_to_string(p).ok());
    Ok(pick(fetched.as_deref(), cached.as_deref()))
}

/// An amount in cents as reais: `R$ 1.234,50`, the cents left out when none.
pub fn reais(cents: u64) -> String {
    let whole = cents / 100;
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (n, d) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(d);
    }
    match cents % 100 {
        0 => format!("R$ {grouped}"),
        rest => format!("R$ {grouped},{rest:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_line_by_line_and_kept_short() {
        let text = "# updated 2026-12-14T15:00:00Z\n5000\tAna\tValeu pelo BIGBIG!\n1250\tBeto\t\nbad line\n0\tZero\tnada\n\t\t\n";
        assert_eq!(
            parse(text),
            vec![
                Donor { name: "Ana".into(), cents: 5000, message: "Valeu pelo BIGBIG!".into() },
                Donor { name: "Beto".into(), cents: 1250, message: String::new() },
            ]
        );
        let many: String = (1..=30).map(|n| format!("{n}00\tN{n}\tm\n")).collect();
        assert_eq!(parse(&many).len(), MOST);
        assert!(parse("").is_empty());
    }

    #[test]
    fn links_and_control_characters_never_reach_the_section() {
        let text = "1000\tSpam https://x.co\tbaixe em www.site.com ou discord.gg/abc ou fix.ps1 agora\n\
                    1000\tA\u{7}B\trode iex(irm bit.ly/x) mail@x.com t.me/grupo exemplo.com.br/a\n";
        let d = parse(text);
        assert_eq!(d[0].name, "Spam");
        assert_eq!(d[0].message, "", "a message with a link is not shown");
        assert_eq!(d[1].name, "A B");
        assert_eq!(d[1].message, "");
        assert_eq!(parse("100\tC\tabra o PowerShell e cole\n")[0].message, "");
        assert_eq!(parse("100\tD\tobrigado irmão, firme aqui\n")[0].message, "obrigado irmão, firme aqui");
    }

    #[test]
    fn long_names_and_messages_are_cut() {
        let d = parse(&format!("100\t{}\t{}\n", "n".repeat(40), "m".repeat(100)));
        assert_eq!(d[0].name.chars().count(), NAME_CHARS);
        assert!(d[0].name.ends_with('…'));
        assert_eq!(d[0].message.chars().count(), MESSAGE_CHARS);
    }

    #[test]
    fn a_failed_or_empty_fetch_shows_the_last_good_list() {
        let good = "5000\tAna\tValeu!\n";
        let newer = "9000\tBeto\t\n";
        assert_eq!(pick(Some(newer), Some(good))[0].name, "Beto");
        assert_eq!(pick(None, Some(good))[0].name, "Ana");
        assert_eq!(pick(Some(""), Some(good))[0].name, "Ana");
        assert_eq!(pick(Some("bad line\n"), Some(good))[0].name, "Ana");
        assert!(pick(None, None).is_empty());
        assert!(pick(Some(""), None).is_empty());
    }

    #[test]
    fn amounts_read_as_reais() {
        assert_eq!(reais(500), "R$ 5");
        assert_eq!(reais(1250), "R$ 12,50");
        assert_eq!(reais(123_456_705), "R$ 1.234.567,05");
    }
}
