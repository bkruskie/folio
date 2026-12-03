//! Encyclopedias as Kiwix ZIM files (ADR-0052 §4, ADR-0055). The file is read only in the
//! limited extractor child (`extractor::zim`, re-exported here for tools and tests); the main
//! process keeps Folio's own index of it ([`crate::zimindex`]) and asks the child for one
//! article at a time. What is left here works on metadata the child already read.

use std::collections::HashMap;

pub use extractor::zim::*;

/// Wikimedia projects, whose text is CC BY-SA 4.0 by the projects' terms.
const WIKIMEDIA: &[&str] = &[
    "wikipedia",
    "wiktionary",
    "wikibooks",
    "wikiquote",
    "wikivoyage",
    "wikisource",
    "wikinews",
    "wikiversity",
];

/// The Wikimedia project and language a Kiwix file name states (`wikipedia_en_all_maxi`).
pub fn wikimedia_project(name: &str) -> Option<(&'static str, String)> {
    let mut p = name.split('_');
    let project = p.next()?;
    let lang = p.next()?;
    let known = WIKIMEDIA.iter().find(|w| **w == project)?;
    (lang.len() >= 2 && lang.len() <= 3 && lang.chars().all(|c| c.is_ascii_lowercase()))
        .then(|| (*known, lang.to_string()))
}

/// The article's address on the original site: from the file's `Source`, or for a Wikimedia
/// file from its name. `None` when the file gives neither.
pub fn article_url(meta: &HashMap<String, String>, path: &str) -> Option<String> {
    let page = crate::online::encode_title(path);
    if let Some((project, lang)) = meta.get("Name").and_then(|n| wikimedia_project(n)) {
        return Some(format!("https://{lang}.{project}.org/wiki/{page}"));
    }
    let src = meta.get("Source")?;
    (src.starts_with("https://") || src.starts_with("http://"))
        .then(|| format!("{}/{page}", src.trim_end_matches('/')))
}

/// The licence a ZIM file's content is under: its own `License`, or Wikimedia's terms for a
/// Wikimedia file; otherwise unknown, said so.
pub fn licence(meta: &HashMap<String, String>) -> (String, Option<String>) {
    if let Some(l) = meta.get("License") {
        return (l.clone(), None);
    }
    let wikimedia = meta.get("Name").and_then(|n| wikimedia_project(n)).is_some()
        || meta
            .get("Creator")
            .is_some_and(|c| WIKIMEDIA.iter().any(|w| c.to_lowercase() == *w));
    if wikimedia {
        (
            "CC BY-SA 4.0 (Wikimedia project text, by its contributors)".into(),
            Some("https://creativecommons.org/licenses/by-sa/4.0/".into()),
        )
    } else {
        (
            "Not stated in the file: check the publisher's terms before reusing text.".into(),
            None,
        )
    }
}
