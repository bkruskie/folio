//! # cite — citation formatting for Folio
//!
//! Formats Folio's source records (`csm::SourceFields` + `csm::SourceKind`) as reference-list
//! entries and in-text citations in **APA 7**, **MLA 9**, **Chicago 17** (author-date and
//! notes-bibliography) and **IEEE**. Pure: no I/O, no storage.
//!
//! ## How a style is defined
//!
//! A style is a [`StyleDef`]: for each kind of source, a *template* (the ordered list of
//! [`Part`]s a reference is built from) and the fields that kind needs; plus the style's rules
//! for names, dates, titles and in-text citations ([`Rules`]). The engine walks the template and
//! asks the style to render each part; a part with nothing to show is skipped. Adding a style
//! means adding a definition, not changing the engine.
//!
//! ## Never invent
//!
//! Nothing is guessed. A field the style needs that is missing is reported in
//! [`Formatted::missing`] (in words), and the entry is marked incomplete. Where a style itself
//! prescribes a placeholder (APA, Chicago and IEEE write "n.d." for no date) the placeholder is
//! used *and* the field is still reported missing; a missing title shows a visible
//! "[no title]". Titles are never re-cased: the student's capitalisation is kept.

use std::collections::HashMap;

pub use csm::{CitationStyle, SourceFields, SourceKind, TextRun};

pub mod exchange;
mod styles;

pub use styles::{figure_credit, figure_label, figure_label_text, label, Part, Rules, StyleDef};

/// A source to cite: its stable key (the source id), kind and fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub key: String,
    pub kind: SourceKind,
    pub fields: SourceFields,
}

/// What a citation points at inside a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Locator {
    /// A page (`"7"`) or a page range (`"7-9"`, `"7–9"`).
    Page(String),
    /// A paragraph number, for sources without pages.
    Paragraph(String),
    /// A section, chapter or other named place.
    Section(String),
}

/// A formatted reference-list entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    pub runs: Vec<TextRun>,
    /// Fields the style needs that are missing, in words (`"publication date"`, `"author"`…).
    pub missing: Vec<String>,
    /// False when the style keeps this kind out of the reference list (APA personal
    /// communications are cited in the text only).
    pub listed: bool,
}

impl Formatted {
    pub fn complete(&self) -> bool {
        self.missing.is_empty()
    }
    pub fn text(&self) -> String {
        plain(&self.runs)
    }
}

