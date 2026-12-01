//! Source details: what Folio can read about a source from its file, and how a source would read
//! in a reference list before it is saved.
//!
//! * **Detected, never invented.** A PDF's document properties (title, author) are kept as the
//!   file states them when it is read (in the limited extractor child). A DOI or ISBN is found in
//!   the file's own text, checked (DOI form, ISBN check digit) and offered with the page it was
//!   found on. Nothing here is written into a source: the window shows each value as a
//!   suggestion; only when the student uses it does `source.create` / `source.update` name it in
//!   `from_file`, and the core detects it again and records it as from the file (unverified)
//!   only if the value is exactly what the file gives.
//! * **Preview, nothing stored.** `reference.preview` formats the fields as typed with the same
//!   engine as the reference list (`crates/cite`) and lists what the style and the kind need.

use rusqlite::{params, Connection, OptionalExtension};

use csm::{
    kinds, Author, CitationStyle, DetectedValue, FileDetection, Id, ReferencePreview, SourceFields,
    SourceKind,
};
use storage::Migration;

/// Project-database migration: a PDF's document properties as read from the file.
pub const SOURCE_DETAILS_V1: Migration = Migration {
    version: 21,
    name: "asset_doc_meta",
    sql: "
        CREATE TABLE asset_doc_meta (
            asset_id TEXT PRIMARY KEY REFERENCES assets (id),
            title    TEXT,
            author   TEXT
        );
    ",
};

/// A PDF's own document properties, as the file states them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocMeta {
    pub title: Option<String>,
    pub author: Option<String>,
}

/// Keep what extraction read from the file's properties (replacing an earlier reading).
pub fn store_doc_meta(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    meta: Option<&DocMeta>,
) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM asset_doc_meta WHERE asset_id = ?1", [id.to_string()])?;
    if let Some(m) = meta {
        conn.execute(
            "INSERT INTO asset_doc_meta (asset_id, title, author) VALUES (?1, ?2, ?3)",
            params![id.to_string(), m.title, m.author],
        )?;
    }
    Ok(())
}

fn doc_meta(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<DocMeta>> {
    conn.query_row(
        "SELECT title, author FROM asset_doc_meta WHERE asset_id = ?1",
        [id.to_string()],
        |r| {
            Ok(DocMeta {
                title: r.get(0)?,
                author: r.get(1)?,
            })
        },
    )
    .optional()
}

/// Names as a file's author property writes them, read by one stated rule: people are separated
/// by `;`, ` and ` or ` & `; "Family, Given" is read as written; otherwise the last word is the
/// family name and the words before it the given names. The student checks the reading.
pub fn read_authors(s: &str) -> Vec<Author> {
    let s = s.trim();
    let people: Vec<&str> = if s.contains(';') {
        s.split(';').collect()
    } else {
        s.split(" and ").flat_map(|p| p.split(" & ")).collect()
    };
    people
        .into_iter()
        .filter_map(|p| {
            let p = p.trim();
            if p.is_empty() {
                return None;
            }
            if let Some((family, given)) = p.split_once(',') {
                let given = given.trim();
                return Some(Author {
                    family: family.trim().to_string(),
                    given: (!given.is_empty()).then(|| given.to_string()),
                });
            }
            let words: Vec<&str> = p.split_whitespace().collect();
            let (family, given) = words.split_last()?;
            Some(Author {
                family: (*family).to_string(),
                given: (!given.is_empty()).then(|| given.join(" ")),
            })
        })
        .filter(|a| !a.family.is_empty())
        .collect()
}

/// The first DOI in a text and where it starts (character index), checked for form.
pub fn find_doi(text: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i + 3 < chars.len() {
        let starts = chars[i] == '1'
            && chars[i + 1] == '0'
            && chars[i + 2] == '.'
            && (i == 0 || !chars[i - 1].is_alphanumeric());
        if starts {
            let end = chars[i..]
                .iter()
                .position(|c| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\'' | '“' | '”'))
                .map_or(chars.len(), |n| i + n);
            let mut cand: String = chars[i..end].iter().collect();
            while cand.ends_with(['.', ',', ';', ':', ')', ']']) {
                cand.pop();
            }
            if let Some(d) = crate::research::normalize_doi(&cand) {
                if crate::citecheck::doi_ok(&d) {
                    return Some((d, i));
                }
            }
        }
        i += 1;
    }
    None
}

