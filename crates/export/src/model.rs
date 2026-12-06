//! The layout model every format writes: paragraphs with runs, tables, images, page and section
//! breaks, rules, contents lists and notes, with the style's front matter and reference list
//! already in place, and every paragraph's named style and direct formatting (ADR-0047).
//!
//! Lengths in the model are twips (1/20 point), font sizes half points and line spacing 240ths
//! of single spacing, as in WordprocessingML, so the model is exact and every writer converts.

use std::collections::{BTreeMap, HashMap, HashSet};

use cite::{Bibliography, CitationStyle, Locator, Source};
pub use csm::layout::{
    EndnotePlace, FontFamily, HeaderFooterText, LineNumberRestart, NumberFormat, Orientation, PageSize,
    TextAlign,
};
use csm::layout::{ParagraphStyle, SectionSetup};
use csm::DocumentStyle;
use serde_json::Value;

use crate::{ExportError, Settings};

/// What a paragraph is (its role in the paper; its look comes from its style).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PKind {
    /// Body text.
    Body,
    /// Heading level 1–6.
    Heading(u8),
    /// Title-page and heading-block lines.
    Front,
    /// The reference list heading ("References", "Works Cited", "Bibliography").
    RefHeading,
    /// A reference: hanging indent.
    Reference,
    /// A list item with its marker ("•", "1.") and the list it belongs to.
    ListItem(ListMark),
    /// A block quotation paragraph.
    Quote,
    Caption,
    /// A plain paragraph with no indent (report sections).
    Plain,
}

/// Where a list item sits: which list (each list in the paper has its own number, so ordered
/// lists restart; a list that continues another shares its number), whether it is numbered,
/// how deeply it is nested, the number it starts at and its marker style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListMark {
    /// The marker as printed: "•", "–", "1.", "a)", "i.", "1.2.".
    pub marker: String,
    /// 1-based, unique per list in the paper.
    pub list: u32,
    pub ordered: bool,
    /// 0 for a top-level list, 1 inside it, …
    pub level: u8,
    pub start: u64,
    /// The list's marker style (`disc`, `decimal`, `lowerAlphaParen`, `outline` …).
    pub style: String,
}

/// Vertical position of a run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Vert {
    #[default]
    Base,
    Super,
    Sub,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub small_caps: bool,
    pub vert: Vert,
    /// Typeface, size (half points) and colour set on this text; unset: the paragraph style's.
    pub font: Option<FontFamily>,
    pub size: Option<u32>,
    pub color: Option<[u8; 3]>,
    pub highlight: Option<[u8; 3]>,
    /// A note reference (1-based) shown as a superscript number; `text` is empty.
    pub note: Option<u32>,
    /// A hard line break; `text` is empty.
    pub line_break: bool,
    /// The address this text links to (a DOI or URL written in the text, or a link mark).
    pub link: Option<String>,
    /// A place in the paper this text links to (a segment id or bookmark name).
    pub anchor: Option<String>,
    /// This text is the page number of a place in the paper (filled in once pages are known).
    pub page_of: Option<String>,
    /// An inline equation: its LaTeX source; `text` is empty (ADR-0049).
    pub math: Option<String>,
    /// The comments (their numbers) this text is under (ADR-0066); empty in a clean export.
    pub comments: Vec<u32>,
    /// An endnote reference (1-based), shown as its mark; `text` is empty (ADR-0072).
    pub endnote: Option<u32>,
    /// The note's or endnote's mark as numbered ("3", "iv"), set once the paper is built.
    pub label: Option<String>,
    /// A place an index points at (an index entry's position, "ix-3"); `text` is empty.
    pub dest: Option<String>,
    /// The index entry here, as Word's XE field reads it ("Term" or "Term:Subentry").
    pub xe: Option<String>,
    /// A "See" cross-reference of that index entry (Word's XE `\t "See …"`; ADR-0076).
    pub xe_see: Option<String>,
    /// Never hyphenated (a citation's words; ADR-0076).
    pub whole: bool,
}

impl Run {
    pub fn plain(t: &str) -> Self {
        Run {
            text: t.to_string(),
            ..Default::default()
        }
    }
}

/// A paragraph's own formatting (what it sets beyond its style). Twips; line in 240ths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaFmt {
    pub align: Option<TextAlign>,
    pub line: Option<u32>,
    pub before: Option<i32>,
    pub after: Option<i32>,
    pub left: Option<i32>,
    pub right: Option<i32>,
    pub first: Option<i32>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow: Option<bool>,
    pub tabs: Option<Vec<i32>>,
    /// The paragraph is never hyphenated (Word's "Don't hyphenate"; ADR-0072).
    pub no_hyphen: Option<bool>,
}

/// A named style, every value set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    pub font: FontFamily,
    /// Half points.
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub small_caps: bool,
    pub color: [u8; 3],
    pub align: TextAlign,
    /// 240ths of single spacing (480 = double).
    pub line: u32,
    pub before: i32,
    pub after: i32,
    pub left: i32,
    pub right: i32,
    pub first: i32,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow: bool,
}

/// A paragraph's formatting with its style and its own settings combined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub style: Style,
    pub tabs: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Para {
    pub kind: PKind,
    /// Named style id (`normal`, `heading1`, `references` …).
    pub style: String,
    pub fmt: ParaFmt,
    /// Nesting depth (lists and quotations), for the text formats.
    pub indent: u8,
    pub runs: Vec<Run>,
    /// The passage's segment id (a target for cross-references and contents).
    pub seg: Option<String>,
    /// A bookmark the student named on it.
    pub bookmark: Option<String>,
}

impl Para {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    pub fn new(kind: PKind, style: &str, runs: Vec<Run>) -> Self {
        Para {
            kind,
            style: style.to_string(),
            fmt: ParaFmt::default(),
            indent: 0,
            runs,
            seg: None,
            bookmark: None,
        }
    }
    /// The paragraph's look: its style with its own settings on top.
    pub fn resolve(&self, styles: &BTreeMap<String, Style>) -> Resolved {
        let mut s = styles
            .get(&self.style)
            .or_else(|| styles.get("normal"))
            .cloned()
            .unwrap_or_else(fallback_style);
        let f = &self.fmt;
        macro_rules! set {
            ($($a:ident => $b:ident),*) => { $( if let Some(v) = f.$a.clone() { s.$b = v; } )* };
        }
        set!(align => align, line => line, before => before, after => after, left => left, right => right,
             first => first, keep_next => keep_next, keep_lines => keep_lines,
             page_break_before => page_break_before, widow => widow);
        Resolved {
            style: s,
            tabs: f.tabs.clone().unwrap_or_default(),
        }
    }
}

fn fallback_style() -> Style {
    style_of(&csm::layout::preset_styles(DocumentStyle::Apa7)["normal"], None)
}

/// Table borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Borders {
    /// Rules above and below the table and under the header (APA), thin rules between rows.
    Academic,
    All,
    Outer,
    Horizontal,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub runs: Vec<Run>,
    pub colspan: u32,
    pub rowspan: u32,
    pub align: TextAlign,
    pub valign: VAlign,
    pub shade: Option<[u8; 3]>,
    pub header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Rows of cells, as written (a cell spanning columns or rows appears once).
    pub rows: Vec<Vec<Cell>>,
    /// Which rows are header rows.
    pub header: Vec<bool>,
    /// Relative column widths (empty: equal).
    pub widths: Vec<u32>,
    pub borders: Borders,
    pub border_color: [u8; 3],
    /// Header rows are repeated at the top of each page the table continues on.
    pub repeat_header: bool,
    pub seg: Option<String>,
}

impl Table {
    /// Number of grid columns.
    pub fn columns(&self) -> usize {
        self.rows
            .iter()
            .map(|r| r.iter().map(|c| c.colspan.max(1) as usize).sum::<usize>())
            .max()
            .unwrap_or(1)
            .max(1)
    }
    /// Each written cell's grid position: (row, column) of its top-left corner, laid out
    /// around cells that span rows from above.
    pub fn grid(&self) -> Vec<Vec<(usize, usize)>> {
        let cols = self.columns();
        let mut taken = vec![vec![false; cols]; self.rows.len()];
        let mut out = Vec::new();
        for (ri, row) in self.rows.iter().enumerate() {
            let mut c = 0;
            let mut pos = Vec::new();
            for cell in row {
                while c < cols && taken[ri][c] {
                    c += 1;
                }
                let at = c.min(cols.saturating_sub(1));
                pos.push((ri, at));
                let (r1, c1) = (
                    (ri + cell.rowspan.max(1) as usize).min(self.rows.len()),
                    (at + cell.colspan.max(1) as usize).min(cols),
                );
                for row in taken.iter_mut().take(r1).skip(ri) {
                    for x in row.iter_mut().take(c1).skip(at) {
                        *x = true;
                    }
                }
                c = at + cell.colspan.max(1) as usize;
            }
            out.push(pos);
        }
        out
    }
}

/// One line of a contents list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub level: u8,
    pub text: String,
    pub target: String,
    /// The page as printed (filled in once pages are known).
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toc {
    pub title: Option<String>,
    /// `contents`, `figures` or `tables`.
    pub kind: String,
    pub entries: Vec<TocEntry>,
}

/// How a section starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    NextPage,
    Continuous,
    OddPage,
    EvenPage,
}

/// A section's page setup, every value set (twips).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub start: Start,
    pub size: PageSize,
    /// Page width and height as laid out (landscape already applied).
    pub width: u32,
    pub height: u32,
    pub landscape: bool,
    pub top: u32,
    pub bottom: u32,
    /// Inside margin with mirror margins.
    pub left: u32,
    /// Outside margin with mirror margins.
    pub right: u32,
    pub gutter: u32,
    pub mirror: bool,
    pub columns: u8,
    pub gap: u32,
    pub header: HeaderFooterText,
    pub footer: HeaderFooterText,
    pub different_first: bool,
    pub first_header: HeaderFooterText,
    pub first_footer: HeaderFooterText,
    pub odd_even: bool,
    pub even_header: HeaderFooterText,
    pub even_footer: HeaderFooterText,
    pub number_format: NumberFormat,
    pub number_start: Option<u32>,
    pub line_numbers: bool,
    pub line_restart: LineNumberRestart,
    /// Added by Folio around a two-column index (continuous breaks, as Word's INDEX `\c "2"`
    /// inserts): not one of the student's sections (ADR-0076).
    pub around_index: bool,
}

