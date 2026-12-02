//! Online look-ups and pack downloads, which Folio never performs itself. Folio has no HTTP
//! client (ADR-0030): it writes the address, the student's own browser opens it, and the page is
//! kept with Folio Capture when the student wants to cite it. Every request is the student's,
//! recorded, and refused under strict network isolation (checked by the core, `domain::reference`).
//!
//! Urban Dictionary offers no open licence for its definitions and no terms that let other
//! software fetch or copy them, so Folio neither bundles nor fetches it: it opens the page.

use csm::{OnlineService, PackKind, PackSource, ReferenceKind};

/// Longest term sent to a service.
pub const MAX_TERM: usize = 100;

/// The services a word can be opened in.
pub fn services() -> Vec<OnlineService> {
    let browser = "Opens in your web browser; Folio itself does not connect. Keep the page with Folio Capture to cite it.";
    vec![
        OnlineService {
            id: "urban_dictionary".into(),
            name: "Urban Dictionary".into(),
            kind: ReferenceKind::Slang,
            caution: "Crowd-sourced, informal and contested: entries are written and voted on by anyone. Cite with care, as evidence of how people use a word, not of what it means.".into(),
            how: browser.into(),
        },
        OnlineService {
            id: "wiktionary".into(),
            name: "Wiktionary".into(),
            kind: ReferenceKind::Dictionary,
            caution: "Written by volunteers and changed often: note the date you read it.".into(),
            how: browser.into(),
        },
        OnlineService {
            id: "wikipedia".into(),
            name: "Wikipedia".into(),
            kind: ReferenceKind::Encyclopedia,
            caution: "Written by volunteers and changed often: cite the version you read, and prefer its sources for claims.".into(),
            how: browser.into(),
        },
    ]
}

/// Where packs can be downloaded (the student's browser opens the page).
pub fn pack_sources() -> Vec<PackSource> {
    vec![
        PackSource {
            id: "kaikki".into(),
            kind: PackKind::Dictionary,
            name: "Wiktionary (English), extracted by kaikki.org".into(),
            description: "Definitions with slang, informal, dated and regional labels, examples and etymology, from English Wiktionary.".into(),
            licence: "CC BY-SA 4.0 and GFDL (Wiktionary's contributors)".into(),
            page_url: "https://kaikki.org/dictionary/English/".into(),
            steps: vec![
                "Download the English JSONL extract (\"all senses\") from the page.".into(),
                "Convert it with Folio's script: python3 build_wiktionary_pack.py --in kaikki.org-dictionary-English.jsonl --out wiktionary-en.folio-dict".into(),
                "Choose Install from a file and pick the .folio-dict file.".into(),
            ],
        },
        PackSource {
            id: "kiwix".into(),
            kind: PackKind::Encyclopedia,
            name: "Wikipedia and other encyclopedias (Kiwix ZIM files)".into(),
            description: "Whole encyclopedias as one file: Wikipedia in many sizes (\"mini\" and \"nopic\" are smallest), Wiktionary, Wikibooks and more.".into(),
            licence: "CC BY-SA 4.0 (Wikipedia's contributors) for Wikimedia content; each file names its source".into(),
            page_url: "https://library.kiwix.org/".into(),
            steps: vec![
                "Download a .zim file from the Kiwix library.".into(),
                "Choose Install from a file and pick it. Folio checks the file's own checksum and reads it where it is.".into(),
            ],
        },
    ]
}

/// Percent-encode for a query value (RFC 3986 unreserved characters kept).
pub fn encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A wiki page title in an address: spaces as underscores, the rest percent-encoded.
pub fn encode_title(s: &str) -> String {
    let mut out = String::new();
    for b in s.trim().replace(' ', "_").as_bytes() {
        match *b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'('
            | b')'
            | b','
            | b'\'' => out.push(*b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A term as sent: trimmed, single spaces; refused when empty, too long or not text.
pub fn clean_term(term: &str) -> Result<String, String> {
    let t = crate::lookup::normalise(term);
    if t.is_empty() {
        return Err("Type a word or phrase to look up.".into());
    }
    if t.chars().count() > MAX_TERM || t.chars().any(char::is_control) {
        return Err(format!("Look up at most {MAX_TERM} characters of plain text."));
    }
    Ok(t)
}

/// The address Folio asks the browser to open for `service` (a look-up service, or a pack
/// source's download page with an empty term).
pub fn address(service: &str, term: &str) -> Result<String, String> {
    if let Some(src) = pack_sources().into_iter().find(|s| s.id == service) {
        return Ok(src.page_url);
    }
    let t = clean_term(term)?;
    Ok(match service {
        "urban_dictionary" => format!(
            "https://www.urbandictionary.com/define.php?term={}",
            encode_query(&t)
        ),
        "wiktionary" => format!("https://en.wiktionary.org/wiki/{}", encode_title(&t)),
        "wikipedia" => format!("https://en.wikipedia.org/wiki/{}", encode_title(&t)),
        _ => return Err("That is not a service Folio knows.".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_built_from_the_term_only() {
        assert_eq!(
            address("urban_dictionary", "  no cap ").expect("ok"),
            "https://www.urbandictionary.com/define.php?term=no+cap"
        );
        assert_eq!(
            address("wiktionary", "rizz").expect("ok"),
            "https://en.wiktionary.org/wiki/rizz"
        );
        assert_eq!(
            address("wikipedia", "C++ & you").expect("ok"),
            "https://en.wikipedia.org/wiki/C%2B%2B_%26_you"
        );
        assert_eq!(
            address("kaikki", "").expect("ok"),
            "https://kaikki.org/dictionary/English/"
        );
        assert!(address("evil", "x").is_err());
        assert!(address("wiktionary", "").is_err());
        assert!(address("wiktionary", &"x".repeat(200)).is_err());
    }
}