/// Plain text of a run list.
pub fn plain(runs: &[TextRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// One reference-list entry with what the text needs to cite it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    /// IEEE's number (order of first citation).
    pub number: Option<u32>,
    pub formatted: Formatted,
    /// "a", "b"… for the same author(s) in the same year (APA, Chicago author-date).
    pub suffix: Option<String>,
}

/// A reference list in one style: sorted (or numbered), with year suffixes assigned, and able to
/// produce the in-text citation for any of its sources.
pub struct Bibliography {
    style: CitationStyle,
    entries: Vec<Entry>,
    by_key: HashMap<String, usize>,
    sources: HashMap<String, Source>,
}

impl Bibliography {
    /// Build the list. For IEEE the given order is the order of first citation and sets the
    /// numbers; every other style sorts by its own rules.
    pub fn new(style: CitationStyle, sources: &[Source]) -> Self {
        let def = StyleDef::of(style);
        let mut order: Vec<&Source> = sources.iter().collect();
        if def.rules.numbered {
            // Keep citation order; drop exact duplicates of a key.
            let mut seen = std::collections::HashSet::new();
            order.retain(|s| seen.insert(s.key.clone()));
        } else {
            order.sort_by_key(|s| (def.rules.sort_key)(s));
        }
        // Year suffixes: the same author list and the same year, in sorted (title) order.
        let mut suffixes: HashMap<String, String> = HashMap::new();
        if def.rules.year_suffixes {
            let mut groups: HashMap<(String, String), Vec<&Source>> = HashMap::new();
            for s in &order {
                if (def.rules.listed)(s.kind) {
                    groups
                        .entry((
                            author_key(&s.fields),
                            styles::year_of(&s.fields).unwrap_or_default(),
                        ))
                        .or_default()
                        .push(s);
                }
            }
            for (_, group) in groups {
                if group.len() > 1 {
                    let mut g = group;
                    g.sort_by_key(|s| sort_title(s.fields.title.as_deref().unwrap_or("")));
                    for (i, s) in g.iter().enumerate() {
                        suffixes.insert(s.key.clone(), letter_suffix(i));
                    }
                }
            }
            // Keep the list in suffix order within a group.
            order.sort_by(|a, b| {
                (def.rules.sort_key)(a)
                    .cmp(&(def.rules.sort_key)(b))
                    .then_with(|| suffixes.get(&a.key).cmp(&suffixes.get(&b.key)))
            });
        }
        let mut entries = Vec::new();
        let mut by_key = HashMap::new();
        let mut n = 0u32;
        for s in order {
            let suffix = suffixes.get(&s.key).cloned();
            let formatted = def.format(s, suffix.as_deref());
            let number = if def.rules.numbered && formatted.listed {
                n += 1;
                Some(n)
            } else {
                None
            };
            by_key.insert(s.key.clone(), entries.len());
            entries.push(Entry {
                key: s.key.clone(),
                number,
                formatted,
                suffix,
            });
        }
        Self {
            style,
            entries,
            by_key,
            // A post with no name is cited in the text by its handle.
            sources: sources
                .iter()
                .map(|s| (s.key.clone(), styles::as_cited(s).into_owned()))
                .collect(),
        }
    }

    pub fn style(&self) -> CitationStyle {
        self.style
    }

    /// The entries in list order (including ones the style does not list; check `listed`).
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.by_key.get(key).map(|i| &self.entries[*i])
    }

    /// The in-text citation for a source: parenthetical, or narrative ("Lindqvist (2024)").
    /// For Chicago notes this is the short note.
    pub fn in_text(&self, key: &str, locator: Option<&Locator>, narrative: bool) -> Option<String> {
        let e = self.entry(key)?;
        let s = self.sources.get(key)?;
        let def = StyleDef::of(self.style);
        Some((def.rules.in_text)(
            s,
            e.suffix.as_deref(),
            e.number,
            locator,
            narrative,
        ))
    }

    /// Chicago notes: the full first note. Other styles: the in-text citation.
    pub fn note(&self, key: &str, locator: Option<&Locator>) -> Option<String> {
        let s = self.sources.get(key)?;
        if self.style == CitationStyle::Chicago17Notes {
            Some(styles::chicago_full_note(s, locator))
        } else {
            self.in_text(key, locator, false)
        }
    }
}

fn letter_suffix(i: usize) -> String {
    // a…z, then aa, ab… (APA does not say; this keeps them unique)
    let mut n = i;
    let mut s = String::new();
    loop {
        s.insert(0, (b'a' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s
}

/// The author list as a comparable key (families and initials), or the title when there is none.
pub(crate) fn author_key(f: &SourceFields) -> String {
    if f.authors.is_empty() {
        return sort_title(f.title.as_deref().unwrap_or(""));
    }
    f.authors
        .iter()
        .map(|a| {
            format!(
                "{} {}",
                a.family.to_lowercase(),
                a.given.clone().unwrap_or_default().to_lowercase()
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Titles sort without a leading article.
pub(crate) fn sort_title(t: &str) -> String {
    let l = t.trim().to_lowercase();
    for a in ["the ", "a ", "an "] {
        if let Some(rest) = l.strip_prefix(a) {
            return rest.to_string();
        }
    }
    l
}

/// Format one source on its own (no year suffix, no numbering). Prefer [`Bibliography`] for lists.
pub fn format(style: CitationStyle, source: &Source) -> Formatted {
    StyleDef::of(style).format(source, None)
}

#[cfg(test)]
mod tests;