impl Section {
    /// Left and right margins of a page (mirror margins swap them on even pages; the gutter
    /// goes on the inside).
    pub fn margins(&self, page_number: usize) -> (u32, u32) {
        let even = page_number.is_multiple_of(2);
        if self.mirror && even {
            (self.right, self.left + self.gutter)
        } else {
            (self.left + self.gutter, self.right)
        }
    }
    pub fn text_width(&self) -> u32 {
        self.width
            .saturating_sub(self.left + self.right + self.gutter)
            .max(1440)
    }
    /// Header and footer of a page: `first` is the section's first page, `even` an even page.
    pub fn header_footer(&self, first: bool, even: bool) -> (&HeaderFooterText, &HeaderFooterText) {
        if first && self.different_first {
            (&self.first_header, &self.first_footer)
        } else if even && self.odd_even {
            (&self.even_header, &self.even_footer)
        } else {
            (&self.header, &self.footer)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    P(Para),
    Table(Table),
    Image {
        asset_id: String,
        alt: String,
        /// How it sits among the words (Picture Format › Arrange, ADR-0074).
        layout: PictureLayout,
    },
    /// A bordered text box: its paragraphs, each a run list (ADR-0074).
    TextBox {
        paras: Vec<Vec<Run>>,
        seg: Option<String>,
    },
    PageBreak,
    /// A horizontal rule.
    Rule,
    /// The start of section `n` (an index into `Doc::sections`).
    SectionBreak(usize),
    Toc(Toc),
    /// A display equation (LaTeX) with its number, "(3)", when it is numbered (ADR-0049).
    Equation {
        latex: String,
        number: Option<String>,
    },
    /// A code listing, or a computed output (`output`, no label or line numbers).
    Code(Code),
    /// Where the endnotes are collected (ADR-0072): Word writes them itself; the other formats
    /// print them here under "Notes".
    Endnotes,
    /// The endnotes of one section (0-based numbers of `Doc::endnotes`), printed at the end of
    /// that section when the student chose "End of section" (ADR-0076).
    SectionEndnotes(std::ops::Range<usize>),
    /// An index of the paper's marked entries (ADR-0072).
    Index(Index),
}

/// An alphabetical index: each entry with the places it was marked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Index {
    pub title: Option<String>,
    pub entries: Vec<IndexEntry>,
    /// 1 or 2 (two: the index is set between continuous section breaks, as Word does).
    pub columns: u8,
    /// A letter heading (A, B, C…) before each letter's terms (Word's INDEX `\h "A"`).
    pub letters: bool,
    /// The paper is in Spanish: "Véase" for "See" (ADR-0076).
    pub spanish: bool,
}

/// One place marked for the index: term, subentry, the place's name, and a "See" target.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexMark {
    pub term: String,
    pub sub: Option<String>,
    pub dest: String,
    pub see: Option<String>,
}

/// One line of an index: a main entry (no `sub`) or a subentry under the one before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexEntry {
    pub term: String,
    pub sub: Option<String>,
    /// The places marked ("ix-3"), in the paper's order.
    pub dests: Vec<String>,
    /// The pages of those places as printed, one per page (filled in once pages are known).
    pub pages: Vec<(String, String)>,
    /// "See" cross-references: the entry points at these terms instead of (or besides) pages.
    pub see: Vec<String>,
}

/// The letter heading an index term files under: its first letter, capitalised without
/// accents ("Ética" under E); digits and symbols under "#".
pub fn index_letter(term: &str) -> String {
    let c = term.trim().chars().next().unwrap_or('#');
    if !c.is_alphabetic() {
        return "#".into();
    }
    let base = match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        x => x,
    };
    base.to_uppercase().collect()
}

/// Pages as an index prints them: consecutive numbers become a range ("3–5"); numbers in any
/// other form, and pages out of order, stay as they are. Each item keeps the place of its first page.
pub fn page_ranges(pages: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < pages.len() {
        let (p, d) = &pages[i];
        let mut j = i;
        if let Ok(mut last) = p.parse::<u64>() {
            while let Some(Ok(n)) = pages.get(j + 1).map(|(q, _)| q.parse::<u64>()) {
                if n != last + 1 {
                    break;
                }
                last = n;
                j += 1;
            }
        }
        if j > i {
            out.push((format!("{p}\u{2013}{}", pages[j].0), d.clone()));
        } else {
            out.push((p.clone(), d.clone()));
        }
        i = j + 1;
    }
    out
}

impl Index {
    /// Build the index from the entries marked, in the paper's order: alphabetical (letters
    /// first, case ignored), each term's subentries under it, every page once.
    pub fn of(marks: &[IndexMark]) -> Vec<IndexEntry> {
        let key = |t: &str| t.trim().to_lowercase();
        let mut by: BTreeMap<(String, String), IndexEntry> = BTreeMap::new();
        for m in marks {
            let term = &m.term;
            let main = by
                .entry((key(term), String::new()))
                .or_insert_with(|| IndexEntry {
                    term: term.trim().to_string(),
                    ..Default::default()
                });
            let e = match m.sub.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                None => main,
                Some(s) => by.entry((key(term), key(s))).or_insert_with(|| IndexEntry {
                    term: term.trim().to_string(),
                    sub: Some(s.to_string()),
                    ..Default::default()
                }),
            };
            // A "See" entry points at another term instead of its page (Word's XE \t).
            match m.see.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(see) => {
                    if !e.see.iter().any(|x| x.eq_ignore_ascii_case(see)) {
                        e.see.push(see.to_string());
                    }
                }
                None => e.dests.push(m.dest.clone()),
            }
        }
        by.into_values().collect()
    }

    /// An entry's line: its words, its pages (consecutive ones as a range, each linked to its
    /// first place) and its "See" references ("Energy. See Power").
    pub fn line_runs(&self, e: &IndexEntry) -> Vec<Run> {
        let mut runs = vec![Run::plain(e.sub.as_deref().unwrap_or(&e.term))];
        for (page, dest) in page_ranges(&e.pages) {
            runs.push(Run::plain(", "));
            runs.push(Run {
                text: page,
                anchor: Some(dest),
                ..Default::default()
            });
        }
        if !e.see.is_empty() {
            // "See" alone when the entry has no pages; "See also" beside pages (Chicago 16.15).
            runs.push(Run::plain(". "));
            let words = match (self.spanish, e.dests.is_empty()) {
                (false, true) => "See",
                (false, false) => "See also",
                (true, true) => "V\u{e9}ase",
                (true, false) => "V\u{e9}ase tambi\u{e9}n",
            };
            runs.push(Run {
                text: words.into(),
                italic: true,
                ..Default::default()
            });
            runs.push(Run::plain(&format!(" {}", e.see.join("; "))));
        }
        runs
    }

    /// The entries with a letter heading before each new letter (when the index has them):
    /// `None` is a heading's place, with its letter.
    pub fn grouped(&self) -> Vec<(Option<String>, Option<&IndexEntry>)> {
        let mut out = Vec::new();
        let mut last: Option<String> = None;
        for e in &self.entries {
            if self.letters && e.sub.is_none() {
                let l = index_letter(&e.term);
                if last.as_deref() != Some(l.as_str()) {
                    out.push((Some(l.clone()), None));
                    last = Some(l);
                }
            }
            out.push((None, Some(e)));
        }
        out
    }

    /// The index as paragraphs (every format but DOCX, which writes Word's INDEX field): the
    /// term, then its pages, each linked to its place.
    pub fn paras(&self) -> Vec<Para> {
        let mut out = Vec::new();
        if let Some(t) = &self.title {
            let mut p = Para::new(PKind::Front, "title", vec![Run::plain(t)]);
            p.fmt.keep_next = Some(true);
            out.push(p);
        }
        if self.entries.is_empty() {
            out.push(Para::new(
                PKind::Plain,
                "toc",
                vec![Run::plain("No index entries yet.")],
            ));
        }
        for (letter, e) in self.grouped() {
            if let Some(l) = letter {
                let mut p = Para::new(
                    PKind::Plain,
                    "toc",
                    vec![Run {
                        text: l,
                        bold: true,
                        ..Default::default()
                    }],
                );
                p.fmt.first = Some(0);
                p.fmt.left = Some(0);
                p.fmt.line = Some(240);
                p.fmt.before = Some(160);
                p.fmt.keep_next = Some(true);
                out.push(p);
                continue;
            }
            let Some(e) = e else { continue };
            let runs = self.line_runs(e);
            let mut p = Para::new(PKind::Plain, "toc", runs);
            p.fmt.first = Some(0);
            p.fmt.left = Some(if e.sub.is_some() { 360 } else { 0 });
            p.fmt.line = Some(240);
            out.push(p);
        }
        out
    }
}

/// How text wraps around a picture (ADR-0074). Folio's pictures are blocks of their own, so
/// "in line" is a picture on its own line, aligned like a paragraph.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    Inline,
    /// The words flow beside it (DOCX and HTML; PDF puts it on its own lines).
    Square,
    /// Words above and below only.
    TopBottom,
}

/// Where a picture sits across the column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// A picture's place and size (absent attributes: centred, in line, as large as fits).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PictureLayout {
    pub wrap: Wrap,
    pub align: HAlign,
    /// Width as a share of the column, 10–100 per cent; `None`: as large as fits.
    pub width_pct: Option<u8>,
    /// What is cut from each side of the original picture, in tenths of a per cent: top, right,
    /// bottom, left (Picture Format › Crop; the original file is kept whole).
    pub crop: [u16; 4],
    /// Clockwise quarter turns, in degrees: 0, 90, 180 or 270.
    pub rotate: u16,
    /// Mirrored left to right / top to bottom (before the turn, as Word applies them).
    pub flip_h: bool,
    pub flip_v: bool,
}

