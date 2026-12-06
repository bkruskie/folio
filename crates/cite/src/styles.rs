//! Style definitions: templates per kind of source, the fields each kind needs, and the rules
//! each style applies to names, dates, titles and in-text citations.

use csm::{Author, CitationStyle, SourceFields, SourceKind, TextRun};

use crate::{author_key, sort_title, Formatted, Locator, Source};

/// The building blocks of a reference. Each style decides how a part looks (or that it is
/// absent) for each kind of source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Authors,
    Date,
    Title,
    Container,
    Publisher,
    Retrieved,
    Link,
}

type PartFn = fn(Part, &Source, &Ctx) -> Option<Vec<TextRun>>;
type InTextFn = fn(&Source, Option<&str>, Option<u32>, Option<&Locator>, bool) -> String;

/// A style's rules.
pub struct Rules {
    /// IEEE: entries are numbered in citation order instead of sorted.
    pub numbered: bool,
    /// APA and Chicago author-date: 2024a, 2024b for the same authors in the same year.
    pub year_suffixes: bool,
    /// Which kinds appear in the reference list.
    pub listed: fn(SourceKind) -> bool,
    pub sort_key: fn(&Source) -> String,
    pub in_text: InTextFn,
    pub part: PartFn,
}

/// A style: templates, required fields and rules.
pub struct StyleDef {
    pub style: CitationStyle,
    pub template: fn(SourceKind) -> &'static [Part],
    pub required: fn(SourceKind) -> &'static [&'static str],
    pub rules: Rules,
}

/// What the engine tells a part renderer.
pub struct Ctx<'a> {
    pub suffix: Option<&'a str>,
}

impl StyleDef {
    pub fn of(style: CitationStyle) -> StyleDef {
        match style {
            CitationStyle::Apa7 => apa(),
            CitationStyle::Mla9 => mla(),
            CitationStyle::Chicago17AuthorDate => chicago(false),
            CitationStyle::Chicago17Notes => chicago(true),
            CitationStyle::Ieee => ieee(),
        }
    }

