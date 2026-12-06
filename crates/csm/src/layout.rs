//! Page layout and named paragraph styles of a paper (ADR-0047).
//!
//! A paper's layout lives in its settings (`DocumentSettings.layout`): the page setup of its first
//! section and the student's changes to its named styles. Every field is optional: what is not
//! set comes from the style guide's preset (APA 7, MLA 9, Chicago 17, IEEE), so a paper without
//! a layout (every paper written before this) looks exactly as it did. Later sections start at a
//! `sectionBreak` node whose `setup` attribute is a [`SectionSetup`] (unset fields carry over from
//! the section before).
//!
//! Lengths are in points (1/72 inch); font sizes in points; colours `#rrggbb`; line spacing a
//! multiple of single spacing (1, 1.15, 1.5, 2 …).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::document::DocumentStyle;

/// The named paragraph styles every paper has, in the order the style menu lists them.
pub const STYLE_IDS: [&str; 13] = [
    "normal",
    "title",
    "heading1",
    "heading2",
    "heading3",
    "heading4",
    "heading5",
    "heading6",
    "quote",
    "caption",
    "abstract",
    "references",
    "toc",
];

/// The typefaces Folio carries for papers (each is bundled for PDF; DOCX names the familiar face).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FontFamily {
    /// "Times New Roman" (PDF: Liberation Serif, the same metrics).
    Times,
    /// Source Serif 4.
    SourceSerif,
    /// "Arial" (PDF: Liberation Sans, the same metrics).
    Arial,
    /// "Courier New" (PDF: Liberation Mono, the same metrics).
    Courier,
}

impl FontFamily {
    pub const ALL: [FontFamily; 4] = [Self::Times, Self::SourceSerif, Self::Arial, Self::Courier];
    /// The id used in the document body (`textStyle.fontFamily`).
    pub fn id(self) -> &'static str {
        match self {
            Self::Times => "times",
            Self::SourceSerif => "source_serif",
            Self::Arial => "arial",
            Self::Courier => "courier",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == s)
    }
    /// The name Word and browsers know it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Times => "Times New Roman",
            Self::SourceSerif => "Source Serif 4",
            Self::Arial => "Arial",
            Self::Courier => "Courier New",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlign {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            "justify" => Self::Justify,
            _ => return None,
        })
    }
}

/// A named paragraph style, or the student's changes to one: every field unset means "as the
/// style guide sets it".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct ParagraphStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub font: Option<FontFamily>,
    /// Points.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub small_caps: Option<bool>,
    /// `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub align: Option<TextAlign>,
    /// Multiple of single spacing.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub space_before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub space_after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub indent_left: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub indent_right: Option<f64>,
    /// First-line indent; negative is a hanging indent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub indent_first: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub keep_next: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub keep_lines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page_break_before: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub widow_control: Option<bool>,
}