impl PictureLayout {
    /// Read from an `image` node's attributes (values the core checked on save).
    pub fn from_attrs(a: &Value) -> Self {
        PictureLayout {
            wrap: match a.get("wrap").and_then(Value::as_str) {
                Some("square") => Wrap::Square,
                Some("topBottom") => Wrap::TopBottom,
                _ => Wrap::Inline,
            },
            align: match a.get("align").and_then(Value::as_str) {
                Some("left") => HAlign::Left,
                Some("right") => HAlign::Right,
                _ => HAlign::Center,
            },
            width_pct: a
                .get("width")
                .and_then(Value::as_f64)
                .filter(|w| w.is_finite())
                .map(|w| w.clamp(10.0, 100.0).round() as u8),
            crop: ["cropTop", "cropRight", "cropBottom", "cropLeft"].map(|k| {
                a.get(k)
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .map(|v| (v.clamp(0.0, 90.0) * 10.0).round() as u16)
                    .unwrap_or(0)
            }),
            rotate: match a.get("rotate").and_then(Value::as_u64) {
                Some(r @ (90 | 180 | 270)) => r as u16,
                _ => 0,
            },
            flip_h: a.get("flipH").and_then(Value::as_bool).unwrap_or(false),
            flip_v: a.get("flipV").and_then(Value::as_bool).unwrap_or(false),
        }
        .sane()
    }
    /// A crop that leaves at least 5 per cent each way (the core refuses more; this is a second
    /// check for bodies from elsewhere).
    fn sane(mut self) -> Self {
        if self.crop[0] + self.crop[2] > 950 {
            self.crop[0] = 0;
            self.crop[2] = 0;
        }
        if self.crop[1] + self.crop[3] > 950 {
            self.crop[1] = 0;
            self.crop[3] = 0;
        }
        self
    }
    /// Whether the picture is cropped, turned or mirrored.
    pub fn transforms(&self) -> bool {
        self.crop != [0; 4] || self.rotate != 0 || self.flip_h || self.flip_v
    }
    /// Whether the turn swaps width and height.
    pub fn sideways(&self) -> bool {
        self.rotate == 90 || self.rotate == 270
    }
    /// The pixels of a `pw` × `ph` picture left after the crop: (x, y, width, height).
    pub fn crop_rect(&self, pw: u32, ph: u32) -> (u32, u32, u32, u32) {
        let cut = |n: u32, k: u16| ((u64::from(n) * u64::from(k) + 500) / 1000) as u32;
        let (t, r, b, l) = (
            cut(ph, self.crop[0]),
            cut(pw, self.crop[1]),
            cut(ph, self.crop[2]),
            cut(pw, self.crop[3]),
        );
        let w = pw.saturating_sub(l + r).max(1);
        let h = ph.saturating_sub(t + b).max(1);
        (l.min(pw - 1), t.min(ph - 1), w, h)
    }
    /// The size, in pixels, of the picture as shown: cropped, then turned.
    pub fn shown_px(&self, pw: u32, ph: u32) -> (u32, u32) {
        let (_, _, w, h) = self.crop_rect(pw, ph);
        if self.sideways() {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// Display size in points of a `pw` × `ph` pixel picture in a column `col` points wide with
    /// `room` points of height: as large as fits (never enlarged) without a width; at exactly its
    /// share of the column with one (enlarged or reduced), never taller than `room`.
    pub fn fit(&self, pw: u32, ph: u32, col: f64, room: f64) -> (f64, f64) {
        match self.width_pct {
            None => crate::img::fit_points(pw, ph, col, room),
            Some(p) => {
                let (w, h) = (f64::from(pw.max(1)) * 0.75, f64::from(ph.max(1)) * 0.75);
                let k = (col * f64::from(p) / 100.0 / w).min(room / h);
                (w * k, h * k)
            }
        }
    }
}

/// A text box as a one-cell table with a box border (how DOCX and PDF draw it).
pub fn text_box_table(paras: &[Vec<Run>], seg: &Option<String>) -> Table {
    let mut runs = Vec::new();
    for (k, p) in paras.iter().enumerate() {
        if k > 0 {
            runs.push(Run {
                line_break: true,
                ..Default::default()
            });
        }
        runs.extend(p.iter().cloned());
    }
    Table {
        rows: vec![vec![Cell {
            runs,
            colspan: 1,
            rowspan: 1,
            align: TextAlign::Left,
            valign: VAlign::Top,
            shade: None,
            header: false,
        }]],
        header: vec![false],
        widths: Vec::new(),
        borders: Borders::Outer,
        border_color: [0, 0, 0],
        repeat_header: false,
        seg: seg.clone(),
    }
}

/// A code block as printed: "Listing 2" and its caption above, the code in a monospaced face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    pub language: String,
    pub code: String,
    /// "Listing 2", when the block has a caption.
    pub label: Option<String>,
    pub caption: Option<String>,
    pub line_numbers: bool,
    /// A computed output's text (printed as it came, without a label).
    pub output: bool,
}

/// A paper ready to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub style: CitationStyle,
    pub title: String,
    pub author: String,
    pub running_head: String,
    pub blocks: Vec<Block>,
    /// Footnotes (and Chicago citation notes), 1-based by position.
    pub notes: Vec<Vec<Run>>,
    /// Endnotes, 1-based by position (ADR-0072).
    pub endnotes: Vec<Vec<Run>>,
    /// How footnotes and endnotes are numbered, and where endnotes go.
    pub footnote_format: NumberFormat,
    pub endnote_format: NumberFormat,
    pub endnote_place: EndnotePlace,
    /// Automatic hyphenation (DOCX and HTML by the reader; the PDF with Folio's patterns for
    /// the paper's language, ADR-0076).
    pub hyphenate: bool,
    /// The paper's language (BCP 47); unset: English.
    pub language: Option<String>,
    /// The style guide's page-header text before the page number (MLA: the author's surname;
    /// APA: the running head if the student set one).
    pub header: Option<String>,
    /// Whether the first page is a title page.
    pub title_page: bool,
    /// Whether the title page shows its page number (APA 7: yes; Chicago: counted, not shown).
    pub number_title_page: bool,
    /// Every named style, resolved.
    pub styles: BTreeMap<String, Style>,
    /// Sections: the first, then one per section break.
    pub sections: Vec<Section>,
    /// A line printed at the foot of every page (PDF), e.g. the record's fingerprint.
    pub footer: Option<String>,
    /// Blocks whose lines are single-spaced (PDF; an instructor report's cover and sections).
    pub single_spaced: Vec<std::ops::Range<usize>>,
    /// Comments to write with the paper (ADR-0066): Word comments in a DOCX, balloons in the
    /// margin of a PDF, margin notes in HTML. Empty: a clean export.
    pub comments: Vec<CommentNote>,
}

/// A comment as an export writes it, numbered in the order it appears in the paper.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentNote {
    pub number: u32,
    pub author: String,
    pub initials: String,
    /// When it was written (Unix ms, UTC).
    pub at_ms: i64,
    /// The kind's label ("Suggestion"), when the writer chose one.
    pub kind: Option<String>,
    pub text: String,
    /// Resolved (a DOCX marks it done; the PDF and HTML leave it out).
    pub resolved: bool,
    /// The balloon's colour (by author or by kind, as the student chose).
    pub color: [u8; 3],
    pub replies: Vec<CommentReplyNote>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentReplyNote {
    pub author: String,
    pub initials: String,
    pub at_ms: i64,
    pub text: String,
}