    /// Walk the template; join the parts with spaces; report what is missing.
    pub fn format(&self, s: &Source, suffix: Option<&str>) -> Formatted {
        let ctx = Ctx { suffix };
        let mut runs: Vec<TextRun> = Vec::new();
        let entry = reference_entry(self.style, s, suffix);
        let template: &[Part] = if entry.is_some() {
            &[]
        } else {
            (self.template)(s.kind)
        };
        if let Some(r) = entry {
            for x in r {
                push(&mut runs, &x.text, x.italic);
            }
        }
        for part in template {
            if let Some(r) = (self.rules.part)(*part, s, &ctx) {
                if r.is_empty() {
                    continue;
                }
                if !runs.is_empty() {
                    push(&mut runs, " ", false);
                }
                for x in r {
                    push(&mut runs, &x.text, x.italic);
                }
            }
        }
        let missing = (self.required)(s.kind)
            .iter()
            .filter(|n| !has(&s.fields, n))
            .map(|n| label(n).to_string())
            .collect();
        Formatted {
            runs,
            missing,
            listed: (self.rules.listed)(s.kind),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Shared helpers

fn push(runs: &mut Vec<TextRun>, text: &str, italic: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut() {
        if last.italic == italic {
            last.text.push_str(text);
            return;
        }
    }
    runs.push(TextRun {
        text: text.to_string(),
        italic,
    });
}

/// A small builder for rich text.
#[derive(Default)]
struct R(Vec<TextRun>);
impl R {
    fn t(mut self, s: &str) -> Self {
        push(&mut self.0, s, false);
        self
    }
    fn i(mut self, s: &str) -> Self {
        push(&mut self.0, s, true);
        self
    }
    fn done(self) -> Option<Vec<TextRun>> {
        Some(self.0)
    }
}

fn has(f: &SourceFields, name: &str) -> bool {
    match name {
        "authors" => !f.authors.is_empty(),
        "title" => f.title.is_some(),
        "issued" => f.issued.is_some(),
        "container_title" => f.container_title.is_some(),
        "publisher" => f.publisher.is_some(),
        "volume" => f.volume.is_some(),
        "issue" => f.issue.is_some(),
        "pages" => f.pages.is_some(),
        "doi" => f.doi.is_some(),
        "isbn" => f.isbn.is_some(),
        "url" => f.url.is_some() || f.doi.is_some(),
        "retrieved" => f.retrieved.is_some(),
        "handle" => f.handle.is_some(),
        _ => true,
    }
}

/// Field names in words (the same words the research store uses).
pub fn label(name: &str) -> &'static str {
    match name {
        "title" => "title",
        "authors" => "author",
        "issued" => "publication date",
        "container_title" => "journal, book or site name",
        "publisher" => "publisher",
        "volume" => "volume",
        "issue" => "issue",
        "pages" => "page range",
        "doi" => "DOI",
        "isbn" => "ISBN",
        "url" => "web address",
        "retrieved" => "date retrieved",
        "handle" => "account handle",
        _ => "field",
    }
}

/// A sentence ends with one full stop (or the title's own ? or !).
fn period(s: &str) -> String {
    let t = s.trim_end();
    if t.ends_with(['.', '?', '!']) {
        t.to_string()
    } else {
        format!("{t}.")
    }
}

/// Inside closing quotation marks, ? and ! stay and nothing is added; otherwise `p` is added.
fn quoted(title: &str, p: &str) -> String {
    let t = title.trim_end();
    if t.ends_with(['?', '!']) {
        format!("\u{201C}{t}\u{201D}")
    } else {
        format!("\u{201C}{t}{p}\u{201D}")
    }
}

fn title_or_placeholder(f: &SourceFields) -> String {
    f.title.clone().unwrap_or_else(|| "[no title]".into())
}

/// Page ranges use an en dash.
pub fn pages(p: &str) -> String {
    p.replace("--", "\u{2013}").replace('-', "\u{2013}")
}

fn is_range(p: &str) -> bool {
    p.contains(['-', '\u{2013}', ','])
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MLA_MONTHS: [&str; 12] = [
    "Jan.", "Feb.", "Mar.", "Apr.", "May", "June", "July", "Aug.", "Sept.", "Oct.", "Nov.", "Dec.",
];
const IEEE_MONTHS: [&str; 12] = [
    "Jan.", "Feb.", "Mar.", "Apr.", "May", "Jun.", "Jul.", "Aug.", "Sep.", "Oct.", "Nov.", "Dec.",
];

/// (year, month 1–12, day)
fn date_parts(d: &str) -> Option<(String, Option<usize>, Option<u32>)> {
    let mut it = d.split('-');
    let y = it.next()?.to_string();
    if y.len() != 4 || !y.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let m = it
        .next()
        .and_then(|m| m.parse::<usize>().ok())
        .filter(|m| (1..=12).contains(m));
    let day = it.next().and_then(|d| d.parse::<u32>().ok());
    Some((y, m, day))
}

pub(crate) fn year_of(f: &SourceFields) -> Option<String> {
    f.issued.as_deref().and_then(date_parts).map(|(y, _, _)| y)
}

/// "March 7, 2024" / "March 2024" / "2024"
fn us_date(d: &str) -> String {
    match date_parts(d) {
        Some((y, Some(m), Some(day))) => format!("{} {day}, {y}", MONTHS[m - 1]),
        Some((y, Some(m), None)) => format!("{} {y}", MONTHS[m - 1]),
        Some((y, None, _)) => y,
        None => d.to_string(),
    }
}

/// "7 Mar. 2024"
fn mla_date(d: &str) -> String {
    match date_parts(d) {
        Some((y, Some(m), Some(day))) => format!("{day} {} {y}", MLA_MONTHS[m - 1]),
        Some((y, Some(m), None)) => format!("{} {y}", MLA_MONTHS[m - 1]),
        Some((y, None, _)) => y,
        None => d.to_string(),
    }
}

/// "Mar. 7, 2024"
fn ieee_date(d: &str) -> String {
    match date_parts(d) {
        Some((y, Some(m), Some(day))) => format!("{} {day}, {y}", IEEE_MONTHS[m - 1]),
        Some((y, Some(m), None)) => format!("{} {y}", IEEE_MONTHS[m - 1]),
        Some((y, None, _)) => y,
        None => d.to_string(),
    }
}

/// "Anna Maria" → "A. M."; "Jean-Paul" → "J.-P."; "A." stays "A.".
pub fn initials(given: &str) -> String {
    given
        .split_whitespace()
        .map(|tok| {
            tok.split('-')
                .filter_map(|p| {
                    p.chars()
                        .find(|c| c.is_alphabetic())
                        .map(|c| format!("{}.", c.to_uppercase()))
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn org(a: &Author) -> bool {
    a.given.is_none()
}
/// "Lindqvist, A." (organisations as written)
fn inverted_initials(a: &Author) -> String {
    match &a.given {
        Some(g) if !g.trim().is_empty() => format!("{}, {}", a.family, initials(g)),
        _ => a.family.clone(),
    }
}
/// "Lindqvist, Anna"
fn inverted_full(a: &Author) -> String {
    match &a.given {
        Some(g) if !g.trim().is_empty() => format!("{}, {}", a.family, g.trim()),
        _ => a.family.clone(),
    }
}
/// "Anna Lindqvist"
fn natural(a: &Author) -> String {
    match &a.given {
        Some(g) if !g.trim().is_empty() => format!("{} {}", g.trim(), a.family),
        _ => a.family.clone(),
    }
}
/// "A. Lindqvist"
fn initials_first(a: &Author) -> String {
    match &a.given {
        Some(g) if !g.trim().is_empty() => format!("{} {}", initials(g), a.family),
        _ => a.family.clone(),
    }
}

/// "A, B, and C" (with `and`), or "A and B".
fn series(names: &[String], and: &str, serial_comma: bool) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} {and} {}", names[0], names[1]),
        n => {
            let head = names[..n - 1].join(", ");
            let comma = if serial_comma { "," } else { "" };
            format!("{head}{comma} {and} {}", names[n - 1])
        }
    }
}

fn standalone(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Book | SourceKind::Report | SourceKind::WebPage | SourceKind::Image | SourceKind::Other
    )
}

fn doi_url(doi: &str) -> String {
    format!("https://doi.org/{doi}")
}

fn loc_apa(l: &Locator) -> String {
    match l {
        Locator::Page(p) if is_range(p) => format!("pp. {}", pages(p)),
        Locator::Page(p) => format!("p. {p}"),
        Locator::Paragraph(p) => format!("para. {p}"),
        Locator::Section(s) => s.clone(),
    }
}

fn date_key(f: &SourceFields) -> String {
    // No date sorts before dated works by the same author (APA 9.47).
    f.issued
        .clone()
        .map(|d| format!("1{d}"))
        .unwrap_or_else(|| "0".into())
}

fn default_sort(s: &Source) -> String {
    format!(
        "{}\u{1}{}\u{1}{}",
        author_key(&s.fields),
        date_key(&s.fields),
        sort_title(s.fields.title.as_deref().unwrap_or(""))
    )
}

// ---------------------------------------------------------------------------------------------
// APA 7

fn apa() -> StyleDef {
    use Part::*;
    StyleDef {
        style: CitationStyle::Apa7,
        template: |k| match k {
            SourceKind::Personal => &[Authors, Date],
            _ => &[Authors, Date, Title, Container, Publisher, Link],
        },
        required: |k| match k {
            SourceKind::JournalArticle => &["authors", "issued", "title", "container_title", "volume"],
            SourceKind::Book => &["authors", "issued", "title", "publisher"],
            SourceKind::BookChapter => &[
                "authors",
                "issued",
                "title",
                "container_title",
                "publisher",
                "pages",
            ],
            SourceKind::Report => &["authors", "issued", "title", "publisher"],
            SourceKind::WebPage => &["authors", "issued", "title", "url"],
            SourceKind::Image => &["authors", "issued", "title"],
            SourceKind::Personal => &["authors", "issued"],
            SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry => &["title", "container_title"],
            SourceKind::SocialPost => SOCIAL_REQUIRED,
            SourceKind::Other => &["authors", "issued", "title"],
        },
        rules: Rules {
            numbered: false,
            year_suffixes: true,
            listed: |k| k != SourceKind::Personal,
            sort_key: default_sort,
            in_text: apa_in_text,
            part: apa_part,
        },
    }
}

fn apa_authors(list: &[Author]) -> String {
    let names: Vec<String> = list.iter().map(inverted_initials).collect();
    let s = match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2..=20 => format!(
            "{}, & {}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
        // 21 or more: the first 19, an ellipsis, then the last.
        n => format!("{}, . . . {}", names[..19].join(", "), names[n - 1]),
    };
    period(&s)
}

fn apa_title(s: &Source) -> Vec<TextRun> {
    let t = title_or_placeholder(&s.fields);
    let mut r = R::default();
    if standalone(s.kind) {
        r = r.i(t.trim_end_matches('.'));
        if s.kind == SourceKind::Image {
            r = r.t(" [Image]");
        }
        let ends = t.trim_end().ends_with(['?', '!']);
        r = r.t(if ends { "" } else { "." });
    } else {
        r = r.t(&period(&t));
    }
    r.0
}

fn apa_part(p: Part, s: &Source, ctx: &Ctx) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    let no_author = f.authors.is_empty();
    match p {
        Part::Authors if no_author => Some(apa_title(s)), // the title moves to the author position
        Part::Authors => R::default().t(&apa_authors(&f.authors)).done(),
        Part::Date => {
            let suffix = ctx.suffix.unwrap_or("");
            let d = match f.issued.as_deref().and_then(date_parts) {
                // Web pages and other dated works keep month and day; journals and books the year.
                Some((y, Some(m), day)) if matches!(s.kind, SourceKind::WebPage | SourceKind::Personal) => {
                    match day {
                        Some(day) => format!("({y}{suffix}, {} {day}).", MONTHS[m - 1]),
                        None => format!("({y}{suffix}, {}).", MONTHS[m - 1]),
                    }
                }
                Some((y, _, _)) => format!("({y}{suffix})."),
                None if suffix.is_empty() => "(n.d.).".into(),
                None => format!("(n.d.-{suffix})."),
            };
            R::default().t(&d).done()
        }
        Part::Title if no_author => None,
        Part::Title => Some(apa_title(s)),
        Part::Container => match s.kind {
            SourceKind::JournalArticle => {
                let j = f.container_title.as_deref()?;
                let mut r = R::default().i(j);
                if let Some(v) = &f.volume {
                    r = r.i(&format!(", {v}"));
                }
                if let Some(i) = &f.issue {
                    r = r.t(&format!("({i})"));
                }
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(", {}", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::BookChapter => {
                let b = f.container_title.as_deref()?;
                let mut r = R::default().t("In ").i(b);
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(" (pp. {})", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::WebPage => {
                let site = f.container_title.as_deref()?;
                // The site name is left out when it is the same as the (organisation) author.
                if f.authors.len() == 1
                    && org(&f.authors[0])
                    && f.authors[0].family.eq_ignore_ascii_case(site)
                {
                    return None;
                }
                R::default().t(&period(site)).done()
            }
            _ => None,
        },
        Part::Publisher => {
            if !matches!(
                s.kind,
                SourceKind::Book
                    | SourceKind::BookChapter
                    | SourceKind::Report
                    | SourceKind::Image
                    | SourceKind::Other
            ) {
                return None;
            }
            let p = f.publisher.as_deref()?;
            // A publisher that is also the author is not repeated.
            if f.authors.len() == 1 && org(&f.authors[0]) && f.authors[0].family.eq_ignore_ascii_case(p) {
                return None;
            }
            R::default().t(&period(p)).done()
        }
        Part::Retrieved => None,
        Part::Link => {
            if let Some(d) = &f.doi {
                return R::default().t(&doi_url(d)).done();
            }
            let u = f.url.as_deref()?;
            // A retrieval date only for undated pages that may change (APA 9.16).
            if f.issued.is_none() {
                if let Some(r) = &f.retrieved {
                    return R::default()
                        .t(&format!("Retrieved {}, from {u}", us_date(r)))
                        .done();
                }
            }
            R::default().t(u).done()
        }
    }
}

fn apa_names_in_text(s: &Source, narrative: bool) -> String {
    let a = &s.fields.authors;
    match a.len() {
        0 => {
            let t = title_or_placeholder(&s.fields);
            if standalone(s.kind) {
                t
            } else {
                format!("\u{201C}{t}\u{201D}")
            }
        }
        1 => a[0].family.clone(),
        2 => format!(
            "{} {} {}",
            a[0].family,
            if narrative { "and" } else { "&" },
            a[1].family
        ),
        _ => format!("{} et al.", a[0].family),
    }
}

fn apa_in_text(
    s: &Source,
    suffix: Option<&str>,
    _n: Option<u32>,
    loc: Option<&Locator>,
    narrative: bool,
) -> String {
    let f = &s.fields;
    if s.kind == SourceKind::Personal {
        let who = f.authors.first().map(|a| match &a.given {
            Some(g) => format!("{} {}", initials(g), a.family),
            None => a.family.clone(),
        });
        let who = who.unwrap_or_else(|| "[no author]".into());
        let when = f.issued.as_deref().map(us_date).unwrap_or_else(|| "n.d.".into());
        return if narrative {
            format!("{who} (personal communication, {when})")
        } else {
            format!("({who}, personal communication, {when})")
        };
    }
    let names = apa_names_in_text(s, narrative);
    let suffix = suffix.unwrap_or("");
    let date = match year_of(f) {
        Some(y) => format!("{y}{suffix}"),
        None if suffix.is_empty() => "n.d.".into(),
        None => format!("n.d.-{suffix}"),
    };
    let loc = loc.map(|l| format!(", {}", loc_apa(l))).unwrap_or_default();
    if narrative {
        format!("{names} ({date}{loc})")
    } else {
        format!("({names}, {date}{loc})")
    }
}

// ---------------------------------------------------------------------------------------------
// MLA 9

fn mla() -> StyleDef {
    use Part::*;
    StyleDef {
        style: CitationStyle::Mla9,
        template: |_| &[Authors, Title, Container, Link, Retrieved],
        required: |k| match k {
            SourceKind::JournalArticle => &["authors", "title", "container_title", "issued"],
            SourceKind::Book => &["authors", "title", "publisher", "issued"],
            SourceKind::BookChapter => &[
                "authors",
                "title",
                "container_title",
                "publisher",
                "issued",
                "pages",
            ],
            SourceKind::Report => &["authors", "title", "publisher", "issued"],
            SourceKind::WebPage => &["title", "container_title", "url"],
            SourceKind::Image => &["authors", "title"],
            SourceKind::Personal => &["authors", "issued"],
            SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry => &["title", "container_title"],
            SourceKind::SocialPost => SOCIAL_REQUIRED,
            SourceKind::Other => &["authors", "title"],
        },
        rules: Rules {
            numbered: false,
            year_suffixes: false,
            listed: |_| true,
            sort_key: |s| {
                format!(
                    "{}\u{1}{}",
                    author_key(&s.fields),
                    sort_title(s.fields.title.as_deref().unwrap_or(""))
                )
            },
            in_text: mla_in_text,
            part: mla_part,
        },
    }
}

fn mla_url(u: &str) -> String {
    u.trim_start_matches("https://")
        .trim_start_matches("http://")
        .to_string()
}

fn mla_part(p: Part, s: &Source, _ctx: &Ctx) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    match p {
        Part::Authors => {
            let a = &f.authors;
            let s = match a.len() {
                0 => return None,
                1 => inverted_full(&a[0]),
                2 => format!("{}, and {}", inverted_full(&a[0]), natural(&a[1])),
                _ => format!("{}, et al", inverted_full(&a[0])),
            };
            R::default().t(&period(&s)).done()
        }
        Part::Title => {
            let t = title_or_placeholder(f);
            if standalone(s.kind) && s.kind != SourceKind::WebPage {
                let ends = t.trim_end().ends_with(['?', '!']);
                R::default()
                    .i(t.trim_end_matches('.'))
                    .t(if ends { "" } else { "." })
                    .done()
            } else {
                R::default().t(&quoted(&t, ".")).done()
            }
        }
        Part::Container => {
            // MLA's container: the elements after the title, separated by commas, ending in a period.
            let mut items: Vec<(String, bool)> = Vec::new();
            match s.kind {
                SourceKind::JournalArticle | SourceKind::BookChapter | SourceKind::WebPage => {
                    if let Some(c) = &f.container_title {
                        items.push((c.clone(), true));
                    }
                }
                _ => {}
            }
            if let Some(v) = &f.volume {
                items.push((format!("vol. {v}"), false));
            }
            if let Some(i) = &f.issue {
                items.push((format!("no. {i}"), false));
            }
            if matches!(
                s.kind,
                SourceKind::Book | SourceKind::BookChapter | SourceKind::Report | SourceKind::Other
            ) {
                if let Some(p) = &f.publisher {
                    items.push((p.clone(), false));
                }
            }
            if let Some(d) = &f.issued {
                items.push((mla_date(d), false));
            }
            if let Some(pg) = &f.pages {
                if matches!(s.kind, SourceKind::JournalArticle | SourceKind::BookChapter) {
                    let pre = if is_range(pg) { "pp." } else { "p." };
                    items.push((format!("{pre} {}", pages(pg)), false));
                }
            }
            if items.is_empty() {
                return None;
            }
            let mut r = R::default();
            for (k, (text, it)) in items.iter().enumerate() {
                if k > 0 {
                    r = r.t(", ");
                }
                r = if *it { r.i(text) } else { r.t(text) };
            }
            r.t(".").done()
        }
        Part::Link => {
            if let Some(d) = &f.doi {
                return R::default().t(&period(&doi_url(d))).done();
            }
            f.url
                .as_deref()
                .and_then(|u| R::default().t(&period(&mla_url(u))).done())
        }
        Part::Retrieved => {
            // An access date only for undated web sources.
            if f.issued.is_some() || f.url.is_none() {
                return None;
            }
            f.retrieved
                .as_deref()
                .and_then(|r| R::default().t(&format!("Accessed {}.", mla_date(r))).done())
        }
        Part::Date | Part::Publisher => None,
    }
}

fn mla_in_text(
    s: &Source,
    _suffix: Option<&str>,
    _n: Option<u32>,
    loc: Option<&Locator>,
    narrative: bool,
) -> String {
    let a = &s.fields.authors;
    let names = match a.len() {
        0 => {
            let t = title_or_placeholder(&s.fields);
            if standalone(s.kind) && s.kind != SourceKind::WebPage {
                t
            } else {
                format!("\u{201C}{t}\u{201D}")
            }
        }
        1 => a[0].family.clone(),
        2 => format!("{} and {}", a[0].family, a[1].family),
        _ => format!("{} et al.", a[0].family),
    };
    let loc = loc.map(|l| match l {
        Locator::Page(p) => pages(p),
        Locator::Paragraph(p) => format!("par. {p}"),
        Locator::Section(x) => x.clone(),
    });
    match (narrative, loc) {
        (true, Some(l)) => format!("{names} ({l})"),
        (true, None) => names,
        (false, Some(l)) => format!("({names} {l})"),
        (false, None) => format!("({names})"),
    }
}

// ---------------------------------------------------------------------------------------------
// Chicago 17 (author-date, and notes and bibliography)

fn chicago(notes: bool) -> StyleDef {
    use Part::*;
    StyleDef {
        style: if notes {
            CitationStyle::Chicago17Notes
        } else {
            CitationStyle::Chicago17AuthorDate
        },
        template: if notes {
            |_| &[Authors, Title, Container, Publisher, Retrieved, Link]
        } else {
            |_| &[Authors, Date, Title, Container, Publisher, Retrieved, Link]
        },
        required: |k| match k {
            SourceKind::JournalArticle => &["authors", "issued", "title", "container_title", "volume"],
            SourceKind::Book => &["authors", "issued", "title", "publisher"],
            SourceKind::BookChapter => &[
                "authors",
                "issued",
                "title",
                "container_title",
                "publisher",
                "pages",
            ],
            SourceKind::Report => &["authors", "issued", "title", "publisher"],
            SourceKind::WebPage => &["title", "container_title", "url"],
            SourceKind::Image => &["authors", "title"],
            SourceKind::Personal => &["authors", "issued"],
            SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry => &["title", "container_title"],
            SourceKind::SocialPost => SOCIAL_REQUIRED,
            SourceKind::Other => &["authors", "title"],
        },
        rules: Rules {
            numbered: false,
            year_suffixes: !notes,
            listed: |k| k != SourceKind::Personal,
            sort_key: default_sort,
            in_text: if notes {
                chicago_short_note
            } else {
                chicago_in_text
            },
            part: if notes {
                chicago_notes_part
            } else {
                chicago_ad_part
            },
        },
    }
}

fn chicago_authors(a: &[Author]) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for (k, x) in a.iter().enumerate() {
        names.push(if k == 0 { inverted_full(x) } else { natural(x) });
    }
    let s = match names.len() {
        0 => return None,
        1 => names[0].clone(),
        2 => format!("{}, and {}", names[0], names[1]),
        3..=10 => series(&names, "and", true),
        // More than ten: the first seven, then et al. (CMOS 14.76).
        _ => format!("{}, et al", names[..7].join(", ")),
    };
    Some(period(&s))
}

fn chicago_title(s: &Source) -> Vec<TextRun> {
    let t = title_or_placeholder(&s.fields);
    if standalone(s.kind) && s.kind != SourceKind::WebPage {
        let ends = t.trim_end().ends_with(['?', '!']);
        R::default()
            .i(t.trim_end_matches('.'))
            .t(if ends { "" } else { "." })
            .0
    } else {
        R::default().t(&quoted(&t, ".")).0
    }
}

fn chicago_ad_part(p: Part, s: &Source, ctx: &Ctx) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    match p {
        Part::Authors => chicago_authors(&f.authors).and_then(|a| R::default().t(&a).done()),
        Part::Date => {
            let suffix = ctx.suffix.unwrap_or("");
            let d = match year_of(f) {
                Some(y) => format!("{y}{suffix}."),
                None => format!("n.d.{suffix}"),
            };
            R::default().t(&d).done()
        }
        Part::Title => Some(chicago_title(s)),
        Part::Container => match s.kind {
            SourceKind::JournalArticle => {
                let j = f.container_title.as_deref()?;
                let mut r = R::default().i(j);
                if let Some(v) = &f.volume {
                    r = r.t(&format!(" {v}"));
                }
                if let Some(i) = &f.issue {
                    r = r.t(&format!(" ({i})"));
                }
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(": {}", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::BookChapter => {
                let b = f.container_title.as_deref()?;
                let mut r = R::default().t("In ").i(b);
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(", {}", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::WebPage => {
                let mut r = R::default();
                if let Some(site) = &f.container_title {
                    r = r.t(&period(site));
                }
                if let Some(d) = &f.issued {
                    if date_parts(d).is_some_and(|(_, m, _)| m.is_some()) {
                        r = r.t(&format!(" {}.", us_date(d)));
                    }
                }
                let v = r.0;
                (!v.is_empty()).then_some(v)
            }
            _ => None,
        },
        Part::Publisher => chicago_publisher(s, false),
        Part::Retrieved => chicago_accessed(f),
        Part::Link => chicago_link(f),
    }
}

fn chicago_publisher(s: &Source, with_year: bool) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    if !matches!(
        s.kind,
        SourceKind::Book | SourceKind::BookChapter | SourceKind::Report | SourceKind::Other
    ) {
        return None;
    }
    let p = f.publisher.as_deref();
    let y = if with_year {
        Some(year_of(f).unwrap_or_else(|| "n.d.".into()))
    } else {
        None
    };
    let text = match (p, y) {
        (Some(p), Some(y)) => format!("{p}, {y}."),
        (Some(p), None) => period(p),
        (None, Some(y)) => format!("{y}."),
        (None, None) => return None,
    };
    R::default().t(&text).done()
}

fn chicago_accessed(f: &SourceFields) -> Option<Vec<TextRun>> {
    if f.issued.is_some() || f.url.is_none() {
        return None;
    }
    f.retrieved
        .as_deref()
        .and_then(|r| R::default().t(&format!("Accessed {}.", us_date(r))).done())
}

fn chicago_link(f: &SourceFields) -> Option<Vec<TextRun>> {
    if let Some(d) = &f.doi {
        return R::default().t(&period(&doi_url(d))).done();
    }
    f.url.as_deref().and_then(|u| R::default().t(&period(u)).done())
}

fn chicago_notes_part(p: Part, s: &Source, _ctx: &Ctx) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    match p {
        Part::Authors => chicago_authors(&f.authors).and_then(|a| R::default().t(&a).done()),
        Part::Title => Some(chicago_title(s)),
        Part::Container => match s.kind {
            SourceKind::JournalArticle => {
                let j = f.container_title.as_deref()?;
                let mut r = R::default().i(j);
                if let Some(v) = &f.volume {
                    r = r.t(&format!(" {v}"));
                }
                if let Some(i) = &f.issue {
                    r = r.t(&format!(", no. {i}"));
                }
                r = r.t(&format!(" ({})", year_of(f).unwrap_or_else(|| "n.d.".into())));
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(": {}", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::BookChapter => {
                let b = f.container_title.as_deref()?;
                let mut r = R::default().t("In ").i(b);
                if let Some(pg) = &f.pages {
                    r = r.t(&format!(", {}", pages(pg)));
                }
                r.t(".").done()
            }
            SourceKind::WebPage => {
                let mut r = R::default();
                if let Some(site) = &f.container_title {
                    r = r.t(&period(site));
                }
                if let Some(d) = &f.issued {
                    r = r.t(&format!(" {}.", us_date(d)));
                }
                let v = r.0;
                (!v.is_empty()).then_some(v)
            }
            _ => None,
        },
        Part::Publisher => chicago_publisher(s, true),
        Part::Retrieved => chicago_accessed(f),
        Part::Link => chicago_link(f),
        Part::Date => None,
    }
}

fn chicago_names_in_text(a: &[Author]) -> Option<String> {
    let fam: Vec<String> = a.iter().map(|x| x.family.clone()).collect();
    match fam.len() {
        0 => None,
        1..=3 => Some(series(&fam, "and", true)),
        _ => Some(format!("{} et al.", fam[0])),
    }
}

fn chicago_loc(l: &Locator) -> String {
    match l {
        Locator::Page(p) => pages(p),
        Locator::Paragraph(p) => format!("para. {p}"),
        Locator::Section(x) => x.clone(),
    }
}

fn chicago_in_text(
    s: &Source,
    suffix: Option<&str>,
    _n: Option<u32>,
    loc: Option<&Locator>,
    narrative: bool,
) -> String {
    let f = &s.fields;
    let names = chicago_names_in_text(&f.authors).unwrap_or_else(|| {
        let t = title_or_placeholder(f);
        if standalone(s.kind) && s.kind != SourceKind::WebPage {
            t
        } else {
            format!("\u{201C}{t}\u{201D}")
        }
    });
    let suffix = suffix.unwrap_or("");
    let date = year_of(f)
        .map(|y| format!("{y}{suffix}"))
        .unwrap_or_else(|| format!("n.d.{suffix}"));
    let loc = loc.map(|l| format!(", {}", chicago_loc(l))).unwrap_or_default();
    if narrative {
        format!("{names} ({date}{loc})")
    } else {
        format!("({names} {date}{loc})")
    }
}

/// Chicago short title: up to four words, without a subtitle.
fn short_title(t: &str) -> String {
    let main = t.split(':').next().unwrap_or(t).trim();
    main.split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches([',', '.'])
        .to_string()
}

fn chicago_short_note(
    s: &Source,
    _suffix: Option<&str>,
    _n: Option<u32>,
    loc: Option<&Locator>,
    _narrative: bool,
) -> String {
    let f = &s.fields;
    let title = short_title(&title_or_placeholder(f));
    let t = if standalone(s.kind) && s.kind != SourceKind::WebPage {
        title
    } else {
        format!("\u{201C}{title}\u{201D}")
    };
    let who = match f.authors.len() {
        0 => None,
        1 => Some(f.authors[0].family.clone()),
        2 => Some(format!("{} and {}", f.authors[0].family, f.authors[1].family)),
        3 => Some(series(
            &f.authors.iter().map(|a| a.family.clone()).collect::<Vec<_>>(),
            "and",
            true,
        )),
        _ => Some(format!("{} et al.", f.authors[0].family)),
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(w) = who {
        parts.push(w);
    }
    parts.push(t);
    if let Some(l) = loc {
        parts.push(chicago_loc(l));
    }
    // A quoted title takes the comma inside the closing quotation mark.
    let mut out = String::new();
    for (k, p) in parts.iter().enumerate() {
        if k > 0 {
            if out.ends_with('\u{201D}') {
                out.pop();
                out.push_str(",\u{201D} ");
            } else {
                out.push_str(", ");
            }
        }
        out.push_str(p);
    }
    if out.ends_with('\u{201D}') {
        out.pop();
        out.push_str(".\u{201D}");
    } else {
        out.push('.');
    }
    out
}

/// Chicago's full first note (plain text; titles are not italicised in plain text).
pub fn chicago_full_note(s: &Source, loc: Option<&Locator>) -> String {
    if let Some(n) = chicago_entry_note(s, loc) {
        return n;
    }
    let f = &s.fields;
    let names: Vec<String> = f.authors.iter().map(natural).collect();
    let who = match names.len() {
        0 => None,
        1..=3 => Some(series(&names, "and", true)),
        _ => Some(format!("{} et al.", names[0])),
    };
    let title = title_or_placeholder(f);
    let mut out = String::new();
    if let Some(w) = who {
        out.push_str(&w);
        out.push_str(", ");
    }
    let year = year_of(f).unwrap_or_else(|| "n.d.".into());
    match s.kind {
        SourceKind::JournalArticle => {
            out.push_str(&format!("\u{201C}{title},\u{201D} "));
            if let Some(j) = &f.container_title {
                out.push_str(j);
            }
            if let Some(v) = &f.volume {
                out.push_str(&format!(" {v}"));
            }
            if let Some(i) = &f.issue {
                out.push_str(&format!(", no. {i}"));
            }
            out.push_str(&format!(" ({year})"));
            if let Some(l) = loc {
                out.push_str(&format!(": {}", chicago_loc(l)));
            }
        }
        SourceKind::WebPage => {
            out.push_str(&format!("\u{201C}{title},\u{201D} "));
            if let Some(site) = &f.container_title {
                out.push_str(site);
            }
            if let Some(d) = &f.issued {
                out.push_str(&format!(", {}", us_date(d)));
            }
        }
        _ => {
            out.push_str(&title);
            let pubr = f
                .publisher
                .clone()
                .map(|p| format!("{p}, {year}"))
                .unwrap_or(year);
            out.push_str(&format!(" ({pubr})"));
            if let Some(l) = loc {
                out.push_str(&format!(", {}", chicago_loc(l)));
            }
        }
    }
    if let Some(d) = &f.doi {
        out.push_str(&format!(", {}", doi_url(d)));
    } else if let Some(u) = &f.url {
        out.push_str(&format!(", {u}"));
    }
    out.push('.');
    out
}

// ---------------------------------------------------------------------------------------------
// IEEE

fn ieee() -> StyleDef {
    use Part::*;
    StyleDef {
        style: CitationStyle::Ieee,
        template: |_| &[Authors, Title, Container, Link],
        required: |k| match k {
            SourceKind::JournalArticle => &["authors", "title", "container_title", "issued"],
            SourceKind::Book => &["authors", "title", "publisher", "issued"],
            SourceKind::BookChapter => &[
                "authors",
                "title",
                "container_title",
                "publisher",
                "issued",
                "pages",
            ],
            SourceKind::Report => &["authors", "title", "publisher", "issued"],
            SourceKind::WebPage => &["title", "url", "retrieved"],
            SourceKind::Image => &["title"],
            SourceKind::Personal => &["authors", "issued"],
            SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry => &["title", "container_title"],
            SourceKind::SocialPost => SOCIAL_REQUIRED,
            SourceKind::Other => &["authors", "title", "issued"],
        },
        rules: Rules {
            numbered: true,
            year_suffixes: false,
            listed: |_| true,
            sort_key: |s| s.key.clone(),
            in_text: ieee_in_text,
            part: ieee_part,
        },
    }
}

fn ieee_authors(a: &[Author]) -> Option<String> {
    let names: Vec<String> = a.iter().map(initials_first).collect();
    match names.len() {
        0 => None,
        1..=6 => Some(series(&names, "and", true)),
        _ => Some(format!("{} et al.", names[0])),
    }
}

/// Whether anything follows the container (a DOI or URL), which decides its last punctuation.
fn ieee_link_follows(f: &SourceFields) -> bool {
    f.doi.is_some() || f.url.is_some()
}

fn ieee_part(p: Part, s: &Source, _ctx: &Ctx) -> Option<Vec<TextRun>> {
    let f = &s.fields;
    let web = s.kind == SourceKind::WebPage;
    match p {
        Part::Authors => {
            let a = ieee_authors(&f.authors)?;
            let a = if web { period(&a) } else { format!("{a},") };
            R::default().t(&a).done()
        }
        Part::Title => {
            let t = title_or_placeholder(f);
            match s.kind {
                SourceKind::Book | SourceKind::Image => {
                    let ends = t.trim_end().ends_with(['?', '!']);
                    R::default()
                        .i(t.trim_end_matches('.'))
                        .t(if ends { "" } else { "." })
                        .done()
                }
                _ if web => R::default().t(&quoted(&t, ".")).done(),
                _ => R::default().t(&quoted(&t, ",")).done(),
            }
        }
        Part::Container => {
            let follows = ieee_link_follows(f);
            let end = if follows && !web { "," } else { "." };
            let date = f.issued.as_deref().map(ieee_date);
            let mut items: Vec<(String, bool)> = Vec::new();
            match s.kind {
                SourceKind::JournalArticle => {
                    if let Some(j) = &f.container_title {
                        items.push((j.clone(), true));
                    }
                    if let Some(v) = &f.volume {
                        items.push((format!("vol. {v}"), false));
                    }
                    if let Some(i) = &f.issue {
                        items.push((format!("no. {i}"), false));
                    }
                    if let Some(pg) = &f.pages {
                        let pre = if is_range(pg) { "pp." } else { "p." };
                        items.push((format!("{pre} {}", pages(pg)), false));
                    }
                    items.push((date.unwrap_or_else(|| "n.d.".into()), false));
                }
                SourceKind::BookChapter => {
                    if let Some(b) = &f.container_title {
                        items.push((format!("in {b}"), false));
                    }
                    if let Some(p) = &f.publisher {
                        items.push((p.clone(), false));
                    }
                    items.push((year_of(f).unwrap_or_else(|| "n.d.".into()), false));
                    if let Some(pg) = &f.pages {
                        let pre = if is_range(pg) { "pp." } else { "p." };
                        items.push((format!("{pre} {}", pages(pg)), false));
                    }
                }
                SourceKind::WebPage => {
                    if let Some(site) = &f.container_title {
                        return R::default().t(&period(site)).done();
                    }
                    return None;
                }
                _ => {
                    if let Some(p) = &f.publisher {
                        items.push((p.clone(), false));
                    }
                    items.push((year_of(f).unwrap_or_else(|| "n.d.".into()), false));
                }
            }
            let mut r = R::default();
            for (k, (text, it)) in items.iter().enumerate() {
                if k > 0 {
                    r = r.t(", ");
                }
                if *it {
                    // "in Book" keeps "in" roman and the book italic.
                    r = r.i(text);
                } else if let Some(book) = text.strip_prefix("in ") {
                    r = r.t("in ").i(book);
                } else {
                    r = r.t(text);
                }
            }
            r.t(end).done()
        }
        Part::Link => {
            if web {
                let u = f.url.as_deref()?;
                let acc = f
                    .retrieved
                    .as_deref()
                    .map(|r| format!(" (accessed {})", ieee_date(r)))
                    .unwrap_or_default();
                return R::default().t(&format!("{u}{acc}.")).done();
            }
            if let Some(d) = &f.doi {
                return R::default().t(&format!("doi: {d}.")).done();
            }
            f.url
                .as_deref()
                .and_then(|u| R::default().t(&format!("[Online]. Available: {u}")).done())
        }
        Part::Date | Part::Publisher | Part::Retrieved => None,
    }
}

fn ieee_in_text(
    _s: &Source,
    _suffix: Option<&str>,
    n: Option<u32>,
    loc: Option<&Locator>,
    _narrative: bool,
) -> String {
    let n = n.map(|n| n.to_string()).unwrap_or_else(|| "?".into());
    match loc {
        Some(l) => format!("[{n}, {}]", loc_apa(l)),
        None => format!("[{n}]"),
    }
}

// ---------------------------------------------------------------------------------------------
// Figures: the label and the credit line under a reproduced figure

/// A figure's label in the style: "Figure 1" (APA 7, Chicago), "Fig. 1." (MLA 9, IEEE).
/// APA prints it bold on its own line above the figure; the others start the caption with it.
pub fn figure_label(style: CitationStyle, number: u32) -> String {
    figure_label_text(style, &number.to_string())
}

/// [`figure_label`] with a number already written ("2-3" when numbered with chapters).
pub fn figure_label_text(style: CitationStyle, number: &str) -> String {
    match style {
        CitationStyle::Apa7 => format!("Figure {number}"),
        CitationStyle::Mla9 | CitationStyle::Ieee => format!("Fig. {number}."),
        CitationStyle::Chicago17AuthorDate | CitationStyle::Chicago17Notes => format!("Figure {number}."),
    }
}

/// The credit for a figure reproduced from `s` (found on `page`, when known), in the style:
///
/// * APA 7 (copyright attribution in the figure note): *Note.* From "Title," by A. Author,
///   Year, *Journal*, *Volume*(Issue), p. 5 (https://doi.org/…).
/// * MLA 9: "Source: " followed by the full works-cited entry.
/// * Chicago 17: "Source: " followed by the bibliography entry, with the page.
/// * IEEE: not here — IEEE credits by the reference number, which only the whole paper knows;
///   the caller writes "Reproduced from" and a citation instead. Returns the entry for preview.
///
/// Nothing is invented: absent fields are left out and reported in `missing`.
pub fn figure_credit(style: CitationStyle, s: &Source, page: Option<&str>) -> Formatted {
    let def = StyleDef::of(style);
    let missing: Vec<String> = ["authors", "issued", "title"]
        .iter()
        .filter(|n| !has(&s.fields, n))
        .map(|n| label(n).to_string())
        .collect();
    let page = page.map(str::trim).filter(|p| !p.is_empty());
    let runs = match style {
        CitationStyle::Apa7 => apa_figure_note(s, page),
        CitationStyle::Mla9 => {
            let mut r = vec![TextRun {
                text: "Source: ".into(),
                italic: false,
            }];
            for x in def.format(s, None).runs {
                push(&mut r, &x.text, x.italic);
            }
            r
        }
        CitationStyle::Chicago17AuthorDate | CitationStyle::Chicago17Notes => {
            let mut r = vec![TextRun {
                text: "Source: ".into(),
                italic: false,
            }];
            for x in def.format(s, None).runs {
                push(&mut r, &x.text, x.italic);
            }
            if let Some(p) = page {
                // "…, 2024." → "…, 2024, 7."
                if let Some(last) = r.last_mut() {
                    let t = last.text.trim_end().trim_end_matches('.').to_string();
                    last.text = t;
                }
                push(&mut r, &format!(", {}.", pages(p)), false);
            }
            r
        }
        CitationStyle::Ieee => def.format(s, None).runs,
    };
    Formatted {
        runs,
        missing,
        listed: (def.rules.listed)(s.kind),
    }
}

/// APA 7 §12.14: *Note.* From [title], by [authors], [year], [container…], [page] ([link]).
fn apa_figure_note(s: &Source, page: Option<&str>) -> Vec<TextRun> {
    let f = &s.fields;
    let mut r = R::default().i("Note").t(". From ");
    let title = title_or_placeholder(f);
    let title = title.trim_end_matches('.');
    let page_text = page.map(|p| {
        if is_range(p) {
            format!("pp. {}", pages(p))
        } else {
            format!("p. {p}")
        }
    });
    if standalone(s.kind) {
        r = r.i(title);
        if let Some(p) = &page_text {
            r = r.t(&format!(" ({p})"));
        }
        r = r.t(",");
    } else {
        r = r.t(&quoted(title, ","));
    }
    if !f.authors.is_empty() {
        let names: Vec<String> = f.authors.iter().map(initials_first).collect();
        r = r.t(&format!(" by {},", series(&names, "and", true)));
    }
    let year = year_of(f).unwrap_or_else(|| "n.d.".into());
    r = r.t(&format!(" {year}"));
    match s.kind {
        SourceKind::JournalArticle => {
            if let Some(j) = &f.container_title {
                r = r.t(", ").i(j);
                if let Some(v) = &f.volume {
                    r = r.i(&format!(", {v}"));
                }
                if let Some(i) = &f.issue {
                    r = r.t(&format!("({i})"));
                }
            }
        }
        SourceKind::BookChapter => {
            if let Some(b) = &f.container_title {
                r = r.t(", in ").i(b);
            }
        }
        SourceKind::WebPage => {
            if let Some(site) = &f.container_title {
                r = r.t(&format!(", {site}"));
            }
        }
        _ => {}
    }
    if !standalone(s.kind) {
        if let Some(p) = &page_text {
            r = r.t(&format!(", {p}"));
        }
    }
    if matches!(
        s.kind,
        SourceKind::Book
            | SourceKind::BookChapter
            | SourceKind::Report
            | SourceKind::Image
            | SourceKind::Other
    ) {
        if let Some(p) = &f.publisher {
            let same =
                f.authors.len() == 1 && org(&f.authors[0]) && f.authors[0].family.eq_ignore_ascii_case(p);
            if !same {
                r = r.t(&format!(", {}", p.trim_end_matches('.')));
            }
        }
    }
    if let Some(d) = &f.doi {
        r = r.t(&format!(" ({})", doi_url(d)));
    } else if let Some(u) = &f.url {
        r = r.t(&format!(" ({u})"));
    }
    r = r.t(".");
    r.0
}

// ---------------------------------------------------------------------------------------------
// Reference works: dictionary and encyclopedia entries (print, online or an offline copy)
//
// APA 7 (10.3): `Title. (Date). In *Work* (edition). Publisher. URL` — with the author first when
// there is one, and "Retrieved Month D, YYYY, from URL" for undated entries that may change.
// MLA 9: `“Title.” *Work*, edition, Publisher, Date, URL. Accessed D Mon. YYYY.`
// Chicago 17 (14.233): `*Work*, edition (Publisher, year), s.v. “title,” URL.` in notes; in the
// bibliography or reference list `*Work*. Edition. S.v. “title.” Publisher. Accessed …. URL.`
// IEEE: `“Title,” in *Work*, edition. Publisher, date. Accessed: date. [Online]. Available: URL`

fn reference_kind(k: SourceKind) -> bool {
    matches!(k, SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry)
}

/// An edition as written ("11th ed."), or "Version 3.1" for a bare version number.
fn edition_words(e: &str, version_word: &str) -> String {
    let e = e.trim();
    if !e.is_empty() && e.chars().all(|c| c.is_ascii_digit() || c == '.') && e.contains('.') {
        format!("{version_word} {e}")
    } else {
        e.to_string()
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The publisher, unless it repeats the work's name or the (organisation) author.
fn entry_publisher(f: &SourceFields) -> Option<&str> {
    let p = f.publisher.as_deref()?;
    if f.container_title.as_deref().is_some_and(|c| same(c, p)) {
        return None;
    }
    if f.authors.len() == 1 && org(&f.authors[0]) && same(&f.authors[0].family, p) {
        return None;
    }
    Some(p)
}

fn page_words(p: &str) -> String {
    if is_range(p) {
        format!("pp. {}", pages(p))
    } else {
        format!("p. {p}")
    }
}

fn reference_entry(style: CitationStyle, s: &Source, suffix: Option<&str>) -> Option<Vec<TextRun>> {
    if s.kind == SourceKind::SocialPost {
        return Some(social_reference(style, s, suffix));
    }
    if !reference_kind(s.kind) {
        return None;
    }
    let f = &s.fields;
    let title = title_or_placeholder(f);
    let mut r = R::default();
    match style {
        CitationStyle::Apa7 => {
            let suffix = suffix.unwrap_or("");
            let date = match f.issued.as_deref().and_then(date_parts) {
                Some((y, Some(m), Some(day))) => format!("({y}{suffix}, {} {day}).", MONTHS[m - 1]),
                Some((y, Some(m), None)) => format!("({y}{suffix}, {}).", MONTHS[m - 1]),
                Some((y, _, _)) => format!("({y}{suffix})."),
                None if suffix.is_empty() => "(n.d.).".into(),
                None => format!("(n.d.-{suffix})."),
            };
            if f.authors.is_empty() {
                r = r.t(&period(&title)).t(" ").t(&date);
            } else {
                r = r
                    .t(&apa_authors(&f.authors))
                    .t(" ")
                    .t(&date)
                    .t(" ")
                    .t(&period(&title));
            }
            if let Some(c) = &f.container_title {
                r = r.t(" In ").i(c.trim_end_matches('.'));
                let mut paren: Vec<String> = Vec::new();
                if let Some(e) = &f.edition {
                    paren.push(edition_words(e, "Version"));
                }
                if let Some(p) = &f.pages {
                    paren.push(page_words(p));
                }
                if !paren.is_empty() {
                    r = r.t(&format!(" ({})", paren.join(", ")));
                }
                r = r.t(".");
            }
            if let Some(p) = entry_publisher(f) {
                r = r.t(" ").t(&period(p));
            }
            if let Some(u) = &f.url {
                if f.issued.is_none() {
                    if let Some(when) = &f.retrieved {
                        return r.t(&format!(" Retrieved {}, from {u}", us_date(when))).done();
                    }
                }
                r = r.t(" ").t(u);
            }
            r.done()
        }
        CitationStyle::Mla9 => {
            let a = &f.authors;
            let who = match a.len() {
                0 => None,
                1 => Some(inverted_full(&a[0])),
                2 => Some(format!("{}, and {}", inverted_full(&a[0]), natural(&a[1]))),
                _ => Some(format!("{}, et al", inverted_full(&a[0]))),
            };
            if let Some(w) = who {
                r = r.t(&period(&w)).t(" ");
            }
            r = r.t(&quoted(&title, "."));
            let mut items: Vec<(String, bool)> = Vec::new();
            if let Some(c) = &f.container_title {
                items.push((c.trim_end_matches('.').to_string(), true));
            }
            if let Some(e) = &f.edition {
                items.push((edition_words(e, "version"), false));
            }
            if let Some(p) = entry_publisher(f) {
                items.push((p.to_string(), false));
            }
            if let Some(d) = &f.issued {
                items.push((mla_date(d), false));
            }
            if let Some(u) = &f.url {
                items.push((mla_url(u), false));
            } else if let Some(p) = &f.pages {
                items.push((page_words(p), false));
            }
            for (k, (text, it)) in items.iter().enumerate() {
                r = r.t(if k == 0 { " " } else { ", " });
                r = if *it { r.i(text) } else { r.t(text) };
            }
            if !items.is_empty() {
                r = r.t(".");
            }
            if f.issued.is_none() && f.url.is_some() {
                if let Some(when) = &f.retrieved {
                    r = r.t(&format!(" Accessed {}.", mla_date(when)));
                }
            }
            r.done()
        }
        CitationStyle::Chicago17AuthorDate | CitationStyle::Chicago17Notes => {
            let author_date = style == CitationStyle::Chicago17AuthorDate;
            let year = year_of(f);
            if let Some(a) = chicago_authors(&f.authors) {
                r = r.t(&a).t(" ");
                if author_date {
                    let sfx = suffix.unwrap_or("");
                    r = r.t(&match &year {
                        Some(y) => format!("{y}{sfx}. "),
                        None => format!("n.d.{sfx} "),
                    });
                }
                r = r.t(&quoted(&title, "."));
                if let Some(c) = &f.container_title {
                    r = r.t(" In ").i(c.trim_end_matches('.'));
                    if let Some(e) = &f.edition {
                        r = r.t(&format!(", {}", edition_words(e, "version")));
                    }
                    r = r.t(".");
                }
            } else {
                let c = f
                    .container_title
                    .clone()
                    .unwrap_or_else(|| "[no work named]".into());
                r = r.i(c.trim_end_matches('.')).t(".");
                if author_date {
                    let sfx = suffix.unwrap_or("");
                    r = r.t(&match &year {
                        Some(y) => format!(" {y}{sfx}."),
                        None => format!(" n.d.{sfx}"),
                    });
                }
                if let Some(e) = &f.edition {
                    r = r.t(" ").t(&period(&edition_words(e, "Version")));
                }
                r = r.t(" S.v. ").t(&quoted(&title, "."));
            }
            if let Some(p) = entry_publisher(f) {
                r = r.t(" ").t(&period(p));
            }
            match f.issued.as_deref().and_then(date_parts) {
                Some((_, Some(_), _)) => {
                    if let Some(d) = &f.issued {
                        r = r.t(&format!(" Last modified {}.", us_date(d)));
                    }
                }
                Some((y, None, _)) if !author_date => r = r.t(&format!(" {y}.")),
                _ => {
                    if f.url.is_some() {
                        if let Some(when) = &f.retrieved {
                            r = r.t(&format!(" Accessed {}.", us_date(when)));
                        }
                    }
                }
            }
            if let Some(u) = &f.url {
                r = r.t(" ").t(&period(u));
            }
            r.done()
        }
        CitationStyle::Ieee => {
            if let Some(a) = ieee_authors(&f.authors) {
                r = r.t(&format!("{a}, "));
            }
            r = r.t(&quoted(&title, ","));
            let mut items: Vec<(String, bool)> = Vec::new();
            if let Some(c) = &f.container_title {
                items.push((c.trim_end_matches('.').to_string(), true));
            }
            if let Some(e) = &f.edition {
                items.push((edition_words(e, "ver."), false));
            }
            if let Some(p) = entry_publisher(f) {
                items.push((p.to_string(), false));
            }
            items.push((
                f.issued
                    .as_deref()
                    .map(ieee_date)
                    .unwrap_or_else(|| "n.d.".into()),
                false,
            ));
            if let Some(p) = &f.pages {
                items.push((page_words(p), false));
            }
            for (k, (text, it)) in items.iter().enumerate() {
                r = r.t(if k == 0 { " in " } else { ", " });
                r = if *it { r.i(text) } else { r.t(text) };
            }
            if !items.last().is_some_and(|(t, _)| t.ends_with('.')) {
                r = r.t(".");
            }
            if let Some(u) = &f.url {
                if let Some(when) = &f.retrieved {
                    r = r.t(&format!(" Accessed: {}.", ieee_date(when)));
                }
                r = r.t(&format!(" [Online]. Available: {u}"));
            }
            r.done()
        }
    }
}

/// Chicago's full note for a reference work: `*Work*, edition (Publisher, year), s.v. “title,” …`.
fn chicago_entry_note(s: &Source, loc: Option<&Locator>) -> Option<String> {
    if s.kind == SourceKind::SocialPost {
        return Some(social_full_note(s));
    }
    if !reference_kind(s.kind) {
        return None;
    }
    let f = &s.fields;
    let title = title_or_placeholder(f);
    let mut out = String::new();
    let names: Vec<String> = f.authors.iter().map(natural).collect();
    let work = f
        .container_title
        .clone()
        .unwrap_or_else(|| "[no work named]".into());
    if !names.is_empty() {
        out.push_str(&format!(
            "{}, \u{201C}{title},\u{201D} in {work}",
            series(&names, "and", true)
        ));
    } else {
        out.push_str(&work);
    }
    if let Some(e) = &f.edition {
        out.push_str(&format!(", {}", edition_words(e, "version")));
    }
    let year = f
        .issued
        .as_deref()
        .and_then(date_parts)
        .filter(|(_, m, _)| m.is_none())
        .map(|(y, _, _)| y);
    match (entry_publisher(f), &year) {
        (Some(p), Some(y)) => out.push_str(&format!(" ({p}, {y})")),
        (Some(p), None) => out.push_str(&format!(" ({p})")),
        (None, Some(y)) => out.push_str(&format!(" ({y})")),
        _ => {}
    }
    if names.is_empty() {
        out.push_str(&format!(", s.v. \u{201C}{title},\u{201D}"));
    } else {
        out.push(',');
    }
    if let Some(l) = loc {
        out.push_str(&format!(" {},", chicago_loc(l)));
    }
    match f.issued.as_deref().and_then(date_parts) {
        Some((_, Some(_), _)) => {
            if let Some(d) = &f.issued {
                out.push_str(&format!(" last modified {},", us_date(d)));
            }
        }
        _ if f.url.is_some() => {
            if let Some(w) = &f.retrieved {
                out.push_str(&format!(" accessed {},", us_date(w)));
            }
        }
        _ => {}
    }
    if let Some(u) = &f.url {
        out.push_str(&format!(" {u},"));
    }
    // End the note with a full stop in place of the last comma.
    let t = out.trim_end().trim_end_matches(',').to_string();
    let t = if let Some(x) = t.strip_suffix(",\u{201D}") {
        format!("{x}.\u{201D}")
    } else {
        format!("{t}.")
    };
    Some(t)
}

// ---------------------------------------------------------------------------------------------
// Social-media posts (APA 7 §10.15, MLA 9 §5.98, CMOS 17 §14.209, IEEE)

/// What every style needs for a post: who posted it (the handle), when, its words, where, and
/// its address.
const SOCIAL_REQUIRED: &[&str] = &["handle", "issued", "title", "container_title", "url"];

/// A post's author for the in-text citation: the person's or group's name, else the handle.
pub(crate) fn as_cited(s: &Source) -> std::borrow::Cow<'_, Source> {
    if s.kind == SourceKind::SocialPost && s.fields.authors.is_empty() {
        if let Some(h) = &s.fields.handle {
            let mut c = s.clone();
            c.fields.authors = vec![Author {
                family: h.clone(),
                given: None,
            }];
            return std::borrow::Cow::Owned(c);
        }
    }
    std::borrow::Cow::Borrowed(s)
}

fn first_words(t: &str, n: usize) -> String {
    let words: Vec<&str> = t.split_whitespace().collect();
    words[..words.len().min(n)].join(" ")
}

/// Up to `n` characters, cut at a word.
fn first_chars(t: &str, n: usize) -> String {
    if t.chars().count() <= n {
        return t.trim().to_string();
    }
    let mut out = String::new();
    for w in t.split_whitespace() {
        if out.chars().count() + w.chars().count() + 1 > n {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// A post's reference-list entry. Nothing is invented: a missing part is left out (and listed as
/// missing by the engine), a missing date is "n.d." where the style says so.
pub(crate) fn social_reference(style: CitationStyle, s: &Source, suffix: Option<&str>) -> Vec<TextRun> {
    let f = &s.fields;
    let handle = f.handle.as_deref();
    let text = title_or_placeholder(f);
    // The post's own closing full stop is not doubled by the style's.
    let text = text.trim_end().trim_end_matches('.').to_string();
    let platform = f.container_title.as_deref();
    let url = f.url.as_deref();
    let mut r = R::default();
    match style {
        CitationStyle::Apa7 => {
            // Author, A. A. [@handle]. or @handle.
            let who = match (f.authors.is_empty(), handle) {
                (false, Some(h)) => {
                    let names = apa_authors(&f.authors);
                    // The handle goes after the name, before the full stop the name list ends with
                    // (an initial's own full stop stays).
                    let names = if names.ends_with("..") {
                        names[..names.len() - 1].to_string()
                    } else if f.authors.last().is_some_and(org) {
                        names.trim_end_matches('.').to_string()
                    } else {
                        names
                    };
                    format!("{names} [{h}].")
                }
                (false, None) => apa_authors(&f.authors),
                (true, Some(h)) => format!("{h}."),
                (true, None) => String::new(),
            };
            if !who.is_empty() {
                r = r.t(&who).t(" ");
            }
            let sx = suffix.unwrap_or("");
            let date = match f.issued.as_deref().and_then(date_parts) {
                Some((y, Some(m), Some(d))) => format!("({y}{sx}, {} {d}).", MONTHS[m - 1]),
                Some((y, Some(m), None)) => format!("({y}{sx}, {}).", MONTHS[m - 1]),
                Some((y, None, _)) => format!("({y}{sx})."),
                None => format!(
                    "(n.d.{}).",
                    if sx.is_empty() {
                        String::new()
                    } else {
                        format!("-{sx}")
                    }
                ),
            };
            r = r.t(&date).t(" ").i(&first_words(&text, 20)).t(" [Post].");
            if let Some(p) = platform {
                r = r.t(" ").t(&period(p));
            }
            if let Some(u) = url {
                r = r.t(" ").t(u);
            }
        }
        CitationStyle::Mla9 => {
            let who = match (f.authors.first(), handle) {
                (Some(a), Some(h)) => format!("{} [{h}].", inverted_full(a)),
                (Some(a), None) => period(&inverted_full(a)),
                (None, Some(h)) => format!("{h}."),
                (None, None) => String::new(),
            };
            if !who.is_empty() {
                r = r.t(&who).t(" ");
            }
            r = r.t(&quoted(&text, "."));
            let mut tail: Vec<String> = Vec::new();
            if let Some(d) = &f.issued {
                tail.push(mla_date(d));
            }
            if let Some(u) = url {
                tail.push(mla_url(u));
            }
            if let Some(p) = platform {
                r = r.t(" ").i(p);
                r = r.t(if tail.is_empty() { "." } else { ", " });
            } else if !tail.is_empty() {
                r = r.t(" ");
            }
            if !tail.is_empty() {
                r = r.t(&period(&tail.join(", ")));
            }
            if let Some(a) = &f.retrieved {
                r = r.t(&format!(" Accessed {}.", mla_date(a)));
            }
        }
        CitationStyle::Chicago17AuthorDate | CitationStyle::Chicago17Notes => {
            let who = match (f.authors.first(), handle) {
                (Some(a), Some(h)) => format!("{} ({h}).", inverted_full(a)),
                (Some(a), None) => period(&inverted_full(a)),
                (None, Some(h)) => format!("{h}."),
                (None, None) => String::new(),
            };
            if !who.is_empty() {
                r = r.t(&who).t(" ");
            }
            if style == CitationStyle::Chicago17AuthorDate {
                let y = year_of(f).unwrap_or_else(|| "n.d.".into());
                r = r.t(&format!("{y}{}. ", suffix.unwrap_or("")));
            }
            r = r.t(&quoted(&first_chars(&text, 160), "."));
            let mut tail: Vec<String> = Vec::new();
            if let Some(p) = platform {
                tail.push(p.to_string());
            }
            if let Some(d) = &f.issued {
                tail.push(us_date(d));
            }
            if !tail.is_empty() {
                r = r.t(" ").t(&period(&tail.join(", ")));
            }
            if let Some(u) = url {
                r = r.t(" ").t(&period(u));
            }
        }
        CitationStyle::Ieee => {
            let who = match (f.authors.first(), handle) {
                (Some(a), Some(h)) => Some(format!("{} ({h})", initials_first(a))),
                (Some(a), None) => Some(initials_first(a)),
                (None, Some(h)) => Some(h.to_string()),
                (None, None) => None,
            };
            if let Some(w) = who {
                r = r.t(&w).t(", ");
            }
            r = r.t(&quoted(&text, ","));
            if let Some(p) = platform {
                r = r.t(" ").t(p);
            }
            if let Some(d) = &f.issued {
                r = r.t(&format!(", {}", ieee_date(d)));
            }
            r = r.t(".");
            if let Some(u) = url {
                r = r.t(&format!(" [Online]. Available: {u}"));
            }
        }
    }
    r.0
}

/// Chicago's full first note for a post.
fn social_full_note(s: &Source) -> String {
    let f = &s.fields;
    let mut parts: Vec<String> = Vec::new();
    match (f.authors.first(), f.handle.as_deref()) {
        (Some(a), Some(h)) => parts.push(format!("{} ({h})", natural(a))),
        (Some(a), None) => parts.push(natural(a)),
        (None, Some(h)) => parts.push(h.to_string()),
        (None, None) => {}
    }
    parts.push(format!(
        "\u{201C}{}\u{201D}",
        first_chars(title_or_placeholder(f).trim_end().trim_end_matches('.'), 160)
    ));
    if let Some(p) = &f.container_title {
        parts.push(p.clone());
    }
    if let Some(d) = &f.issued {
        parts.push(us_date(d));
    }
    if let Some(u) = &f.url {
        parts.push(u.clone());
    }
    let mut out = parts.join(", ");
    // The comma after a quoted text goes inside the quotation mark.
    out = out.replace("\u{201D},", ",\u{201D}");
    period(&out)
}