impl ParagraphStyle {
    /// Fields set in `over` replace those here.
    pub fn overlay(&self, over: &ParagraphStyle) -> ParagraphStyle {
        macro_rules! pick {
            ($($f:ident),*) => { ParagraphStyle { $($f: over.$f.clone().or_else(|| self.$f.clone())),* } };
        }
        pick!(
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

    pub fn check(&self) -> Result<(), String> {
        if let Some(s) = self.size {
            font_size_ok(s)?;
        }
        if let Some(c) = &self.color {
            colour_ok(c)?;
        }
        if let Some(l) = self.line_spacing {
            line_spacing_ok(l)?;
        }
        for v in [self.space_before, self.space_after].into_iter().flatten() {
            within(v, 0.0, 720.0, "Space before or after a paragraph")?;
        }
        for v in [self.indent_left, self.indent_right].into_iter().flatten() {
            within(v, -144.0, 720.0, "An indent")?;
        }
        if let Some(v) = self.indent_first {
            within(v, -720.0, 720.0, "A first-line indent")?;
        }
        Ok(())
    }
}

fn within(v: f64, lo: f64, hi: f64, what: &str) -> Result<(), String> {
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(())
    } else {
        Err(format!("{what} must be between {lo} and {hi} points."))
    }
}

/// Font sizes: 1–400 points, in half points.
pub fn font_size_ok(s: f64) -> Result<(), String> {
    if s.is_finite() && (1.0..=400.0).contains(&s) && (s * 2.0).fract() == 0.0 {
        Ok(())
    } else {
        Err("A font size must be 1 to 400 points, in half points.".into())
    }
}

/// Line spacing: 0.5 to 5 times single.
pub fn line_spacing_ok(l: f64) -> Result<(), String> {
    if l.is_finite() && (0.5..=5.0).contains(&l) {
        Ok(())
    } else {
        Err("Line spacing must be 0.5 to 5 times single.".into())
    }
}

/// A colour: `#rrggbb`.
pub fn colour_ok(c: &str) -> Result<(), String> {
    let b = c.as_bytes();
    if b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit) {
        Ok(())
    } else {
        Err("A colour must be written #rrggbb.".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PageSize {
    Letter,
    A4,
    Legal,
    A5,
    Custom,
}

impl PageSize {
    /// Width and height in points, portrait.
    pub fn points(self) -> Option<(f64, f64)> {
        Some(match self {
            Self::Letter => (612.0, 792.0),
            Self::A4 => (595.28, 841.89),
            Self::Legal => (612.0, 1008.0),
            Self::A5 => (419.53, 595.28),
            Self::Custom => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Orientation {
    Portrait,
    Landscape,
}

/// How page numbers are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NumberFormat {
    Decimal,
    LowerRoman,
    UpperRoman,
    LowerLetter,
    UpperLetter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LineNumberRestart {
    Page,
    Section,
    Continuous,
}

/// One header or footer: text flush left, centred and flush right. Fields are written in
/// braces: `{page}`, `{pages}`, `{title}`, `{author}`, `{running_head}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct HeaderFooterText {
    pub left: String,
    pub center: String,
    pub right: String,
}

impl HeaderFooterText {
    pub fn is_empty(&self) -> bool {
        self.left.is_empty() && self.center.is_empty() && self.right.is_empty()
    }
    fn check(&self) -> Result<(), String> {
        for s in [&self.left, &self.center, &self.right] {
            if s.chars().count() > 200 || s.chars().any(|c| c.is_control()) {
                return Err("A header or footer part must be one line of up to 200 characters.".into());
            }
        }
        Ok(())
    }
}

/// The page setup of a section. Unset fields are as in the section before (for the first
/// section: as the style guide sets them).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct SectionSetup {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<PageSize>,
    /// Custom page width and height in points (portrait), used when `size` is custom.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub orientation: Option<Orientation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub margin_top: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub margin_bottom: Option<f64>,
    /// With mirror margins: the inside margin.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub margin_left: Option<f64>,
    /// With mirror margins: the outside margin.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub margin_right: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub gutter: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mirror_margins: Option<bool>,
    /// 1 to 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub columns: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub column_gap: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub header: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub footer: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub different_first_page: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub first_header: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub first_footer: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub different_odd_even: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub even_header: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub even_footer: Option<HeaderFooterText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page_number_format: Option<NumberFormat>,
    /// Restart page numbering at this number.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page_number_start: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line_numbers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line_number_restart: Option<LineNumberRestart>,
}

impl SectionSetup {
    /// Fields set in `over` replace those here. A restart of page numbers does not carry over.
    pub fn then(&self, over: &SectionSetup) -> SectionSetup {
        macro_rules! pick {
            ($($f:ident),*) => { SectionSetup { $($f: over.$f.clone().or_else(|| self.$f.clone()),)* page_number_start: over.page_number_start } };
        }
        pick!(
            size,
            width,
            height,
            orientation,
            margin_top,
            margin_bottom,
            margin_left,
            margin_right,
            gutter,
            mirror_margins,
            columns,
            column_gap,
            header,
            footer,
            different_first_page,
            first_header,
            first_footer,
            different_odd_even,
            even_header,
            even_footer,
            page_number_format,
            line_numbers,
            line_number_restart
        )
    }

    pub fn check(&self) -> Result<(), String> {
        for v in [self.width, self.height].into_iter().flatten() {
            within(v, 144.0, 1728.0, "A page side")?;
        }
        if self.size == Some(PageSize::Custom) && (self.width.is_none() || self.height.is_none()) {
            return Err("A custom page size needs a width and a height.".into());
        }
        for v in [
            self.margin_top,
            self.margin_bottom,
            self.margin_left,
            self.margin_right,
        ]
        .into_iter()
        .flatten()
        {
            within(v, 0.0, 288.0, "A margin")?;
        }
        if let Some(g) = self.gutter {
            within(g, 0.0, 144.0, "The gutter")?;
        }
        if let Some(c) = self.columns {
            if !(1..=3).contains(&c) {
                return Err("A section has 1 to 3 columns.".into());
            }
        }
        if let Some(g) = self.column_gap {
            within(g, 0.0, 144.0, "The space between columns")?;
        }
        if self.page_number_start.is_some_and(|n| n > 100_000) {
            return Err("Page numbers restart at a number up to 100,000.".into());
        }
        for hf in [
            &self.header,
            &self.footer,
            &self.first_header,
            &self.first_footer,
            &self.even_header,
            &self.even_footer,
        ]
        .into_iter()
        .flatten()
        {
            hf.check()?;
        }
        Ok(())
    }
}

/// A paper's layout: which style guide's preset it starts from, the first section's page setup
/// and the student's changes to the named styles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct PaperLayout {
    /// The style guide whose styles and page the paper starts from; unset: the citation style.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub preset: Option<DocumentStyle>,
    pub page: SectionSetup,
    /// Changes to named styles, by style id ([`STYLE_IDS`]).
    pub styles: BTreeMap<String, ParagraphStyle>,
    /// How footnotes and endnotes are numbered and where endnotes go (References › Footnotes ↘);
    /// unset: footnotes 1, 2, 3 and endnotes i, ii, iii before the references, as Word.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notes: Option<NoteSetup>,
    /// Hyphenation (Layout › Hyphenation); unset: none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hyphenation: Option<Hyphenation>,
    /// The paper's language as a BCP 47 tag ("en-US", "en-GB", "es"); unset: English as the
    /// writing check reads it. The PDF hyphenates in en-US, en-GB and es (ADR-0076).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub language: Option<String>,
    /// Caption numbering (References › Insert caption › Numbering); unset: 1, 2, 3 for every
    /// label, as Word.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub captions: Option<CaptionSetup>,
}

/// What separates the chapter number from the caption's own number ("Figure 2-3", "Figure 2.3").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChapterSeparator {
    Hyphen,
    Period,
}

impl ChapterSeparator {
    pub fn as_char(self) -> char {
        match self {
            Self::Hyphen => '-',
            Self::Period => '.',
        }
    }
}

/// Word's Caption Numbering, per label: with a separator set, the number includes the chapter
/// (the count of Heading 1 headings so far) and starts again at 1 after each Heading 1. Unset:
/// 1, 2, 3 through the paper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct CaptionSetup {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub figure: Option<ChapterSeparator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub table: Option<ChapterSeparator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub listing: Option<ChapterSeparator>,
}

/// The kinds of caption that can be numbered with chapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionKind {
    Figure,
    Table,
    Listing,
}

impl CaptionSetup {
    pub fn of(&self, k: CaptionKind) -> Option<ChapterSeparator> {
        match k {
            CaptionKind::Figure => self.figure,
            CaptionKind::Table => self.table,
            CaptionKind::Listing => self.listing,
        }
    }
}

/// Numbers captions in the order of the paper, as Word's SEQ fields with `\s 1`: call
/// [`CaptionCounter::heading`] for every heading and [`CaptionCounter::next`] for every
/// numbered object, in document order.
#[derive(Debug, Clone, Default)]
pub struct CaptionCounter {
    setup: CaptionSetup,
    chapter: u32,
    counts: [u32; 3],
}

/// A caption's number: its chapter (when numbered with chapters) and its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptionNumber {
    pub chapter: Option<(u32, ChapterSeparator)>,
    pub n: u32,
}