/// The comment numbers a node's `folioComment` mark carries (set by the caller on the words a
/// comment is on; ADR-0066).
fn comment_ids(n: &Value) -> Vec<u32> {
    n.get("marks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.get("type").and_then(Value::as_str) == Some("folioComment"))
        .flat_map(|m| {
            m.pointer("/attrs/ids")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|v| v.as_u64().map(|x| x as u32))
        .collect()
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a Unix time in ms (UTC).
pub fn iso_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// "3 Dec 2026" for a Unix time in ms (UTC).
pub fn date_label(ms: i64) -> String {
    const M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    format!("{d} {} {y}", M[(m as usize).saturating_sub(1).min(11)])
}

/// Days since 1970-01-01 to (year, month, day) (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl Doc {
    /// Whether anything in the paper shows a page number of a place in it.
    pub fn needs_pages(&self) -> bool {
        self.blocks.iter().any(|b| match b {
            Block::Toc(t) => !t.entries.is_empty(),
            Block::Index(x) => x.entries.iter().any(|e| !e.dests.is_empty()),
            Block::P(p) => p.runs.iter().any(|r| r.page_of.is_some()),
            Block::Table(t) => t
                .rows
                .iter()
                .flatten()
                .any(|c| c.runs.iter().any(|r| r.page_of.is_some())),
            _ => false,
        })
    }
    /// Write the pages of places in the paper into contents lists and page cross-references.
    /// Returns whether anything changed.
    pub fn fill_pages(&mut self, pages: &HashMap<String, String>) -> bool {
        let mut changed = false;
        let fill = |runs: &mut Vec<Run>, changed: &mut bool| {
            for r in runs {
                if let Some(t) = &r.page_of {
                    let p = pages.get(t).cloned().unwrap_or_else(|| "?".into());
                    if r.text != p {
                        r.text = p;
                        *changed = true;
                    }
                }
            }
        };
        for b in &mut self.blocks {
            match b {
                Block::Toc(t) => {
                    for e in &mut t.entries {
                        let p = pages.get(&e.target).cloned().unwrap_or_else(|| "?".into());
                        if e.page != p {
                            e.page = p;
                            changed = true;
                        }
                    }
                }
                Block::Index(x) => {
                    for e in &mut x.entries {
                        let mut got: Vec<(String, String)> = Vec::new();
                        for d in &e.dests {
                            let p = pages.get(d).cloned().unwrap_or_else(|| "?".into());
                            if !got.iter().any(|(q, _)| *q == p) {
                                got.push((p, d.clone()));
                            }
                        }
                        if e.pages != got {
                            e.pages = got;
                            changed = true;
                        }
                    }
                }
                Block::P(p) => fill(&mut p.runs, &mut changed),
                Block::Table(t) => {
                    for c in t.rows.iter_mut().flatten() {
                        fill(&mut c.runs, &mut changed);
                    }
                }
                _ => {}
            }
        }
        changed
    }

    /// A footnote's mark as numbered.
    pub fn footnote_label(&self, n: u32) -> String {
        format_number(n as u64, self.footnote_format)
    }
    /// An endnote's mark as numbered.
    pub fn endnote_label(&self, n: u32) -> String {
        format_number(n as u64, self.endnote_format)
    }

    /// Every format but DOCX prints the endnotes where they are collected: "Notes" on a new
    /// page, each note after its mark ("iv. "). ("Endnotes" when the paper has footnotes too,
    /// which those formats list as "Notes" at the end.)
    pub fn expand_endnotes(&mut self) {
        // At the end of each section: "Notes" under the section's last line (no new page).
        while let Some(at) = self
            .blocks
            .iter()
            .position(|b| matches!(b, Block::SectionEndnotes(_)))
        {
            let Block::SectionEndnotes(r) = self.blocks[at].clone() else {
                break;
            };
            let mut add = Vec::new();
            let mut head = Para::new(
                PKind::RefHeading,
                "title",
                vec![Run::plain(if self.notes.is_empty() {
                    "Notes"
                } else {
                    "Endnotes"
                })],
            );
            head.fmt.keep_next = Some(true);
            head.fmt.align = Some(TextAlign::Center);
            head.fmt.page_break_before = Some(false);
            head.fmt.before = Some(240);
            add.push(Block::P(head));
            for i in r {
                if let Some(n) = self.endnotes.get(i) {
                    let mut runs = vec![Run::plain(&format!("{}. ", self.endnote_label(i as u32 + 1)))];
                    runs.extend(n.iter().cloned());
                    let mut p = Para::new(PKind::Body, "normal", runs);
                    p.bookmark = Some(format!("endnote-{}", i + 1));
                    add.push(Block::P(p));
                }
            }
            self.blocks.splice(at..=at, add);
        }
        let Some(at) = self.blocks.iter().position(|b| matches!(b, Block::Endnotes)) else {
            return;
        };
        let mut add = Vec::new();
        if !self.endnotes.is_empty() {
            add.push(Block::PageBreak);
            let heading = if self.notes.is_empty() {
                "Notes"
            } else {
                "Endnotes"
            };
            let mut head = Para::new(PKind::RefHeading, "title", vec![Run::plain(heading)]);
            head.fmt.keep_next = Some(true);
            head.fmt.align = Some(TextAlign::Center);
            add.push(Block::P(head));
            for (i, n) in self.endnotes.iter().enumerate() {
                let mut runs = vec![Run::plain(&format!("{}. ", self.endnote_label(i as u32 + 1)))];
                runs.extend(n.iter().cloned());
                let mut p = Para::new(PKind::Body, "normal", runs);
                p.bookmark = Some(format!("endnote-{}", i + 1));
                add.push(Block::P(p));
            }
        }
        self.blocks.splice(at..=at, add);
    }

    /// Write every note's and endnote's mark into its run.
    fn label_notes(&mut self) {
        let (ff, ef) = (self.footnote_format, self.endnote_format);
        let label = |runs: &mut Vec<Run>| {
            for r in runs.iter_mut() {
                if let Some(n) = r.note {
                    r.label = Some(format_number(n as u64, ff));
                } else if let Some(n) = r.endnote {
                    r.label = Some(format_number(n as u64, ef));
                }
            }
        };
        for b in &mut self.blocks {
            match b {
                Block::P(p) => label(&mut p.runs),
                Block::Table(t) => {
                    for c in t.rows.iter_mut().flatten() {
                        label(&mut c.runs);
                    }
                }
                _ => {}
            }
        }
    }
}

/// A page number written in a format.
pub fn format_number(n: u64, f: NumberFormat) -> String {
    match f {
        NumberFormat::Decimal => n.to_string(),
        NumberFormat::LowerRoman => roman(n),
        NumberFormat::UpperRoman => roman(n).to_uppercase(),
        NumberFormat::LowerLetter => letters(n),
        NumberFormat::UpperLetter => letters(n).to_uppercase(),
    }
}

/// `#rrggbb` as bytes.
pub fn rgb(s: &str) -> Option<[u8; 3]> {
    csm::layout::colour_ok(s).ok()?;
    let h = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([h(1)?, h(3)?, h(5)?])
}

fn twips(pt: f64) -> i32 {
    (pt * 20.0).round() as i32
}

/// Every named style: like Word's styles based on Normal, a style is Normal (the guide's, with
/// the student's changes) with what the guide sets differently for it, then the student's
/// changes to it. So a new typeface for Normal reaches every style that does not set its own.
pub fn resolve_styles(
    guide: DocumentStyle,
    user: &BTreeMap<String, ParagraphStyle>,
) -> BTreeMap<String, Style> {
    let preset = csm::layout::preset_styles(guide);
    let empty = ParagraphStyle::default();
    let normal = preset.get("normal").cloned().unwrap_or_default();
    let normal_now = normal.overlay(user.get("normal").unwrap_or(&empty));
    preset
        .iter()
        .map(|(k, p)| {
            let s = if k == "normal" {
                normal_now.clone()
            } else {
                normal_now
                    .overlay(&differs(p, &normal))
                    .overlay(user.get(k).unwrap_or(&empty))
            };
            (k.clone(), style_of(&s, None))
        })
        .collect()
}

/// The fields of `s` that differ from `base`.
fn differs(s: &ParagraphStyle, base: &ParagraphStyle) -> ParagraphStyle {
    macro_rules! d {
        ($($f:ident),*) => { ParagraphStyle { $($f: if s.$f != base.$f { s.$f.clone() } else { None }),* } };
    }
    d!(
        font,
        size,
        bold,
        italic,
        underline,
        small_caps,
        color,
        align,
        line_spacing,
        space_before,
        space_after,
        indent_left,
        indent_right,
        indent_first,
        keep_next,
        keep_lines,
        page_break_before,
        widow_control
    )
}

/// A style from a complete preset style with the student's changes on top.
fn style_of(base: &ParagraphStyle, over: Option<&ParagraphStyle>) -> Style {
    let s = match over {
        Some(o) => base.overlay(o),
        None => base.clone(),
    };
    Style {
        font: s.font.unwrap_or(FontFamily::Times),
        size: (s.size.unwrap_or(12.0) * 2.0).round() as u32,
        bold: s.bold.unwrap_or(false),
        italic: s.italic.unwrap_or(false),
        underline: s.underline.unwrap_or(false),
        small_caps: s.small_caps.unwrap_or(false),
        color: s.color.as_deref().and_then(rgb).unwrap_or([0, 0, 0]),
        align: s.align.unwrap_or(TextAlign::Left),
        line: (s.line_spacing.unwrap_or(2.0) * 240.0).round() as u32,
        before: twips(s.space_before.unwrap_or(0.0)),
        after: twips(s.space_after.unwrap_or(0.0)),
        left: twips(s.indent_left.unwrap_or(0.0)),
        right: twips(s.indent_right.unwrap_or(0.0)),
        first: twips(s.indent_first.unwrap_or(0.0)),
        keep_next: s.keep_next.unwrap_or(false),
        keep_lines: s.keep_lines.unwrap_or(false),
        page_break_before: s.page_break_before.unwrap_or(false),
        widow: s.widow_control.unwrap_or(true),
    }
}

fn document_style(s: CitationStyle) -> DocumentStyle {
    match s {
        CitationStyle::Mla9 => DocumentStyle::Mla9,
        CitationStyle::Chicago17Notes | CitationStyle::Chicago17AuthorDate => DocumentStyle::Chicago17,
        CitationStyle::Ieee => DocumentStyle::Ieee,
        _ => DocumentStyle::Apa7,
    }
}

/// A section from its setup (every field resolved) and how it starts.
fn section_of(s: &SectionSetup, start: Start) -> Section {
    let (pw, ph) = match s.size.unwrap_or(PageSize::Letter) {
        PageSize::Custom => (s.width.unwrap_or(612.0), s.height.unwrap_or(792.0)),
        other => other.points().unwrap_or((612.0, 792.0)),
    };
    let landscape = s.orientation == Some(Orientation::Landscape);
    let (w, h) = if landscape {
        (ph.max(pw), pw.min(ph))
    } else {
        (pw, ph)
    };
    let t = |v: Option<f64>, d: f64| twips(v.unwrap_or(d)).max(0) as u32;
    Section {
        start,
        size: s.size.unwrap_or(PageSize::Letter),
        width: t(Some(w), 612.0),
        height: t(Some(h), 792.0),
        landscape,
        top: t(s.margin_top, 72.0),
        bottom: t(s.margin_bottom, 72.0),
        left: t(s.margin_left, 72.0),
        right: t(s.margin_right, 72.0),
        gutter: t(s.gutter, 0.0),
        mirror: s.mirror_margins.unwrap_or(false),
        columns: s.columns.unwrap_or(1).clamp(1, 3),
        gap: t(s.column_gap, 36.0),
        header: s.header.clone().unwrap_or_default(),
        footer: s.footer.clone().unwrap_or_default(),
        different_first: s.different_first_page.unwrap_or(false),
        first_header: s.first_header.clone().unwrap_or_default(),
        first_footer: s.first_footer.clone().unwrap_or_default(),
        odd_even: s.different_odd_even.unwrap_or(false),
        even_header: s.even_header.clone().unwrap_or_default(),
        even_footer: s.even_footer.clone().unwrap_or_default(),
        number_format: s.page_number_format.unwrap_or(NumberFormat::Decimal),
        number_start: s.page_number_start,
        line_numbers: s.line_numbers.unwrap_or(false),
        line_restart: s.line_number_restart.unwrap_or(LineNumberRestart::Page),
        around_index: false,
    }
}

fn style_ref_heading(s: CitationStyle) -> &'static str {
    match s {
        CitationStyle::Mla9 => "Works Cited",
        CitationStyle::Chicago17Notes => "Bibliography",
        _ => "References",
    }
}

fn p(kind: PKind, style: &str, align: Option<TextAlign>, runs: Vec<Run>) -> Block {
    let mut para = Para::new(kind, style, runs);
    para.fmt.align = align;
    if style == "normal" {
        para.fmt.first = Some(0);
    }
    Block::P(para)
}

/// What a cross-reference can point at.
#[derive(Debug, Clone)]
struct Target {
    /// "Figure 2", "Table 1", or a heading's or paragraph's words.
    label: String,
    /// A figure's or table's title, a heading's words, a paragraph's first words.
    text: String,
}

/// Bullet or number marker for item `n` of a list at `level` in `style` (`path`: the numbers
/// of the items it sits in, for outline numbering).
pub fn marker(style: &str, ordered: bool, level: u8, n: u64, path: &[u64]) -> String {
    if !ordered {
        return match style {
            "circle" => "\u{25E6}",
            "square" => "\u{25AA}",
            "dash" => "\u{2013}",
            "disc" => "\u{2022}",
            _ => {
                if level.is_multiple_of(2) {
                    "\u{2022}"
                } else {
                    "\u{2013}"
                }
            }
        }
        .to_string();
    }
    match style {
        "decimal" => format!("{n}."),
        "decimalParen" => format!("{n})"),
        "lowerAlpha" => format!("{}.", letters(n)),
        "lowerAlphaParen" => format!("{})", letters(n)),
        "upperAlpha" => format!("{}.", letters(n).to_uppercase()),
        "lowerRoman" => format!("{}.", roman(n)),
        "lowerRomanParen" => format!("{})", roman(n)),
        "upperRoman" => format!("{}.", roman(n).to_uppercase()),
        "outline" => {
            let mut parts: Vec<String> = path.iter().map(u64::to_string).collect();
            parts.push(n.to_string());
            format!("{}.", parts.join("."))
        }
        _ => list_marker(true, level, n),
    }
}

/// The marker for item number `n` of a list at `level` (Word's defaults: 1., a., i.; •, –).
pub fn list_marker(ordered: bool, level: u8, n: u64) -> String {
    if ordered {
        match level % 3 {
            0 => format!("{n}."),
            1 => format!("{}.", letters(n)),
            _ => format!("{}.", roman(n)),
        }
    } else if level.is_multiple_of(2) {
        "\u{2022}".to_string()
    } else {
        "\u{2013}".to_string()
    }
}
fn roman(mut n: u64) -> String {
    let mut s = String::new();
    for (v, r) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn letters(mut n: u64) -> String {
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The end of a web address or DOI written in running text: trailing punctuation that closes
/// the sentence is not part of it.
fn trim_link(s: &str) -> &str {
    let mut t = s;
    loop {
        let Some(c) = t.chars().last() else {
            return t;
        };
        let unbalanced_paren = c == ')' && t.matches('(').count() < t.matches(')').count();
        if matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | '>' | '\u{201D}' | '\u{2019}' | '"' | '\''
        ) || unbalanced_paren
        {
            t = &t[..t.len() - c.len_utf8()];
        } else {
            return t;
        }
    }
}

/// Find links in text: `https://…`, `http://…`, and `doi: 10.…` / `doi:10.…` (linked to
/// `https://doi.org/…`). Returns (start, end, href) byte ranges of the linked text.
pub fn find_links(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut i = 0;
    while i < text.len() {
        let rest = &lower[i..];
        let at_word_start = i == 0 || !text[..i].chars().last().is_some_and(char::is_alphanumeric);
        if at_word_start && (rest.starts_with("https://") || rest.starts_with("http://")) {
            let end = text[i..].find(char::is_whitespace).map_or(text.len(), |e| i + e);
            let url = trim_link(&text[i..end]);
            if url.len() > 8 {
                out.push((i, i + url.len(), url.to_string()));
            }
            i = end;
            continue;
        }
        if at_word_start && rest.starts_with("doi:") {
            let mut s = i + 4;
            while text[s..].starts_with(' ') {
                s += 1;
            }
            if text[s..].starts_with("10.") {
                let end = text[s..].find(char::is_whitespace).map_or(text.len(), |e| s + e);
                let doi = trim_link(&text[s..end]);
                out.push((s, s + doi.len(), format!("https://doi.org/{doi}")));
                i = end;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// Split runs so that each web address or DOI is its own run carrying its link.
pub fn linkify(runs: Vec<Run>) -> Vec<Run> {
    let mut out = Vec::with_capacity(runs.len());
    for r in runs {
        if r.link.is_some() || r.text.is_empty() {
            out.push(r);
            continue;
        }
        let found = find_links(&r.text);
        if found.is_empty() {
            out.push(r);
            continue;
        }
        let mut at = 0;
        for (s, e, href) in found {
            if s > at {
                out.push(Run {
                    text: r.text[at..s].to_string(),
                    ..r.clone()
                });
            }
            out.push(Run {
                text: r.text[s..e].to_string(),
                link: Some(href),
                ..r.clone()
            });
            at = e;
        }
        if at < r.text.len() {
            out.push(Run {
                text: r.text[at..].to_string(),
                ..r.clone()
            });
        }
    }
    out
}

/// Source ids in the order they are first cited in the body.
fn first_citation_order(body: &Value, out: &mut Vec<String>, seen: &mut HashSet<String>) {
    if body.get("type").and_then(Value::as_str) == Some("citation") {
        if let Some(ids) = body.pointer("/attrs/sourceIds").and_then(Value::as_array) {
            for id in ids.iter().filter_map(Value::as_str) {
                if seen.insert(id.to_string()) {
                    out.push(id.to_string());
                }
            }
        }
    }
    // A figure reproduced from a source credits it, so the source is in the reference list.
    if body.get("type").and_then(Value::as_str) == Some("image") {
        if let Some(id) = body.pointer("/attrs/sourceId").and_then(Value::as_str) {
            if seen.insert(id.to_string()) {
                out.push(id.to_string());
            }
        }
    }
    if let Some(c) = body.get("content").and_then(Value::as_array) {
        for x in c {
            first_citation_order(x, out, seen);
        }
    }
}

fn parse_locator(s: &str) -> Locator {
    let t = s.trim();
    let strip = |p: &str| t.strip_prefix(p).map(|r| r.trim().to_string());
    if let Some(r) = strip("pp.").or_else(|| strip("p.")) {
        return Locator::Page(r);
    }
    if let Some(r) = strip("para.").or_else(|| strip("par.")) {
        return Locator::Paragraph(r);
    }
    if t.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Locator::Page(t.to_string());
    }
    Locator::Section(t.to_string())
}

struct Builder<'a> {
    /// Each chart's data in words, by its passage id, when the student asked for a data table
    /// for screen readers (ADR-0077): added to the picture's alt text.
    chart_data: HashMap<String, String>,
    style: CitationStyle,
    bib: Bibliography,
    known: HashSet<String>,
    notes: Vec<Vec<Run>>,
    endnotes: Vec<Vec<Run>>,
    /// Index entries met so far.
    index: Vec<IndexMark>,
    /// The student's section (counting their section breaks) each endnote is in (ADR-0076).
    endnote_sections: Vec<usize>,
    /// Section breaks the student made so far.
    student_sections: usize,
    /// The paper is in Spanish (index "Véase").
    spanish: bool,
    noted: HashSet<String>,
    styles: &'a BTreeMap<String, Style>,
    /// Lists started so far (numbers each list).
    lists: u32,
    /// How deeply the current list is nested.
    list_depth: u8,
    /// The last numbered list at each depth: its id and the number after its last item.
    last_ordered: HashMap<u8, (u32, u64)>,
    /// Numbers of the items the current list sits in (outline numbering).
    path: Vec<u64>,
    targets: HashMap<String, Target>,
    bookmarks: HashMap<String, String>,
    /// Contents entries: headings (level, words, segment), figures and tables (words, segment).
    headings: Vec<(u8, String, String)>,
    figures: Vec<(String, String)>,
    tables: Vec<(String, String)>,
    /// Captioned code listings, for a List of Listings (wave 17).
    listings: Vec<(String, String)>,
    tables_seen: u32,
    /// How captions are numbered (with chapters or not, per label).
    captions: Option<csm::layout::CaptionSetup>,
    /// Section setups so far (each break's setup on top of the one before).
    setup: SectionSetup,
    sections: Vec<Section>,
    /// Equation numbers by label, and listing numbers, decided before the body is built.
    numbers: crate::mathcode::Numbers,
}

fn words_of(n: &Value) -> String {
    let mut s = String::new();
    fn go(n: &Value, s: &mut String) {
        if let Some(t) = n.get("text").and_then(Value::as_str) {
            s.push_str(t);
        }
        if n.get("type").and_then(Value::as_str) == Some("hardBreak") {
            s.push(' ');
        }
        for c in n.get("content").and_then(Value::as_array).into_iter().flatten() {
            go(c, s);
        }
    }
    go(n, &mut s);
    s.trim().to_string()
}

fn seg_of(n: &Value) -> Option<String> {
    n.pointer("/attrs/segmentId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn figure_label(style: CitationStyle, n: u32) -> String {
    match style {
        CitationStyle::Mla9 | CitationStyle::Ieee => format!("Fig. {n}"),
        _ => format!("Figure {n}"),
    }
}

pub fn table_label(style: CitationStyle, n: u32) -> String {
    table_label_numbered(style, &csm::layout::CaptionNumber { chapter: None, n })
}

/// A figure's label with its number as numbered (with the chapter when asked: "Figure 2-3").
pub fn figure_label_numbered(style: CitationStyle, n: &csm::layout::CaptionNumber) -> String {
    match style {
        CitationStyle::Mla9 | CitationStyle::Ieee => format!("Fig. {}", n.plain()),
        _ => format!("Figure {}", n.plain()),
    }
}

/// A table's label with its number as numbered ("Table 2-3", IEEE's "TABLE 2-III").
pub fn table_label_numbered(style: CitationStyle, n: &csm::layout::CaptionNumber) -> String {
    match style {
        CitationStyle::Ieee => format!("TABLE {}", n.format(|k| roman(k as u64).to_uppercase())),
        _ => format!("Table {}", n.plain()),
    }
}

/// A paragraph's own formatting, from its attributes (points to twips).
fn para_fmt(a: &Value) -> ParaFmt {
    let num = |k: &str| a.get(k).and_then(Value::as_f64);
    let flag = |k: &str| a.get(k).and_then(Value::as_bool);
    ParaFmt {
        align: a
            .get("textAlign")
            .and_then(Value::as_str)
            .and_then(TextAlign::parse),
        line: num("lineHeight").map(|l| (l * 240.0).round() as u32),
        before: num("spaceBefore").map(twips),
        after: num("spaceAfter").map(twips),
        left: num("indentLeft").map(twips),
        right: num("indentRight").map(twips),
        first: num("indentFirst").map(twips),
        keep_next: flag("keepNext"),
        keep_lines: flag("keepLines"),
        page_break_before: flag("pageBreakBefore"),
        widow: flag("widowControl"),
        no_hyphen: flag("noHyphen"),
        tabs: a
            .get("tabs")
            .and_then(Value::as_array)
            .map(|t| t.iter().filter_map(Value::as_f64).map(twips).collect()),
    }
}

impl Builder<'_> {
    /// Number figures and tables, and note every place a cross-reference or contents list can
    /// point at, in the order of the paper.
    fn collect(&mut self, body: &Value) {
        use csm::layout::{CaptionCounter, CaptionKind};
        let mut count = CaptionCounter::new(self.captions.as_ref());
        let mut items: Vec<&Value> = Vec::new();
        fn flat<'v>(n: &'v Value, out: &mut Vec<&'v Value>) {
            out.push(n);
            for c in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                flat(c, out);
            }
        }
        flat(body, &mut items);
        for (i, n) in items.iter().enumerate() {
            let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
            let seg = seg_of(n);
            match ty {
                // A chart made from a table counts as a figure, as a picture does (ADR-0075).
                "image" | "chart" => {
                    let label = figure_label_numbered(self.style, &count.next(CaptionKind::Figure));
                    let title = n
                        .pointer("/attrs/figureTitle")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .filter(|t| !t.trim().is_empty())
                        .or_else(|| {
                            // An older figure: its caption, written after it.
                            items[i + 1..]
                                .iter()
                                .take(3)
                                .find(|c| c.get("type").and_then(Value::as_str) == Some("caption"))
                                .map(|c| words_of(c))
                        })
                        .unwrap_or_default();
                    if let Some(s) = seg {
                        let entry = if title.is_empty() || title.starts_with(&label) {
                            if title.is_empty() {
                                label.clone()
                            } else {
                                title.clone()
                            }
                        } else {
                            format!("{label}. {title}")
                        };
                        self.figures.push((entry, s.clone()));
                        self.targets.insert(s, Target { label, text: title });
                    }
                }
                "table" => {
                    let label = table_label_numbered(self.style, &count.next(CaptionKind::Table));
                    let title = n
                        .pointer("/attrs/tableTitle")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if let Some(s) = seg {
                        let entry = if title.is_empty() {
                            label.clone()
                        } else {
                            format!("{label}. {title}")
                        };
                        self.tables.push((entry, s.clone()));
                        self.targets.insert(s, Target { label, text: title });
                    }
                }
                // A captioned listing ("Listing 2-1"): numbered, listed and a cross-reference target.
                "codeBlock"
                    if n.pointer("/attrs/caption")
                        .and_then(Value::as_str)
                        .is_some_and(|c| !c.trim().is_empty()) =>
                {
                    let label = format!("Listing {}", count.next(CaptionKind::Listing).plain());
                    let title = n
                        .pointer("/attrs/caption")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if let Some(s) = seg {
                        self.numbers.set_listing(&s, &label);
                        self.listings.push((format!("{label}. {title}"), s.clone()));
                        self.targets.insert(s, Target { label, text: title });
                    }
                }
                "heading" => {
                    let level = n
                        .pointer("/attrs/level")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 6) as u8;
                    count.heading(u64::from(level));
                    let w = words_of(n);
                    if let Some(s) = seg {
                        self.headings.push((level, w.clone(), s.clone()));
                        self.targets.insert(
                            s,
                            Target {
                                label: w.clone(),
                                text: w,
                            },
                        );
                    }
                }
                "paragraph" | "caption" => {
                    if let Some(s) = seg {
                        let w: String = words_of(n).chars().take(80).collect();
                        self.targets.entry(s).or_insert(Target {
                            label: w.clone(),
                            text: w,
                        });
                    }
                }
                _ => {}
            }
            if let (Some(b), Some(s)) = (n.pointer("/attrs/bookmark").and_then(Value::as_str), seg_of(n)) {
                self.bookmarks.insert(b.to_string(), s);
            }
        }
    }

    /// A link inside the paper: `#seg_…` or `#bookmark`, as the passage's segment id.
    fn anchor(&self, href: &str) -> Option<String> {
        let t = href.strip_prefix('#')?;
        Some(self.bookmarks.get(t).cloned().unwrap_or_else(|| t.to_string()))
    }

    /// The citation as text (or as a note reference for Chicago notes).
    fn citation(&mut self, attrs: &Value) -> Run {
        let ids: Vec<String> = attrs
            .get("sourceIds")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let loc = attrs
            .get("locator")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(parse_locator);
        let loc = if ids.len() == 1 { loc } else { None };
        if ids.is_empty() || ids.iter().any(|i| !self.known.contains(i)) {
            return Run::plain(if self.style == CitationStyle::Ieee {
                "[missing source]"
            } else {
                "(missing source)"
            });
        }
        if self.style == CitationStyle::Chicago17Notes {
            let mut parts = Vec::new();
            for id in &ids {
                let first = self.noted.insert(id.clone());
                let n = if first {
                    self.bib.note(id, loc.as_ref())
                } else {
                    self.bib.in_text(id, loc.as_ref(), false)
                };
                if let Some(n) = n {
                    parts.push(n.trim_end_matches('.').to_string());
                }
            }
            self.notes
                .push(vec![Run::plain(&format!("{}.", parts.join("; ")))]);
            return Run {
                note: Some(self.notes.len() as u32),
                ..Default::default()
            };
        }
        let each: Vec<String> = ids
            .iter()
            .filter_map(|id| self.bib.in_text(id, loc.as_ref(), false))
            .collect();
        let text = if each.len() == 1 {
            format!(" {}", each[0])
        } else if self.style == CitationStyle::Ieee {
            format!(" {}", each.join(", "))
        } else {
            // "(A, 2020; B, 2021)"
            let inner: Vec<&str> = each
                .iter()
                .map(|s| s.trim_start_matches('(').trim_end_matches(')'))
                .collect();
            format!(" ({})", inner.join("; "))
        };
        // A citation is never hyphenated (ADR-0076).
        Run {
            whole: true,
            ..Run::plain(&text)
        }
    }

    fn text_run(&self, n: &Value) -> Run {
        let marks: Vec<&Value> = n
            .get("marks")
            .and_then(Value::as_array)
            .map(|m| m.iter().collect())
            .unwrap_or_default();
        let has = |t: &str| {
            marks
                .iter()
                .any(|m| m.get("type").and_then(Value::as_str) == Some(t))
        };
        let attr = |t: &str, k: &str| -> Option<&Value> {
            marks
                .iter()
                .find(|m| m.get("type").and_then(Value::as_str) == Some(t))
                .and_then(|m| m.get("attrs"))
                .and_then(|a| a.get(k))
        };
        let href = attr("link", "href").and_then(Value::as_str);
        let link = href
            .filter(|h| {
                let h = h.to_ascii_lowercase();
                h.starts_with("https://") || h.starts_with("http://") || h.starts_with("mailto:")
            })
            .map(str::to_string);
        Run {
            text: n.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            bold: has("bold"),
            italic: has("italic"),
            underline: has("underline"),
            strike: has("strike"),
            small_caps: has("smallCaps"),
            vert: if has("superscript") {
                Vert::Super
            } else if has("subscript") {
                Vert::Sub
            } else {
                Vert::Base
            },
            font: attr("textStyle", "fontFamily")
                .and_then(Value::as_str)
                .and_then(FontFamily::parse),
            size: attr("textStyle", "fontSize")
                .and_then(Value::as_f64)
                .map(|s| (s * 2.0).round() as u32),
            color: attr("textStyle", "color").and_then(Value::as_str).and_then(rgb),
            highlight: attr("highlight", "color").and_then(Value::as_str).and_then(rgb),
            link,
            anchor: href.and_then(|h| self.anchor(h)),
            ..Default::default()
        }
    }

    fn inlines(&mut self, content: Option<&Value>, out: &mut Vec<Run>) {
        let Some(items) = content.and_then(Value::as_array) else {
            return;
        };
        for n in items {
            let before = out.len();
            self.inline(n, out);
            let ids = comment_ids(n);
            if !ids.is_empty() {
                for r in &mut out[before..] {
                    for id in &ids {
                        if !r.comments.contains(id) {
                            r.comments.push(*id);
                        }
                    }
                }
            }
        }
    }

    fn inline(&mut self, n: &Value, out: &mut Vec<Run>) {
        {
            match n.get("type").and_then(Value::as_str) {
                Some("text") => out.push(self.text_run(n)),
                Some("hardBreak") => out.push(Run {
                    line_break: true,
                    ..Default::default()
                }),
                Some("citation") => {
                    let r = self.citation(n.get("attrs").unwrap_or(&Value::Null));
                    // A citation directly after a space doesn't need its own leading space.
                    let r = if out.last().is_some_and(|l| l.text.ends_with(' ')) && r.text.starts_with(' ') {
                        Run {
                            text: r.text[1..].to_string(),
                            ..r
                        }
                    } else {
                        r
                    };
                    out.push(r);
                }
                Some("math") => out.push(Run {
                    math: Some(
                        n.pointer("/attrs/latex")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    ),
                    ..Default::default()
                }),
                Some("eqref") => {
                    let label = n.pointer("/attrs/label").and_then(Value::as_str).unwrap_or("");
                    out.push(Run::plain(&self.numbers.reference(label)));
                }
                Some("footnote") => {
                    let t = n.pointer("/attrs/text").and_then(Value::as_str).unwrap_or("");
                    if n.pointer("/attrs/kind").and_then(Value::as_str) == Some("endnote") {
                        self.endnotes.push(vec![Run::plain(t)]);
                        self.endnote_sections.push(self.student_sections);
                        out.push(Run {
                            endnote: Some(self.endnotes.len() as u32),
                            ..Default::default()
                        });
                    } else {
                        self.notes.push(vec![Run::plain(t)]);
                        out.push(Run {
                            note: Some(self.notes.len() as u32),
                            ..Default::default()
                        });
                    }
                }
                Some("indexEntry") => {
                    let term = n
                        .pointer("/attrs/term")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if term.is_empty() {
                        return;
                    }
                    let sub = n
                        .pointer("/attrs/sub")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let see = n
                        .pointer("/attrs/see")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let dest = format!("ix-{}", self.index.len() + 1);
                    // Word's XE field separates a subentry with a colon.
                    let xe = match &sub {
                        Some(s) => format!("{term}:{s}"),
                        None => term.to_string(),
                    };
                    self.index.push(IndexMark {
                        term: term.to_string(),
                        sub,
                        dest: dest.clone(),
                        see: see.clone(),
                    });
                    out.push(Run {
                        dest: Some(dest),
                        xe: Some(xe.replace('"', "")),
                        // Word prints the \t text as it is: "See Other" ("Véase …" in Spanish).
                        xe_see: see.map(|s| {
                            let w = if self.spanish { "V\u{e9}ase" } else { "See" };
                            format!("{w} {}", s.replace('"', ""))
                        }),
                        ..Default::default()
                    });
                }
                Some("crossRef") => {
                    let t = n
                        .pointer("/attrs/targetId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let show = n
                        .pointer("/attrs/show")
                        .and_then(Value::as_str)
                        .unwrap_or("label");
                    let Some(target) = self.targets.get(&t).cloned() else {
                        out.push(Run::plain("[missing cross-reference]"));
                        return;
                    };
                    let linked = |text: String| Run {
                        text,
                        anchor: Some(t.clone()),
                        ..Default::default()
                    };
                    let page = Run {
                        text: "?".into(),
                        anchor: Some(t.clone()),
                        page_of: Some(t.clone()),
                        ..Default::default()
                    };
                    match show {
                        "text" => out.push(linked(if target.text.is_empty() {
                            target.label
                        } else {
                            target.text
                        })),
                        "page" => out.push(page),
                        "labelPage" => {
                            out.push(linked(format!("{} on page ", target.label)));
                            out.push(page);
                        }
                        _ => out.push(linked(target.label)),
                    }
                }
                _ => self.inlines(n.get("content"), out),
            }
        }
    }

    fn para(&mut self, n: &Value, kind: PKind, style: &str) -> Para {
        let mut runs = Vec::new();
        self.inlines(n.get("content"), &mut runs);
        let a = n.get("attrs").cloned().unwrap_or(Value::Null);
        Para {
            kind,
            style: style.to_string(),
            fmt: para_fmt(&a),
            indent: 0,
            runs,
            seg: seg_of(n),
            bookmark: a.get("bookmark").and_then(Value::as_str).map(str::to_string),
        }
    }

    fn base_left(&self, style: &str) -> i32 {
        self.styles.get(style).map(|s| s.left).unwrap_or(0)
    }

    fn blocks(&mut self, content: Option<&Value>, out: &mut Vec<Block>, depth: u8, quote: u8) {
        let Some(items) = content.and_then(Value::as_array) else {
            return;
        };
        for (at, n) in items.iter().enumerate() {
            let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
            match ty {
                "paragraph" => {
                    let named = n.pointer("/attrs/styleId").and_then(Value::as_str);
                    let (kind, style) = match named {
                        Some("references") => (PKind::Reference, "references"),
                        Some("caption") => (PKind::Caption, "caption"),
                        Some(s @ ("title" | "abstract" | "quote" | "normal")) => {
                            (if s == "quote" { PKind::Quote } else { PKind::Body }, s)
                        }
                        _ if quote > 0 => (PKind::Quote, "quote"),
                        _ => (PKind::Body, "normal"),
                    };
                    let mut para = self.para(n, kind, style);
                    para.indent = depth;
                    // Nested quotations step in half an inch each beyond the style's indent.
                    if quote > 1 && para.fmt.left.is_none() {
                        para.fmt.left = Some(self.base_left("quote") + 720 * (quote as i32 - 1));
                    }
                    out.push(Block::P(para));
                }
                "heading" => {
                    let level = n
                        .pointer("/attrs/level")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 6) as u8;
                    let para = self.para(n, PKind::Heading(level), &format!("heading{level}"));
                    out.push(Block::P(para));
                }
                "bulletList" | "orderedList" => {
                    let ordered = ty == "orderedList";
                    let level = self.list_depth;
                    let lstyle = n
                        .pointer("/attrs/listStyle")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            if ordered {
                                ["decimal", "lowerAlpha", "lowerRoman"][level as usize % 3].to_string()
                            } else if level.is_multiple_of(2) {
                                "disc".to_string()
                            } else {
                                "dash".to_string()
                            }
                        });
                    let continues = ordered
                        && n.pointer("/attrs/continueNumbering").and_then(Value::as_bool) == Some(true);
                    let (list, start) = match (continues, self.last_ordered.get(&level)) {
                        (true, Some(&(id, next))) => (id, next),
                        _ => {
                            self.lists += 1;
                            (
                                self.lists,
                                n.pointer("/attrs/start").and_then(Value::as_u64).unwrap_or(1),
                            )
                        }
                    };
                    self.list_depth += 1;
                    let mut number = start;
                    for item in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                        let mark = ListMark {
                            marker: marker(&lstyle, ordered, level, number, &self.path),
                            list,
                            ordered,
                            level,
                            start,
                            style: lstyle.clone(),
                        };
                        self.path.push(number);
                        let mut inner = Vec::new();
                        self.blocks(item.get("content"), &mut inner, depth + 1, quote);
                        self.path.pop();
                        let left =
                            720 * (depth as i32 + 1) + if quote > 0 { self.base_left("quote") } else { 0 };
                        let mut first = true;
                        for b in inner {
                            match b {
                                Block::P(mut para)
                                    if first && matches!(para.kind, PKind::Body | PKind::Quote) =>
                                {
                                    para.kind = PKind::ListItem(mark.clone());
                                    para.fmt.left.get_or_insert(left);
                                    para.fmt.first.get_or_insert(-360);
                                    first = false;
                                    out.push(Block::P(para));
                                }
                                Block::P(mut para) if matches!(para.kind, PKind::Body | PKind::Quote) => {
                                    // A continuation paragraph: at the text, no first-line indent.
                                    para.kind = PKind::Quote;
                                    para.fmt.left.get_or_insert(left);
                                    para.fmt.first.get_or_insert(0);
                                    out.push(Block::P(para));
                                }
                                other => out.push(other),
                            }
                        }
                        number += 1;
                    }
                    self.list_depth -= 1;
                    if ordered {
                        self.last_ordered.insert(level, (list, number));
                    }
                }
                "blockquote" => self.blocks(n.get("content"), out, depth + 1, quote + 1),
                "table" => self.table(n, out),
                "textBox" => {
                    let mut paras = Vec::new();
                    for para in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                        let mut runs = Vec::new();
                        self.inlines(para.get("content"), &mut runs);
                        paras.push(runs);
                    }
                    out.push(Block::TextBox {
                        paras,
                        seg: seg_of(n),
                    });
                }
                "image" => out.push(Block::Image {
                    // A figure (a region of a picture or page) is supplied under its evidence
                    // id; a whole picture under its file id.
                    asset_id: n
                        .pointer("/attrs/evidenceId")
                        .and_then(Value::as_str)
                        .or_else(|| n.pointer("/attrs/assetId").and_then(Value::as_str))
                        .unwrap_or("")
                        .to_string(),
                    alt: n
                        .pointer("/attrs/alt")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    layout: PictureLayout::from_attrs(n.get("attrs").unwrap_or(&Value::Null)),
                }),
                "chart" => self.chart(n, out),
                "caption" => {
                    let mut para = self.para(n, PKind::Caption, "caption");
                    // A caption above a picture or table (a figure's label and title) stays on
                    // the page with what it names, unless the student set otherwise.
                    let next = items
                        .get(at + 1)
                        .and_then(|x| x.get("type"))
                        .and_then(Value::as_str);
                    if para.fmt.keep_next.is_none() && matches!(next, Some("caption" | "image" | "table")) {
                        para.fmt.keep_next = Some(true);
                    }
                    out.push(Block::P(para));
                }
                "pageBreak" => out.push(Block::PageBreak),
                "mathBlock" | "codeBlock" | "codeOutput" => {
                    if let Some(b) = self.numbers.block(n) {
                        out.push(b);
                    }
                }
                "horizontalRule" => out.push(Block::Rule),
                "sectionBreak" => {
                    let start = match n.pointer("/attrs/kind").and_then(Value::as_str) {
                        Some("continuous") => Start::Continuous,
                        Some("oddPage") => Start::OddPage,
                        Some("evenPage") => Start::EvenPage,
                        _ => Start::NextPage,
                    };
                    let over: SectionSetup = n
                        .pointer("/attrs/setup")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    self.setup = self.setup.then(&over);
                    self.sections.push(section_of(&self.setup, start));
                    self.student_sections += 1;
                    out.push(Block::SectionBreak(self.sections.len() - 1));
                }
                "tableOfContents" => {
                    let kind = n
                        .pointer("/attrs/kind")
                        .and_then(Value::as_str)
                        .unwrap_or("contents")
                        .to_string();
                    let levels = n
                        .pointer("/attrs/levels")
                        .and_then(Value::as_u64)
                        .unwrap_or(3)
                        .clamp(1, 6) as u8;
                    let title = match n.pointer("/attrs/title").and_then(Value::as_str) {
                        Some(t) => Some(t.trim().to_string()).filter(|t| !t.is_empty()),
                        None => Some(
                            match kind.as_str() {
                                "figures" => "List of Figures",
                                "tables" => "List of Tables",
                                "listings" => "List of Listings",
                                "index" => "Index",
                                _ => "Contents",
                            }
                            .to_string(),
                        ),
                    };
                    if kind == "index" {
                        let columns = n
                            .pointer("/attrs/columns")
                            .and_then(Value::as_u64)
                            .unwrap_or(1)
                            .clamp(1, 2) as u8;
                        let letters = n.pointer("/attrs/letters").and_then(Value::as_bool) == Some(true);
                        let here = self.sections.last().map(|s| s.columns).unwrap_or(1);
                        if columns == 2 && here == 1 {
                            // Two columns: the title across the page, then the entries between
                            // continuous section breaks (as Word's INDEX \c "2" is set).
                            if let Some(t) = &title {
                                let mut p = Para::new(PKind::Front, "title", vec![Run::plain(t)]);
                                p.fmt.keep_next = Some(true);
                                out.push(Block::P(p));
                            }
                            for cols in [2u8, 1] {
                                let mut sec = section_of(&self.setup, Start::Continuous);
                                sec.columns = cols;
                                sec.number_start = None;
                                sec.around_index = true;
                                self.sections.push(sec);
                                out.push(Block::SectionBreak(self.sections.len() - 1));
                                if cols == 2 {
                                    out.push(Block::Index(Index {
                                        title: None,
                                        entries: Vec::new(),
                                        columns,
                                        letters,
                                        spanish: self.spanish,
                                    }));
                                }
                            }
                            continue;
                        }
                        // Filled in once the whole paper is read (entries may come after it).
                        out.push(Block::Index(Index {
                            title,
                            entries: Vec::new(),
                            columns,
                            letters,
                            spanish: self.spanish,
                        }));
                        continue;
                    }
                    let entry = |level: u8, text: &str, target: &str| TocEntry {
                        level,
                        text: text.to_string(),
                        target: target.to_string(),
                        page: "?".into(),
                    };
                    let entries = match kind.as_str() {
                        "figures" => self.figures.iter().map(|(t, s)| entry(1, t, s)).collect(),
                        "tables" => self.tables.iter().map(|(t, s)| entry(1, t, s)).collect(),
                        "listings" => self.listings.iter().map(|(t, s)| entry(1, t, s)).collect(),
                        _ => self
                            .headings
                            .iter()
                            .filter(|(l, _, _)| *l <= levels)
                            .map(|(l, t, s)| entry(*l, t, s))
                            .collect(),
                    };
                    out.push(Block::Toc(Toc { title, kind, entries }));
                }
                _ => self.blocks(n.get("content"), out, depth, quote),
            }
        }
    }

    /// A chart from a table (ADR-0075): its label and title as the style places a figure's
    /// (APA and Chicago above, MLA and IEEE below), the picture (drawn by `chart`, supplied under
    /// "chart:<passage>"), and a note naming the table its numbers come from.
    fn chart(&mut self, n: &Value, out: &mut Vec<Block>) {
        let seg = seg_of(n).unwrap_or_default();
        let label = self
            .targets
            .get(&seg)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| figure_label(self.style, 1));
        let title = n
            .pointer("/attrs/figureTitle")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let table = n
            .pointer("/attrs/table")
            .and_then(Value::as_str)
            .and_then(|t| self.targets.get(t))
            .map(|t| t.label.clone());
        let alt = n
            .pointer("/attrs/alt")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if title.is_empty() {
                    label.clone()
                } else {
                    title.clone()
                }
            });
        let cap = |runs: Vec<Run>, keep: bool| {
            let mut p = Para::new(PKind::Caption, "caption", runs);
            p.fmt.keep_next = Some(keep);
            Block::P(p)
        };
        // The data in words after the alt text, when asked for (screen readers read both).
        let alt = match self.chart_data.get(&seg) {
            Some(data) => format!("{alt} {data}"),
            None => alt,
        };
        let image = Block::Image {
            asset_id: format!("chart:{seg}"),
            alt,
            layout: PictureLayout::default(),
        };
        let italic = |t: &str| Run {
            text: t.to_string(),
            italic: true,
            ..Default::default()
        };
        match self.style {
            CitationStyle::Mla9 | CitationStyle::Ieee => {
                out.push(image);
                let mut runs = vec![Run::plain(&format!("{label}. "))];
                if !title.is_empty() {
                    runs.push(Run::plain(&format!("{}. ", title.trim_end_matches('.'))));
                }
                if let Some(t) = table {
                    runs.push(Run::plain(&format!("Data from {t}.")));
                }
                out.push(cap(runs, false));
            }
            _ => {
                out.push(cap(
                    vec![Run {
                        text: label,
                        bold: true,
                        ..Default::default()
                    }],
                    true,
                ));
                if !title.is_empty() {
                    out.push(cap(vec![italic(&title)], true));
                }
                out.push(image);
                if let Some(t) = table {
                    out.push(cap(
                        vec![italic("Note"), Run::plain(&format!(". Data from {t}."))],
                        false,
                    ));
                }
            }
        }
    }

    fn table(&mut self, n: &Value, out: &mut Vec<Block>) {
        self.tables_seen += 1;
        let a = n.get("attrs").cloned().unwrap_or(Value::Null);
        let title = a
            .get("tableTitle")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        // The caption goes above the table (every style's place) unless the student chose below
        // in References › Insert caption (ADR-0074).
        let below = a.get("captionPosition").and_then(Value::as_str) == Some("below");
        let mut caps: Vec<Block> = Vec::new();
        if !title.is_empty() {
            // Numbered like figures, the label and title above the table (APA, MLA, Chicago,
            // IEEE each as they print it).
            let label = seg_of(n)
                .and_then(|s| self.targets.get(&s))
                .map(|t| t.label.clone())
                .unwrap_or_else(|| table_label(self.style, self.tables_seen));
            let cap = |runs: Vec<Run>, align: Option<TextAlign>| {
                let mut p = Para::new(PKind::Caption, "caption", runs);
                p.fmt.keep_next = Some(!below);
                p.fmt.align = align;
                Block::P(p)
            };
            match self.style {
                CitationStyle::Ieee => {
                    caps.push(cap(vec![Run::plain(&label)], Some(TextAlign::Center)));
                    caps.push(cap(
                        vec![Run {
                            text: title,
                            small_caps: true,
                            ..Default::default()
                        }],
                        Some(TextAlign::Center),
                    ));
                }
                CitationStyle::Chicago17Notes | CitationStyle::Chicago17AuthorDate => {
                    caps.push(cap(vec![Run::plain(&format!("{label}. {title}"))], None));
                }
                CitationStyle::Mla9 => {
                    caps.push(cap(vec![Run::plain(&label)], None));
                    caps.push(cap(vec![Run::plain(&title)], None));
                }
                _ => {
                    caps.push(cap(
                        vec![Run {
                            text: label,
                            bold: true,
                            ..Default::default()
                        }],
                        None,
                    ));
                    caps.push(cap(
                        vec![Run {
                            text: title,
                            italic: true,
                            ..Default::default()
                        }],
                        None,
                    ));
                }
            }
        }
        let mut rows = Vec::new();
        let mut header = Vec::new();
        let mut widths: Vec<u32> = Vec::new();
        for (ri, row) in n
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut cells = Vec::new();
            let mut is_header = false;
            for cell in row.get("content").and_then(Value::as_array).into_iter().flatten() {
                let head = cell.get("type").and_then(Value::as_str) == Some("tableHeader");
                is_header |= head;
                let ca = cell.get("attrs").cloned().unwrap_or(Value::Null);
                let colspan = ca.get("colspan").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
                if ri == 0 {
                    let w: Vec<Option<f64>> = ca
                        .get("colwidth")
                        .and_then(Value::as_array)
                        .map(|w| w.iter().map(Value::as_f64).collect())
                        .unwrap_or_default();
                    for k in 0..colspan as usize {
                        widths.push(w.get(k).copied().flatten().map(|x| x.round() as u32).unwrap_or(0));
                    }
                }
                let mut runs = Vec::new();
                // Cell paragraphs joined with line breaks.
                for (k, para) in cell
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if k > 0 {
                        runs.push(Run {
                            line_break: true,
                            ..Default::default()
                        });
                    }
                    self.inlines(para.get("content"), &mut runs);
                }
                cells.push(Cell {
                    runs,
                    colspan,
                    rowspan: ca.get("rowspan").and_then(Value::as_u64).unwrap_or(1).max(1) as u32,
                    align: ca
                        .get("align")
                        .and_then(Value::as_str)
                        .and_then(TextAlign::parse)
                        .unwrap_or(TextAlign::Left),
                    valign: match ca.get("valign").and_then(Value::as_str) {
                        Some("middle") => VAlign::Middle,
                        Some("bottom") => VAlign::Bottom,
                        _ => VAlign::Top,
                    },
                    shade: ca.get("background").and_then(Value::as_str).and_then(rgb),
                    header: head,
                });
            }
            rows.push(cells);
            header.push(is_header);
        }
        // Widths given for some columns only: the others share the rest equally.
        if widths.iter().all(|w| *w == 0) {
            widths.clear();
        } else {
            let known: Vec<u32> = widths.iter().copied().filter(|w| *w > 0).collect();
            let avg = known.iter().sum::<u32>() / known.len().max(1) as u32;
            for w in &mut widths {
                if *w == 0 {
                    *w = avg.max(1);
                }
            }
        }
        out.push(Block::Table(Table {
            rows,
            header,
            widths,
            borders: match a.get("borders").and_then(Value::as_str) {
                Some("all") => Borders::All,
                Some("outer") => Borders::Outer,
                Some("horizontal") => Borders::Horizontal,
                Some("none") => Borders::None,
                _ => Borders::Academic,
            },
            border_color: a
                .get("borderColor")
                .and_then(Value::as_str)
                .and_then(rgb)
                .unwrap_or([0, 0, 0]),
            repeat_header: a.get("repeatHeader").and_then(Value::as_bool).unwrap_or(true),
            seg: seg_of(n),
        }));
        if below {
            out.extend(caps);
        } else {
            let at = out.len() - 1;
            out.splice(at..at, caps);
        }
    }
}

