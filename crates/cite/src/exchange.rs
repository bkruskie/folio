//! Writing sources out as reference files: BibTeX, RIS and CSL-JSON (ADR-0066).
//!
//! Only what the source holds is written; nothing is filled in. Each writer is the inverse of
//! Folio's own reader for that format (`extractor::details`), so a file written here and read
//! back gives the same kind and fields for the kinds the format can tell apart (the round trip is
//! tested in the domain's tests). What a format cannot hold is listed in [`lost_in`].

use std::collections::HashSet;

use csm::{Author, SourceFields, SourceKind};

use crate::Source;

/// What a format cannot carry for a source, in words (shown before exporting).
pub fn lost_in(format: &str, s: &Source) -> Vec<String> {
    let mut out = Vec::new();
    if s.fields.handle.is_some() {
        out.push("account handle".to_string());
    }
    let kind_kept = match format {
        "bibtex" => !matches!(
            s.kind,
            SourceKind::DictionaryEntry
                | SourceKind::EncyclopediaEntry
                | SourceKind::Image
                | SourceKind::Personal
                | SourceKind::SocialPost
        ),
        "ris" | "csl_json" => s.kind != SourceKind::SocialPost,
        _ => true,
    };
    if !kind_kept {
        out.push("kind of source".to_string());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// BibTeX

fn bib_type(k: SourceKind) -> &'static str {
    match k {
        SourceKind::JournalArticle => "article",
        SourceKind::Book => "book",
        SourceKind::BookChapter => "incollection",
        SourceKind::Report => "techreport",
        SourceKind::WebPage => "online",
        _ => "misc",
    }
}

/// Escape the characters BibTeX treats specially.
fn bib_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn ascii_word(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn year(f: &SourceFields) -> Option<&str> {
    f.issued
        .as_deref()
        .and_then(|d| d.get(..4))
        .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
}

/// A citation key: first author's family name, year and first title word (`lindqvist2024debates`),
/// made unique within the file.
fn key_for(s: &Source, used: &mut HashSet<String>) -> String {
    let family = s
        .fields
        .authors
        .first()
        .map(|a| ascii_word(&a.family))
        .unwrap_or_default();
    let word = s
        .fields
        .title
        .as_deref()
        .and_then(|t| t.split_whitespace().map(ascii_word).find(|w| w.len() > 3))
        .unwrap_or_default();
    let mut base = format!("{family}{}{word}", year(&s.fields).unwrap_or(""));
    if base.is_empty() {
        base = "source".to_string();
    }
    let mut key = base.clone();
    let mut n = 1u32;
    while !used.insert(key.clone()) {
        n += 1;
        key = format!("{base}{n}");
    }
    key
}

fn bib_person(a: &Author) -> String {
    match &a.given {
        Some(g) => format!("{}, {}", bib_escape(&a.family), bib_escape(g)),
        // An organisation or a single name: braced so it is never split into given and family.
        None => format!("{{{}}}", bib_escape(&a.family)),
    }
}

/// The sources as a BibTeX (biblatex-compatible) file.
pub fn bibtex(sources: &[Source]) -> String {
    let mut used = HashSet::new();
    let mut out = String::new();
    for s in sources {
        let f = &s.fields;
        let key = key_for(s, &mut used);
        out.push_str(&format!("@{}{{{key},\n", bib_type(s.kind)));
        let mut field = |name: &str, v: Option<String>| {
            if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
                out.push_str(&format!("  {name} = {{{v}}},\n"));
            }
        };
        if !f.authors.is_empty() {
            field(
                "author",
                Some(f.authors.iter().map(bib_person).collect::<Vec<_>>().join(" and ")),
            );
        }
        field("title", f.title.as_deref().map(bib_escape));
        let container = match s.kind {
            SourceKind::JournalArticle => "journal",
            SourceKind::BookChapter => "booktitle",
            _ => "maintitle",
        };
        field(container, f.container_title.as_deref().map(bib_escape));
        field("publisher", f.publisher.as_deref().map(bib_escape));
        field("volume", f.volume.as_deref().map(bib_escape));
        field("number", f.issue.as_deref().map(bib_escape));
        field("pages", f.pages.as_deref().map(bib_escape));
        field("edition", f.edition.as_deref().map(bib_escape));
        if let Some(d) = &f.issued {
            field("date", Some(bib_escape(d)));
            field("year", year(f).map(str::to_string));
        }
        field("doi", f.doi.as_deref().map(bib_escape));
        field("isbn", f.isbn.clone());
        field("url", f.url.clone());
        field("urldate", f.retrieved.clone());
        out.push_str("}\n\n");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// RIS

fn ris_type(k: SourceKind) -> &'static str {
    match k {
        SourceKind::JournalArticle => "JOUR",
        SourceKind::Book => "BOOK",
        SourceKind::BookChapter => "CHAP",
        SourceKind::Report => "RPRT",
        SourceKind::WebPage => "ELEC",
        SourceKind::Image => "ART",
        SourceKind::Personal => "PCOMM",
        SourceKind::DictionaryEntry => "DICT",
        SourceKind::EncyclopediaEntry => "ENCYC",
        SourceKind::SocialPost | SourceKind::Other => "GEN",
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The sources as an RIS file.
pub fn ris(sources: &[Source]) -> String {
    let mut out = String::new();
    for s in sources {
        let f = &s.fields;
        let mut tag = |t: &str, v: &str| {
            let v = one_line(v);
            if !v.is_empty() {
                out.push_str(&format!("{t}  - {v}\n"));
            }
        };
        tag("TY", ris_type(s.kind));
        for a in &f.authors {
            match &a.given {
                Some(g) => tag("AU", &format!("{}, {g}", a.family)),
                None => tag("AU", &a.family),
            }
        }
        if let Some(t) = &f.title {
            tag("TI", t);
        }
        if let Some(c) = &f.container_title {
            tag("T2", c);
        }
        if let Some(d) = &f.issued {
            let parts: Vec<&str> = d.split('-').collect();
            tag("PY", parts[0]);
            tag("DA", &parts.join("/"));
        }
        if let Some(v) = &f.publisher {
            tag("PB", v);
        }
        if let Some(v) = &f.volume {
            tag("VL", v);
        }
        if let Some(v) = &f.issue {
            tag("IS", v);
        }
        if let Some(p) = &f.pages {
            match p.split_once(['-', '–']) {
                Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
                    tag("SP", a.trim());
                    tag("EP", b.trim());
                }
                _ => tag("SP", p),
            }
        }
        if let Some(v) = &f.edition {
            tag("ET", v);
        }
        if let Some(v) = &f.doi {
            tag("DO", v);
        }
        if let Some(v) = &f.isbn {
            tag("SN", v);
        }
        if let Some(v) = &f.url {
            tag("UR", v);
        }
        if let Some(v) = &f.retrieved {
            tag("Y2", &v.replace('-', "/"));
        }
        out.push_str("ER  - \n\n");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// CSL-JSON

fn csl_type(k: SourceKind) -> &'static str {
    match k {
        SourceKind::JournalArticle => "article-journal",
        SourceKind::Book => "book",
        SourceKind::BookChapter => "chapter",
        SourceKind::Report => "report",
        SourceKind::WebPage => "webpage",
        SourceKind::Image => "graphic",
        SourceKind::Personal => "personal_communication",
        SourceKind::DictionaryEntry => "entry-dictionary",
        SourceKind::EncyclopediaEntry => "entry-encyclopedia",
        SourceKind::SocialPost => "post",
        SourceKind::Other => "document",
    }
}

fn csl_date(d: &str) -> Option<serde_json::Value> {
    let parts: Vec<u64> = d.split('-').map_while(|p| p.parse().ok()).collect();
    (!parts.is_empty()).then(|| serde_json::json!({ "date-parts": [parts] }))
}

/// The sources as a CSL-JSON array (the format Zotero and pandoc read).
pub fn csl_json(sources: &[Source]) -> String {
    let mut used = HashSet::new();
    let items: Vec<serde_json::Value> = sources
        .iter()
        .map(|s| {
            let f = &s.fields;
            let mut o = serde_json::Map::new();
            o.insert("id".into(), key_for(s, &mut used).into());
            o.insert("type".into(), csl_type(s.kind).into());
            let mut put = |k: &str, v: &Option<String>| {
                if let Some(v) = v.as_deref().filter(|v| !v.trim().is_empty()) {
                    o.insert(k.into(), v.into());
                }
            };
            put("title", &f.title);
            put("container-title", &f.container_title);
            put("publisher", &f.publisher);
            put("volume", &f.volume);
            put("issue", &f.issue);
            put("page", &f.pages);
            put("edition", &f.edition);
            put("DOI", &f.doi);
            put("ISBN", &f.isbn);
            put("URL", &f.url);
            if !f.authors.is_empty() {
                let people: Vec<serde_json::Value> = f
                    .authors
                    .iter()
                    .map(|a| match &a.given {
                        Some(g) => serde_json::json!({ "family": a.family, "given": g }),
                        None => serde_json::json!({ "literal": a.family }),
                    })
                    .collect();
                o.insert("author".into(), people.into());
            }
            if let Some(d) = f.issued.as_deref().and_then(csl_date) {
                o.insert("issued".into(), d);
            }
            if let Some(d) = f.retrieved.as_deref().and_then(csl_date) {
                o.insert("accessed".into(), d);
            }
            serde_json::Value::Object(o)
        })
        .collect();
    serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string())
}

/// The formatted reference list in a style, one entry per paragraph (plain text).
pub fn reference_list(style: csm::CitationStyle, sources: &[Source]) -> String {
    let bib = crate::Bibliography::new(style, sources);
    let mut out = String::new();
    for e in bib.entries().iter().filter(|e| e.formatted.listed) {
        if let Some(n) = e.number {
            out.push_str(&format!("[{n}] "));
        }
        out.push_str(&e.formatted.text());
        out.push_str("\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(kind: SourceKind, title: &str) -> Source {
        Source {
            key: "src_1".into(),
            kind,
            fields: SourceFields {
                title: Some(title.into()),
                authors: vec![
                    Author {
                        family: "Lindqvist".into(),
                        given: Some("Maja".into()),
                    },
                    Author {
                        family: "Royal Society".into(),
                        given: None,
                    },
                ],
                issued: Some("2024-03".into()),
                container_title: Some("Journal of R&D".into()),
                pages: Some("112-138".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn bibtex_escapes_and_braces_organisations() {
        let t = bibtex(&[src(SourceKind::JournalArticle, "Autonomy & 100% of it")]);
        assert!(t.starts_with("@article{lindqvist2024autonomy,"), "{t}");
        assert!(
            t.contains("author = {Lindqvist, Maja and {Royal Society}}"),
            "{t}"
        );
        assert!(t.contains("title = {Autonomy \\& 100\\% of it}"), "{t}");
        assert!(t.contains("journal = {Journal of R\\&D}"), "{t}");
        assert!(
            t.contains("date = {2024-03}") && t.contains("year = {2024}"),
            "{t}"
        );
    }

    #[test]
    fn keys_are_unique_within_a_file() {
        let a = src(SourceKind::Book, "Debates over autonomy");
        let t = bibtex(&[a.clone(), a]);
        assert!(
            t.contains("{lindqvist2024debates,") && t.contains("{lindqvist2024debates2,"),
            "{t}"
        );
    }

    #[test]
    fn ris_splits_pages_and_writes_dates_with_slashes() {
        let t = ris(&[src(SourceKind::JournalArticle, "T")]);
        assert!(
            t.contains("TY  - JOUR\nAU  - Lindqvist, Maja\nAU  - Royal Society\n"),
            "{t}"
        );
        assert!(
            t.contains("SP  - 112\nEP  - 138\n") && t.contains("DA  - 2024/03\n"),
            "{t}"
        );
        assert!(t.trim_end().ends_with("ER  -"), "{t}");
    }

    #[test]
    fn csl_json_uses_date_parts_and_literal_names() {
        let t = csl_json(&[src(SourceKind::BookChapter, "T")]);
        let v: serde_json::Value = serde_json::from_str(&t).expect("json");
        assert_eq!(v[0]["type"], "chapter");
        assert_eq!(v[0]["issued"]["date-parts"][0], serde_json::json!([2024, 3]));
        assert_eq!(v[0]["author"][1]["literal"], "Royal Society");
    }

    #[test]
    fn what_a_format_cannot_hold_is_named() {
        let mut s = src(SourceKind::SocialPost, "T");
        s.fields.handle = Some("@x".into());
        assert_eq!(lost_in("bibtex", &s), vec!["account handle", "kind of source"]);
        assert!(lost_in("csl_json", &src(SourceKind::Book, "T")).is_empty());
    }
}