impl CaptionNumber {
    /// "3", "2-3" or "2.3", the place written by `place` (IEEE tables use Roman numerals).
    pub fn format(&self, place: impl Fn(u32) -> String) -> String {
        match self.chapter {
            Some((c, sep)) => format!("{c}{}{}", sep.as_char(), place(self.n)),
            None => place(self.n),
        }
    }
    pub fn plain(&self) -> String {
        self.format(|n| n.to_string())
    }
}

impl CaptionCounter {
    pub fn new(setup: Option<&CaptionSetup>) -> Self {
        Self {
            setup: setup.copied().unwrap_or_default(),
            ..Self::default()
        }
    }
    /// A heading of `level`: a Heading 1 starts a new chapter, and the labels numbered with
    /// chapters start again at 1.
    pub fn heading(&mut self, level: u64) {
        if level != 1 {
            return;
        }
        self.chapter += 1;
        for (i, k) in [CaptionKind::Figure, CaptionKind::Table, CaptionKind::Listing]
            .into_iter()
            .enumerate()
        {
            if self.setup.of(k).is_some() {
                self.counts[i] = 0;
            }
        }
    }
    /// The next object of kind `k`.
    pub fn next(&mut self, k: CaptionKind) -> CaptionNumber {
        let i = k as usize;
        self.counts[i] += 1;
        CaptionNumber {
            chapter: self.setup.of(k).map(|s| (self.chapter, s)),
            n: self.counts[i],
        }
    }
}