/// No braces in literal header text (they would read as fields).
fn literal(s: &str) -> String {
    s.replace(['{', '}'], "")
}

/// Front matter for the style.
fn front(style: CitationStyle, s: &Settings, title: &str) -> (Vec<Block>, bool) {
    let lines: Vec<&str> = [&s.author, &s.course, &s.instructor, &s.date]
        .into_iter()
        .filter_map(val)
        .collect();
    let line = |t: &str, align| p(PKind::Front, "normal", Some(align), vec![Run::plain(t)]);
    let title_line = || {
        let mut para = Para::new(PKind::Front, "title", vec![Run::plain(title)]);
        para.fmt.keep_next = Some(false);
        Block::P(para)
    };
    match style {
        CitationStyle::Mla9 => {
            // MLA: heading block at the top left, then the title centred; no title page.
            let mut b: Vec<Block> = lines.iter().map(|l| line(l, TextAlign::Left)).collect();
            b.push(title_line());
            (b, false)
        }
        CitationStyle::Ieee => {
            let mut b = vec![title_line()];
            for l in lines {
                b.push(line(l, TextAlign::Center));
            }
            (b, false)
        }
        _ => {
            // APA 7 student paper (and Chicago): a title page with the title in bold, a blank line,
            // then author, course, instructor and date, centred in the upper half; the title is
            // repeated in bold at the top of the first page of text.
            let blank = || p(PKind::Front, "normal", Some(TextAlign::Center), vec![]);
            let mut b = vec![blank(), blank(), blank(), title_line(), blank()];
            for l in lines {
                b.push(line(l, TextAlign::Center));
            }
            b.push(Block::PageBreak);
            b.push(title_line());
            (b, true)
        }
    }
}