/// The first ISBN in a text (after the word "ISBN") whose check digit matches, and where it is.
pub fn find_isbn(text: &str) -> Option<(String, usize)> {
    let mut from = 0;
    while let Some(off) = text[from..].find("ISBN") {
        let at = from + off;
        // "ISBN-13:" / "ISBN-10:" / "ISBN:" / "ISBN " prefixes; then digits, hyphens, spaces, X.
        let after = &text[at + 4..];
        let rest = after
            .strip_prefix("-13")
            .or_else(|| after.strip_prefix("-10"))
            .unwrap_or(after)
            .trim_start_matches([':', ' ']);
        let cand: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | 'X' | 'x'))
            .take(20)
            .collect();
        let cand = cand.trim().trim_end_matches('-').to_string();
        if let Some(n) = crate::research::normalize_isbn(&cand) {
            return Some((n, text[..at].chars().count()));
        }
        from = at + 4;
    }
    None
}

/// The page (or line) of the stored text where character `at` falls, in words.
fn place_in_text(conn: &Connection, id: Id<kinds::SourceAsset>, at: usize) -> rusqlite::Result<String> {
    let found: Option<(Option<u32>, u32)> = conn
        .query_row(
            "SELECT page, line_start FROM asset_segments
             WHERE asset_id = ?1 AND char_start <= ?2 AND char_end > ?2",
            params![id.to_string(), at as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match found {
        Some((Some(p), _)) => format!("page {p} of the file's text"),
        Some((None, l)) => format!("line {l} of the file's text"),
        None => "the file's text".into(),
    })
}

/// `source.detect {asset_id}`: what the file itself says about its source. `None` when the file
/// is not in the project.
pub fn detect(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<FileDetection>> {
    let Some(asset) = crate::assets::get(conn, id)? else {
        return Ok(None);
    };
    let mut values = Vec::new();
    let mut notes = Vec::new();
    // Document properties are kept for PDFs (read by PDFium in the extractor child).
    match doc_meta(conn, id)? {
            Some(m) => {
                if let Some(t) = m.title {
                    values.push(DetectedValue {
                        field: "title".into(),
                        value: t,
                        authors: Vec::new(),
                        found_in: "the file's document properties".into(),
                    });
                }
                if let Some(a) = m.author {
                    let authors = read_authors(&a);
                    if !authors.is_empty() {
                        values.push(DetectedValue {
                            field: "authors".into(),
                            value: a,
                            authors,
                            found_in: "the file's document properties".into(),
                        });
                    }
                }
            }
            None if asset.media_type == "application/pdf" => notes.push(
                "This PDF's document properties name no title or author (or it was read before Folio kept them; reading it again would look)."
                    .into(),
            ),
            None => {}
    }
    let text: Option<String> = conn
        .query_row("SELECT text FROM assets WHERE id = ?1", [id.to_string()], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    if let Some(text) = text {
        if let Some((d, at)) = find_doi(&text) {
            values.push(DetectedValue {
                field: "doi".into(),
                value: d,
                authors: Vec::new(),
                found_in: place_in_text(conn, id, at)?,
            });
        }
        if let Some((n, at)) = find_isbn(&text) {
            values.push(DetectedValue {
                field: "isbn".into(),
                value: n,
                authors: Vec::new(),
                found_in: place_in_text(conn, id, at)?,
            });
        }
    } else {
        notes.push(
            "The file's text has not been read, so Folio could not look for a DOI or ISBN in it.".into(),
        );
    }
    // Only values that would be accepted as typed are offered.
    values.retain(|v| crate::research::clean(&fields_of(v)).is_ok());
    Ok(Some(FileDetection {
        asset_id: id,
        values,
        notes,
    }))
}

/// One detected value as source fields (only that field set).
fn fields_of(v: &DetectedValue) -> SourceFields {
    let mut f = SourceFields::default();
    match v.field.as_str() {
        "title" => f.title = Some(v.value.clone()),
        "authors" => f.authors = v.authors.clone(),
        "doi" => f.doi = Some(v.value.clone()),
        "isbn" => f.isbn = Some(v.value.clone()),
        _ => {}
    }
    f
}

/// Does `fields` hold exactly what the file gives for `field`? (Both cleaned the same way.)
pub fn matches_detected(found: &FileDetection, field: &str, fields: &SourceFields) -> bool {
    let Some(v) = found.values.iter().find(|v| v.field == field) else {
        return false;
    };
    let Ok(want) = crate::research::clean(&fields_of(v)) else {
        return false;
    };
    match field {
        "title" => fields.title.is_some() && fields.title == want.title,
        "authors" => !fields.authors.is_empty() && fields.authors == want.authors,
        "doi" => fields.doi.is_some() && fields.doi == want.doi,
        "isbn" => fields.isbn.is_some() && fields.isbn == want.isbn,
        _ => false,
    }
}

/// `reference.preview {style, kind, fields}`: the entry as it would read, nothing stored.
pub fn preview(style: CitationStyle, kind: SourceKind, fields: &SourceFields) -> ReferencePreview {
    let fields = match crate::research::clean(fields) {
        Ok(f) => f,
        Err(problem) => {
            return ReferencePreview {
                runs: Vec::new(),
                text: String::new(),
                in_text: String::new(),
                missing: Vec::new(),
                required_missing: crate::research::missing_for(kind, fields),
                listed: true,
                problem: Some(problem),
            }
        }
    };
    let src = cite::Source {
        key: "preview".into(),
        kind,
        fields: fields.clone(),
    };
    let bib = cite::Bibliography::new(style, std::slice::from_ref(&src));
    let f = cite::format(style, &src);
    ReferencePreview {
        text: f.text(),
        in_text: bib.in_text("preview", None, false).unwrap_or_default(),
        runs: f.runs,
        missing: f.missing,
        required_missing: crate::research::missing_for(kind, &fields),
        listed: f.listed,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors_are_read_by_the_stated_rule() {
        let a = read_authors("A. Lindqvist");
        assert_eq!(
            a,
            vec![Author {
                family: "Lindqvist".into(),
                given: Some("A.".into())
            }]
        );
        let a = read_authors("Hale, Morgan; Rivera, S.");
        assert_eq!(
            a[0],
            Author {
                family: "Hale".into(),
                given: Some("Morgan".into())
            }
        );
        assert_eq!(
            a[1],
            Author {
                family: "Rivera".into(),
                given: Some("S.".into())
            }
        );
        let a = read_authors("Ada Lovelace and Charles Babbage");
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].family, "Babbage");
        assert_eq!(
            read_authors("UNESCO"),
            vec![Author {
                family: "UNESCO".into(),
                given: None
            }]
        );
        assert!(read_authors("  ;  ").is_empty());
    }

    #[test]
    fn dois_and_isbns_are_found_and_checked() {
        let t = "See https://doi.org/10.1080/01402390.2024.1234567. More text.";
        let (d, at) = find_doi(t).expect("doi");
        assert_eq!(d, "10.1080/01402390.2024.1234567");
        assert_eq!(&t[at..at + 3], "10.");
        assert!(find_doi("version 10.2 of the tool, page 110.5").is_none());
        assert!(find_doi("x10.1234/abc").is_none(), "inside a word is not a DOI");
        let (i, _) = find_isbn("Printed. ISBN-13: 978-0-306-40615-7 (paper)").expect("isbn");
        assert_eq!(i, "9780306406157");
        assert!(find_isbn("ISBN 978-0-306-40615-8").is_none(), "wrong check digit");
        let (i, _) = find_isbn("ISBN 0-306-40615-2").expect("isbn");
        assert_eq!(i, "0306406152");
    }

    #[test]
    fn preview_formats_without_storing_and_says_what_is_missing() {
        let f = SourceFields {
            title: Some("Designing responsibility".into()),
            authors: vec![Author {
                family: "Lindqvist".into(),
                given: Some("A.".into()),
            }],
            issued: Some("2024".into()),
            ..Default::default()
        };
        let p = preview(CitationStyle::Apa7, SourceKind::JournalArticle, &f);
        assert!(p.problem.is_none());
        assert!(p.text.contains("Lindqvist"), "{}", p.text);
        assert_eq!(p.in_text, "(Lindqvist, 2024)");
        assert!(
            p.required_missing
                .iter()
                .any(|m| m == "journal, book or site name"),
            "{:?}",
            p.required_missing
        );
        assert!(p.required_missing.iter().any(|m| m == "volume"));
        let bad = SourceFields {
            issued: Some("last year".into()),
            ..f
        };
        let p = preview(CitationStyle::Apa7, SourceKind::JournalArticle, &bad);
        assert!(p.problem.expect("problem").contains("YYYY"));
        assert!(p.text.is_empty());
    }
}