/// Where a paper's endnotes are collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EndnotePlace {
    /// At the end of the paper, before the reference list (Chicago's "Notes").
    #[default]
    BeforeReferences,
    /// At the very end, after the reference list (Word's "End of document").
    EndOfDocument,
    /// At the end of each section of the paper (Word's "End of section"); the last section's
    /// before the reference list (ADR-0076).
    EndOfSection,
}

/// Footnote and endnote numbering (Word's Footnote and Endnote dialog).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, default)]
#[ts(export)]
pub struct NoteSetup {
    /// Unset: 1, 2, 3.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub footnote_format: Option<NumberFormat>,
    /// Unset: i, ii, iii.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub endnote_format: Option<NumberFormat>,
    /// Unset: before the references.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub endnote_place: Option<EndnotePlace>,
}

impl NoteSetup {
    pub fn footnotes(&self) -> NumberFormat {
        self.footnote_format.unwrap_or(NumberFormat::Decimal)
    }
    pub fn endnotes(&self) -> NumberFormat {
        self.endnote_format.unwrap_or(NumberFormat::LowerRoman)
    }
    pub fn place(&self) -> EndnotePlace {
        self.endnote_place.unwrap_or_default()
    }
}

/// Hyphenation of the paper's text. A paragraph can be kept whole with its `noHyphen` setting
/// (Word's "Don't hyphenate").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Hyphenation {
    /// Words are never broken at the end of a line.
    #[default]
    None,
    /// Long words are broken at the end of a line where the language allows.
    Automatic,
}

impl PaperLayout {
    pub fn check(&self) -> Result<(), String> {
        self.page.check()?;
        if let Some(l) = &self.language {
            let ok = !l.is_empty()
                && l.len() <= 35
                && l.split('-')
                    .all(|p| !p.is_empty() && p.len() <= 8 && p.chars().all(|c| c.is_ascii_alphanumeric()));
            if !ok {
                return Err("The paper's language must be a language tag such as en-US or es.".into());
            }
        }
        for (k, s) in &self.styles {
            if !STYLE_IDS.contains(&k.as_str()) {
                return Err(format!("\"{k}\" is not one of the paper's styles."));
            }
            s.check()?;
        }
        Ok(())
    }
}

fn st(f: impl FnOnce(&mut ParagraphStyle)) -> ParagraphStyle {
    let mut s = ParagraphStyle::default();
    f(&mut s);
    s
}

/// The style guide's page: US Letter, one-inch margins, one column, numbers 1, 2, 3.
pub fn preset_page(_style: DocumentStyle) -> SectionSetup {
    SectionSetup {
        size: Some(PageSize::Letter),
        orientation: Some(Orientation::Portrait),
        margin_top: Some(72.0),
        margin_bottom: Some(72.0),
        margin_left: Some(72.0),
        margin_right: Some(72.0),
        gutter: Some(0.0),
        mirror_margins: Some(false),
        columns: Some(1),
        column_gap: Some(36.0),
        different_first_page: Some(false),
        different_odd_even: Some(false),
        page_number_format: Some(NumberFormat::Decimal),
        line_numbers: Some(false),
        line_number_restart: Some(LineNumberRestart::Page),
        ..SectionSetup::default()
    }
}