fn val(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub fn build(body: &Value, settings: &Settings, sources: &[Source]) -> Result<Doc, ExportError> {
    if body.get("type").and_then(Value::as_str) != Some("doc") {
        return Err(ExportError::NotADocument);
    }
    let style = settings.citation_style();
    // Cited sources, in first-citation order; the style sorts them (except IEEE).
    let mut order = Vec::new();
    first_citation_order(body, &mut order, &mut HashSet::new());
    let by_id: HashMap<&str, &Source> = sources.iter().map(|s| (s.key.as_str(), s)).collect();
    let cited: Vec<Source> = order
        .iter()
        .filter_map(|k| by_id.get(k.as_str()).map(|s| (*s).clone()))
        .collect();
    let bib = Bibliography::new(style, &cited);
    let title = val(&settings.title).unwrap_or("Untitled").to_string();

    // Styles: the style guide's preset, then the student's changes.
    let layout = settings.layout.clone().unwrap_or_default();
    let guide = layout.preset.unwrap_or_else(|| document_style(style));
    let styles = resolve_styles(guide, &layout.styles);

    let header = match style {
        CitationStyle::Mla9 => {
            val(&settings.author).map(|a| a.split_whitespace().last().unwrap_or(a).to_string())
        }
        _ => val(&settings.running_head).map(|h| h.to_uppercase()),
    };
    let (mut blocks, title_page) = front(style, settings, &title);
    let number_title_page =
        style != CitationStyle::Chicago17Notes && style != CitationStyle::Chicago17AuthorDate;

    // The first section: the style guide's page with the student's setup on top; headers the
    // style guide prints unless the student wrote their own.
    let mut setup = csm::layout::preset_page(guide).then(&layout.page);
    setup.page_number_start = layout.page.page_number_start;
    if setup.header.is_none() {
        setup.header = Some(match (&header, style) {
            (Some(h), CitationStyle::Mla9) => HeaderFooterText {
                right: format!("{} {{page}}", literal(h)),
                ..Default::default()
            },
            (Some(h), _) => HeaderFooterText {
                left: literal(h),
                right: "{page}".into(),
                ..Default::default()
            },
            (None, _) => HeaderFooterText {
                right: "{page}".into(),
                ..Default::default()
            },
        });
        if title_page && !number_title_page && layout.page.different_first_page.is_none() {
            setup.different_first_page = Some(true);
            setup.first_header = Some(HeaderFooterText::default());
        }
    }
    let first = section_of(&setup, Start::NextPage);

    let mut b = Builder {
        style,
        bib,
        known: cited.iter().map(|s| s.key.clone()).collect(),
        notes: Vec::new(),
        endnotes: Vec::new(),
        index: Vec::new(),
        endnote_sections: Vec::new(),
        student_sections: 0,
        spanish: layout
            .language
            .as_deref()
            .is_some_and(|l| l.to_ascii_lowercase().starts_with("es")),
        noted: HashSet::new(),
        styles: &styles,
        lists: 0,
        list_depth: 0,
        last_ordered: HashMap::new(),
        path: Vec::new(),
        targets: HashMap::new(),
        bookmarks: HashMap::new(),
        headings: Vec::new(),
        figures: Vec::new(),
        tables: Vec::new(),
        listings: Vec::new(),
        tables_seen: 0,
        captions: layout.captions,
        setup,
        sections: vec![first],
        numbers: crate::mathcode::Numbers::of(body),
        chart_data: crate::chart::charts(body)
            .into_iter()
            .filter(|n| n.pointer("/attrs/dataTable").and_then(Value::as_bool) == Some(true))
            .filter_map(|n| {
                let table = crate::chart::find_segment(body, n.pointer("/attrs/table")?.as_str()?)
                    .filter(|t| t.get("type").and_then(Value::as_str) == Some("table"))?;
                let d = crate::chart::read(n, table)?;
                Some((seg_of(n)?, crate::chart::data_description(&d)))
            })
            .collect(),
    };
    b.collect(body);
    b.blocks(body.get("content"), &mut blocks, 0, 0);
    let entries = Index::of(&b.index);
    for blk in &mut blocks {
        if let Block::Index(x) = blk {
            x.entries = entries.clone();
        }
    }
    let notes_setup = layout.notes.clone().unwrap_or_default();
    // Endnotes are collected at the end of the paper, before the references or after them, or
    // at the end of each of the student's sections (the last one's before the references).
    let endnotes_here = !b.endnotes.is_empty() && notes_setup.place() == EndnotePlace::BeforeReferences;
    if endnotes_here {
        blocks.push(Block::Endnotes);
    }
    if !b.endnotes.is_empty() && notes_setup.place() == EndnotePlace::EndOfSection {
        let of = |s: usize| -> std::ops::Range<usize> {
            let first = b.endnote_sections.iter().position(|x| *x == s).unwrap_or(0);
            let count = b.endnote_sections.iter().filter(|x| **x == s).count();
            first..first + count
        };
        let mut out = Vec::with_capacity(blocks.len() + 4);
        let mut s = 0usize;
        for blk in blocks {
            if let Block::SectionBreak(n) = &blk {
                if !b.sections[*n].around_index {
                    let r = of(s);
                    if !r.is_empty() {
                        out.push(Block::SectionEndnotes(r));
                    }
                    s += 1;
                }
            }
            out.push(blk);
        }
        let r = of(s);
        if !r.is_empty() {
            out.push(Block::SectionEndnotes(r));
        }
        blocks = out;
    }

    // The reference list on a new page.
    let listed: Vec<&cite::Entry> = b.bib.entries().iter().filter(|e| e.formatted.listed).collect();
    if !listed.is_empty() {
        blocks.push(Block::PageBreak);
        let mut head = Para::new(
            PKind::RefHeading,
            "title",
            vec![Run::plain(style_ref_heading(style))],
        );
        head.fmt.keep_next = Some(true);
        head.fmt.align = Some(TextAlign::Center);
        blocks.push(Block::P(head));
        for e in listed {
            let mut runs = Vec::new();
            if let Some(n) = e.number {
                runs.push(Run::plain(&format!("[{n}] ")));
            }
            for r in &e.formatted.runs {
                runs.push(Run {
                    text: r.text.clone(),
                    italic: r.italic,
                    ..Default::default()
                });
            }
            blocks.push(Block::P(Para::new(PKind::Reference, "references", runs)));
        }
    }
    // Web addresses and DOIs become links in every format that has them.
    for blk in &mut blocks {
        match blk {
            Block::P(p) => p.runs = linkify(std::mem::take(&mut p.runs)),
            Block::Table(t) => {
                for cell in t.rows.iter_mut().flatten() {
                    cell.runs = linkify(std::mem::take(&mut cell.runs));
                }
            }
            _ => {}
        }
    }
    if !b.endnotes.is_empty() && notes_setup.place() == EndnotePlace::EndOfDocument {
        blocks.push(Block::Endnotes);
    }
    let notes = b.notes.into_iter().map(linkify).collect();
    let endnotes = b.endnotes.into_iter().map(linkify).collect();
    let sections = b.sections;
    let mut doc = Doc {
        style,
        title,
        author: val(&settings.author).unwrap_or("").to_string(),
        running_head: val(&settings.running_head)
            .map(str::to_uppercase)
            .unwrap_or_default(),
        blocks,
        notes,
        header,
        title_page,
        // APA 7 numbers the title page; Chicago counts it but does not show the number.
        number_title_page,
        styles,
        sections,
        footer: None,
        single_spaced: Vec::new(),
        comments: Vec::new(),
        endnotes,
        footnote_format: notes_setup.footnotes(),
        endnote_format: notes_setup.endnotes(),
        endnote_place: notes_setup.place(),
        hyphenate: layout.hyphenation == Some(csm::layout::Hyphenation::Automatic),
        language: layout.language.clone(),
    };
    doc.label_notes();
    Ok(doc)
}

/// A header or footer part with its fields filled in.
pub fn fill_fields(t: &str, doc: &Doc, page: &str, pages: &str) -> String {
    t.replace("{page}", page)
        .replace("{pages}", pages)
        .replace("{title}", &doc.title)
        .replace("{author}", &doc.author)
        .replace("{running_head}", &doc.running_head)
}