/// Every named style as the style guide sets it, each field filled in. These are the student-
/// paper formats Folio has always exported (Times New Roman 12, double spaced, half-inch
/// first-line indents, hanging references).
pub fn preset_styles(style: DocumentStyle) -> BTreeMap<String, ParagraphStyle> {
    let normal = ParagraphStyle {
        font: Some(FontFamily::Times),
        size: Some(12.0),
        bold: Some(false),
        italic: Some(false),
        underline: Some(false),
        small_caps: Some(false),
        color: Some("#000000".into()),
        align: Some(TextAlign::Left),
        line_spacing: Some(2.0),
        space_before: Some(0.0),
        space_after: Some(0.0),
        indent_left: Some(0.0),
        indent_right: Some(0.0),
        indent_first: Some(36.0),
        keep_next: Some(false),
        keep_lines: Some(false),
        page_break_before: Some(false),
        widow_control: Some(true),
    };
    let flat = |f: &dyn Fn(&mut ParagraphStyle)| {
        let mut s = normal.clone();
        s.indent_first = Some(0.0);
        f(&mut s);
        s
    };
    let heading = |align: TextAlign, bold: bool, italic: bool, indent: f64| {
        flat(&|s: &mut ParagraphStyle| {
            s.align = Some(align);
            s.bold = Some(bold);
            s.italic = Some(italic);
            s.indent_first = Some(indent);
            s.keep_next = Some(true);
        })
    };
    let centre_h1 = style != DocumentStyle::Ieee;
    let h1_align = if centre_h1 {
        TextAlign::Center
    } else {
        TextAlign::Left
    };
    let mut m = BTreeMap::new();
    m.insert("normal".to_string(), normal.clone());
    m.insert(
        "title".into(),
        flat(&|s| {
            s.align = Some(TextAlign::Center);
            s.bold = Some(style != DocumentStyle::Mla9);
            s.keep_next = Some(true);
        }),
    );
    m.insert("heading1".into(), heading(h1_align, true, false, 0.0));
    m.insert("heading2".into(), heading(TextAlign::Left, true, false, 0.0));
    m.insert("heading3".into(), heading(TextAlign::Left, true, true, 0.0));
    m.insert("heading4".into(), heading(TextAlign::Left, true, false, 36.0));
    m.insert("heading5".into(), heading(TextAlign::Left, true, true, 36.0));
    m.insert("heading6".into(), heading(TextAlign::Left, false, true, 36.0));
    m.insert("quote".into(), flat(&|s| s.indent_left = Some(36.0)));
    m.insert("caption".into(), flat(&|_| {}));
    m.insert("abstract".into(), flat(&|_| {}));
    m.insert(
        "references".into(),
        flat(&|s| {
            s.indent_left = Some(36.0);
            s.indent_first = Some(-36.0);
        }),
    );
    m.insert(
        "toc".into(),
        flat(&|s| {
            s.line_spacing = Some(2.0);
        }),
    );
    m
}

/// IEEE's conference format (two columns, 10-point single-spaced text), offered as a preset the
/// student may apply; papers in IEEE style otherwise keep the student-paper format.
pub fn ieee_conference() -> PaperLayout {
    let mut styles = BTreeMap::new();
    let ten = |f: &dyn Fn(&mut ParagraphStyle)| {
        st(|s| {
            s.size = Some(10.0);
            s.line_spacing = Some(1.0);
            f(s);
        })
    };
    styles.insert("normal".into(), ten(&|s| s.indent_first = Some(14.4)));
    styles.insert(
        "title".into(),
        ten(&|s| {
            s.size = Some(24.0);
            s.bold = Some(false);
            s.space_after = Some(12.0);
        }),
    );
    styles.insert(
        "heading1".into(),
        ten(&|s| {
            s.align = Some(TextAlign::Center);
            s.small_caps = Some(true);
            s.bold = Some(false);
            s.space_before = Some(8.0);
            s.space_after = Some(4.0);
        }),
    );
    styles.insert(
        "heading2".into(),
        ten(&|s| {
            s.italic = Some(true);
            s.bold = Some(false);
            s.space_before = Some(6.0);
            s.space_after = Some(3.0);
        }),
    );
    styles.insert("caption".into(), ten(&|s| s.size = Some(8.0)));
    styles.insert(
        "references".into(),
        ten(&|s| {
            s.size = Some(8.0);
            s.indent_left = Some(18.0);
            s.indent_first = Some(-18.0);
        }),
    );
    styles.insert("quote".into(), ten(&|_| {}));
    styles.insert("abstract".into(), ten(&|s| s.bold = Some(true)));
    PaperLayout {
        preset: Some(DocumentStyle::Ieee),
        page: SectionSetup {
            margin_top: Some(54.0),
            margin_bottom: Some(72.0),
            margin_left: Some(45.0),
            margin_right: Some(45.0),
            columns: Some(2),
            column_gap: Some(18.0),
            ..SectionSetup::default()
        },
        styles,
        ..PaperLayout::default()
    }
}

/// Everything the window needs to show and apply presets: per style guide, its styles and page
/// (written to `ui/src/contracts/layout-presets.json` by a test so the two cannot drift).
pub fn presets_json() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (k, s) in [
        ("apa7", DocumentStyle::Apa7),
        ("mla9", DocumentStyle::Mla9),
        ("chicago17", DocumentStyle::Chicago17),
        ("ieee", DocumentStyle::Ieee),
    ] {
        m.insert(
            k.into(),
            serde_json::json!({ "styles": preset_styles(s), "page": preset_page(s) }),
        );
    }
    m.insert(
        "ieee_conference".into(),
        serde_json::to_value(ieee_conference()).unwrap_or_default(),
    );
    serde_json::Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_complete_and_valid() {
        for s in [
            DocumentStyle::Apa7,
            DocumentStyle::Mla9,
            DocumentStyle::Chicago17,
            DocumentStyle::Ieee,
        ] {
            let p = preset_styles(s);
            for id in STYLE_IDS {
                let st = p.get(id).unwrap_or_else(|| panic!("{id}"));
                st.check().expect("valid");
                assert!(
                    st.font.is_some() && st.line_spacing.is_some() && st.widow_control.is_some(),
                    "{id}"
                );
            }
            preset_page(s).check().expect("page");
        }
        let c = ieee_conference();
        c.check().expect("conference");
    }

    #[test]
    fn checks_refuse_bad_values() {
        assert!(colour_ok("#a0B1c2").is_ok());
        for bad in ["red", "#abc", "#12345g", "#1234567"] {
            assert!(colour_ok(bad).is_err(), "{bad}");
        }
        assert!(font_size_ok(11.5).is_ok() && font_size_ok(11.25).is_err() && font_size_ok(0.0).is_err());
        let mut l = PaperLayout::default();
        l.styles.insert("bogus".into(), ParagraphStyle::default());
        assert!(l.check().is_err());
        let s = SectionSetup {
            columns: Some(4),
            ..Default::default()
        };
        assert!(s.check().is_err());
        let s = SectionSetup {
            size: Some(PageSize::Custom),
            ..Default::default()
        };
        assert!(s.check().is_err(), "custom needs a size");
        let s = SectionSetup {
            header: Some(HeaderFooterText {
                left: "a\nb".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(s.check().is_err());
    }

    #[test]
    fn notes_and_hyphenation_default_as_word_and_round_trip() {
        let l: PaperLayout =
            serde_json::from_value(serde_json::json!({ "page": {}, "styles": {} })).expect("old layout");
        assert_eq!(l.notes, None);
        assert_eq!(l.hyphenation, None);
        let n = NoteSetup::default();
        assert_eq!(
            (n.footnotes(), n.endnotes(), n.place()),
            (
                NumberFormat::Decimal,
                NumberFormat::LowerRoman,
                EndnotePlace::BeforeReferences
            )
        );
        let v = serde_json::json!({ "page": {}, "styles": {}, "hyphenation": "automatic",
            "notes": { "endnote_format": "decimal", "endnote_place": "end_of_document" } });
        let l: PaperLayout = serde_json::from_value(v.clone()).expect("new layout");
        assert_eq!(l.hyphenation, Some(Hyphenation::Automatic));
        assert_eq!(
            l.notes.as_ref().map(NoteSetup::place),
            Some(EndnotePlace::EndOfDocument)
        );
        assert_eq!(serde_json::to_value(&l).expect("json"), v);
        // An unset layout writes nothing new.
        assert_eq!(
            serde_json::to_value(PaperLayout::default()).expect("json"),
            serde_json::json!({ "page": {}, "styles": {} })
        );
        assert!(serde_json::from_value::<NoteSetup>(serde_json::json!({ "bogus": 1 })).is_err());
    }

    #[test]
    fn captions_number_with_chapters_like_word() {
        let l: PaperLayout =
            serde_json::from_value(serde_json::json!({ "page": {}, "styles": {} })).expect("old layout");
        assert_eq!(l.captions, None);
        let v = serde_json::json!({ "page": {}, "styles": {}, "captions": { "figure": "hyphen", "listing": "period" } });
        let l: PaperLayout = serde_json::from_value(v.clone()).expect("captions");
        assert_eq!(serde_json::to_value(&l).expect("json"), v);
        assert!(serde_json::from_value::<CaptionSetup>(serde_json::json!({ "equation": "hyphen" })).is_err());
        let mut c = CaptionCounter::new(l.captions.as_ref());
        // Before the first Heading 1 the chapter is 0 (Word's own count of no heading).
        assert_eq!(c.next(CaptionKind::Figure).plain(), "0-1");
        c.heading(1);
        assert_eq!(c.next(CaptionKind::Figure).plain(), "1-1");
        assert_eq!(c.next(CaptionKind::Table).plain(), "1");
        c.heading(2);
        assert_eq!(c.next(CaptionKind::Figure).plain(), "1-2");
        c.heading(1);
        assert_eq!(c.next(CaptionKind::Figure).plain(), "2-1");
        // Tables are not numbered with chapters, so they go on counting.
        assert_eq!(c.next(CaptionKind::Table).plain(), "2");
        assert_eq!(c.next(CaptionKind::Listing).plain(), "2.1");
        let roman = |n: u32| ["I", "II", "III"][n as usize - 1].to_string();
        assert_eq!(c.next(CaptionKind::Listing).format(roman), "2.II");
        let mut plain = CaptionCounter::new(None);
        plain.heading(1);
        assert_eq!(plain.next(CaptionKind::Figure).plain(), "1");
    }

    #[test]
    fn the_language_and_end_of_section_round_trip_and_are_checked() {
        let v = serde_json::json!({ "page": {}, "styles": {}, "language": "es",
            "notes": { "endnote_place": "end_of_section" } });
        let l: PaperLayout = serde_json::from_value(v.clone()).expect("layout");
        assert_eq!(l.language.as_deref(), Some("es"));
        assert_eq!(
            l.notes.as_ref().map(NoteSetup::place),
            Some(EndnotePlace::EndOfSection)
        );
        assert_eq!(serde_json::to_value(&l).expect("json"), v);
        assert!(l.check().is_ok());
        for bad in ["", "en US", "en--GB", "<script>", "abcdefghi"] {
            let l = PaperLayout {
                language: Some(bad.into()),
                ..PaperLayout::default()
            };
            assert!(l.check().is_err(), "{bad}");
        }
        let l = PaperLayout {
            language: Some("en-GB".into()),
            ..PaperLayout::default()
        };
        assert!(l.check().is_ok());
    }

    #[test]
    fn sections_carry_over_but_restart_does_not() {
        let a = SectionSetup {
            columns: Some(2),
            page_number_start: Some(1),
            ..Default::default()
        };
        let b = a.then(&SectionSetup {
            orientation: Some(Orientation::Landscape),
            ..Default::default()
        });
        assert_eq!(b.columns, Some(2));
        assert_eq!(b.orientation, Some(Orientation::Landscape));
        assert_eq!(b.page_number_start, None);
    }

    /// The window reads the presets from this file; it is written here and must be current.
    #[test]
    fn presets_file_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../ui/src/contracts/layout-presets.json");
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&presets_json()).expect("json")
        );
        let now = std::fs::read_to_string(&path).unwrap_or_default();
        if now != text {
            std::fs::write(&path, &text).expect("write presets");
        }
    }
}
