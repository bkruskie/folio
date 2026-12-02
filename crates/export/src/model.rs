//! The layout model every format writes: paragraphs with runs, tables, images, page breaks and
//! notes, with the style's front matter and reference list already in place.

use std::collections::{HashMap, HashSet};

use cite::{Bibliography, CitationStyle, Locator, Source};
use serde_json::Value;

use crate::{ExportError, Settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
}

/// What a paragraph is, which decides its spacing and indents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PKind {
    /// Body text: first line indented half an inch (APA, MLA, Chicago).
    Body,
    /// Heading level 1–3.
    Heading(u8),
    /// Title lines on the title page or above the text.
    Front,
    /// The reference list heading ("References", "Works Cited", "Bibliography").
    RefHeading,
    /// A reference: hanging indent.
    Reference,
    /// A list item with its marker ("•", "1.") and the list it belongs to.
    ListItem(ListMark),
    /// A block quotation paragraph: indented half an inch, no first-line indent.
    Quote,
    Caption,
}

/// Where a list item sits: which list (each list in the paper has its own number, so ordered
/// lists restart), whether it is numbered, how deeply it is nested and the number it starts at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListMark {
    /// The marker as printed: "•", "–", "1.", "a.", "i.".
    pub marker: String,
    /// 1-based, unique per list in the paper.
    pub list: u32,
    pub ordered: bool,
    /// 0 for a top-level list, 1 inside it, …
    pub level: u8,
    pub start: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// A note reference (1-based) shown as a superscript number; `text` is empty.
    pub note: Option<u32>,
    /// A hard line break; `text` is empty.
    pub line_break: bool,
    /// The address this text links to (a DOI or URL written in the text, or a link mark).
    pub link: Option<String>,
    /// An inline equation: its LaTeX source; `text` is empty.
    pub math: Option<String>,
}

impl Run {
    pub fn plain(t: &str) -> Self {
        Run {
            text: t.to_string(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Para {
    pub kind: PKind,
    pub align: Align,
    /// Extra left indent in half-inch steps (lists, quotations).
    pub indent: u8,
    pub runs: Vec<Run>,
}

impl Para {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Rows of cells; each cell is runs.
    pub rows: Vec<Vec<Vec<Run>>>,
    /// Which rows are header rows.
    pub header: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    P(Para),
    Table(Table),
    Image {
        asset_id: String,
        alt: String,
    },
    PageBreak,
    /// A display equation (LaTeX) with its number, "(3)", when it is numbered.
    Equation {
        latex: String,
        number: Option<String>,
    },
    /// A code listing, or a computed output (`output`, no label or line numbers).
    Code(Code),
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
    pub blocks: Vec<Block>,
    /// Footnotes (and Chicago citation notes), 1-based by position.
    pub notes: Vec<Vec<Run>>,
    /// Text in the page header before the page number (MLA: the author's surname; APA:
    /// the running head if the student set one).
    pub header: Option<String>,
    /// Whether the first page is a title page.
    pub title_page: bool,
    /// Whether the title page shows its page number (APA 7: yes; Chicago: counted, not shown).
    pub number_title_page: bool,
}

fn style_ref_heading(s: CitationStyle) -> &'static str {
    match s {
        CitationStyle::Mla9 => "Works Cited",
        CitationStyle::Chicago17Notes => "Bibliography",
        _ => "References",
    }
}

fn p(kind: PKind, align: Align, runs: Vec<Run>) -> Block {
    Block::P(Para {
        kind,
        align,
        indent: 0,
        runs,
    })
}
fn bold(t: &str) -> Run {
    Run {
        text: t.into(),
        bold: true,
        ..Default::default()
    }
}

struct Builder<'a> {
    style: CitationStyle,
    bib: Bibliography,
    known: HashSet<String>,
    notes: Vec<Vec<Run>>,
    noted: HashSet<String>,
    _sources: &'a [Source],
    /// Lists started so far (numbers each list).
    lists: u32,
    /// How deeply the current list is nested.
    list_depth: u8,
    /// Equation numbers by label, and listing numbers, decided before the body is built.
    numbers: crate::mathcode::Numbers,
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

impl Builder<'_> {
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
        Run::plain(&text)
    }

    fn inlines(&mut self, content: Option<&Value>, out: &mut Vec<Run>) {
        let Some(items) = content.and_then(Value::as_array) else {
            return;
        };
        for n in items {
            match n.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let href = n
                        .get("marks")
                        .and_then(Value::as_array)
                        .and_then(|m| {
                            m.iter()
                                .find(|x| x.get("type").and_then(Value::as_str) == Some("link"))
                        })
                        .and_then(|m| m.pointer("/attrs/href"))
                        .and_then(Value::as_str)
                        .filter(|h| {
                            let h = h.to_ascii_lowercase();
                            h.starts_with("https://") || h.starts_with("http://") || h.starts_with("mailto:")
                        })
                        .map(str::to_string);
                    let marks: Vec<&str> = n
                        .get("marks")
                        .and_then(Value::as_array)
                        .map(|m| {
                            m.iter()
                                .filter_map(|x| x.get("type").and_then(Value::as_str))
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(Run {
                        text: n.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                        bold: marks.contains(&"bold"),
                        italic: marks.contains(&"italic"),
                        underline: marks.contains(&"underline"),
                        link: href,
                        ..Default::default()
                    });
                }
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
                    self.notes.push(vec![Run::plain(t)]);
                    out.push(Run {
                        note: Some(self.notes.len() as u32),
                        ..Default::default()
                    });
                }
                _ => self.inlines(n.get("content"), out),
            }
        }
    }

    fn blocks(&mut self, content: Option<&Value>, out: &mut Vec<Block>, indent: u8, quote: bool) {
        let Some(items) = content.and_then(Value::as_array) else {
            return;
        };
        for n in items {
            let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
            match ty {
                "paragraph" => {
                    let mut runs = Vec::new();
                    self.inlines(n.get("content"), &mut runs);
                    let kind = if quote { PKind::Quote } else { PKind::Body };
                    out.push(Block::P(Para {
                        kind,
                        align: Align::Left,
                        indent,
                        runs,
                    }));
                }
                "heading" => {
                    let level = n
                        .pointer("/attrs/level")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 3) as u8;
                    let mut runs = Vec::new();
                    self.inlines(n.get("content"), &mut runs);
                    for r in &mut runs {
                        r.bold = true;
                        if level == 3 {
                            r.italic = true;
                        }
                    }
                    let align = if level == 1 && self.style != CitationStyle::Ieee {
                        Align::Center
                    } else {
                        Align::Left
                    };
                    out.push(Block::P(Para {
                        kind: PKind::Heading(level),
                        align,
                        indent: 0,
                        runs,
                    }));
                }
                "bulletList" | "orderedList" => {
                    let ordered = ty == "orderedList";
                    let start = n.pointer("/attrs/start").and_then(Value::as_u64).unwrap_or(1);
                    self.lists += 1;
                    let list = self.lists;
                    let level = self.list_depth;
                    self.list_depth += 1;
                    for (i, item) in n
                        .get("content")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        let mark = ListMark {
                            marker: list_marker(ordered, level, start + i as u64),
                            list,
                            ordered,
                            level,
                            start,
                        };
                        let mut inner = Vec::new();
                        self.blocks(item.get("content"), &mut inner, indent + 1, quote);
                        let mut first = true;
                        for b in inner {
                            match b {
                                Block::P(mut para) if first && para.kind == PKind::Body => {
                                    para.kind = PKind::ListItem(mark.clone());
                                    first = false;
                                    out.push(Block::P(para));
                                }
                                Block::P(mut para) if para.kind == PKind::Body => {
                                    para.kind = PKind::Quote; // continuation paragraph: no first-line indent
                                    out.push(Block::P(para));
                                }
                                other => out.push(other),
                            }
                        }
                    }
                    self.list_depth -= 1;
                }
                "blockquote" => self.blocks(n.get("content"), out, indent + 1, true),
                "table" => {
                    let mut rows = Vec::new();
                    let mut header = Vec::new();
                    for row in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                        let mut cells = Vec::new();
                        let mut is_header = false;
                        for cell in row.get("content").and_then(Value::as_array).into_iter().flatten() {
                            is_header |= cell.get("type").and_then(Value::as_str) == Some("tableHeader");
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
                            cells.push(runs);
                        }
                        rows.push(cells);
                        header.push(is_header);
                    }
                    out.push(Block::Table(Table { rows, header }));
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
                }),
                "caption" => {
                    let mut runs = Vec::new();
                    self.inlines(n.get("content"), &mut runs);
                    out.push(Block::P(Para {
                        kind: PKind::Caption,
                        align: Align::Left,
                        indent: 0,
                        runs,
                    }));
                }
                "pageBreak" => out.push(Block::PageBreak),
                "mathBlock" | "codeBlock" | "codeOutput" => {
                    if let Some(b) = self.numbers.block(n) {
                        out.push(b);
                    }
                }
                "horizontalRule" => {}
                _ => self.blocks(n.get("content"), out, indent, quote),
            }
        }
    }
}

fn val(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Front matter for the style.
fn front(style: CitationStyle, s: &Settings, title: &str) -> (Vec<Block>, bool) {
    let lines: Vec<&str> = [&s.author, &s.course, &s.instructor, &s.date]
        .into_iter()
        .filter_map(val)
        .collect();
    match style {
        CitationStyle::Mla9 => {
            // MLA: heading block at the top left, then the title centred; no title page.
            let mut b: Vec<Block> = lines
                .iter()
                .map(|l| p(PKind::Front, Align::Left, vec![Run::plain(l)]))
                .collect();
            b.push(p(PKind::Front, Align::Center, vec![Run::plain(title)]));
            (b, false)
        }
        CitationStyle::Ieee => {
            let mut b = vec![p(PKind::Front, Align::Center, vec![bold(title)])];
            for l in lines {
                b.push(p(PKind::Front, Align::Center, vec![Run::plain(l)]));
            }
            (b, false)
        }
        _ => {
            // APA 7 student paper (and Chicago): a title page with the title in bold, a blank line,
            // then author, course, instructor and date, centred in the upper half; the title is
            // repeated in bold at the top of the first page of text.
            let mut b = vec![
                p(PKind::Front, Align::Center, vec![]),
                p(PKind::Front, Align::Center, vec![]),
                p(PKind::Front, Align::Center, vec![]),
                p(PKind::Front, Align::Center, vec![bold(title)]),
                p(PKind::Front, Align::Center, vec![]),
            ];
            for l in lines {
                b.push(p(PKind::Front, Align::Center, vec![Run::plain(l)]));
            }
            b.push(Block::PageBreak);
            b.push(p(PKind::Front, Align::Center, vec![bold(title)]));
            (b, true)
        }
    }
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

    let (mut blocks, title_page) = front(style, settings, &title);
    let mut b = Builder {
        style,
        bib,
        known: cited.iter().map(|s| s.key.clone()).collect(),
        notes: Vec::new(),
        noted: HashSet::new(),
        _sources: sources,
        lists: 0,
        list_depth: 0,
        numbers: crate::mathcode::Numbers::of(body),
    };
    b.blocks(body.get("content"), &mut blocks, 0, false);

    // The reference list on a new page.
    let listed: Vec<&cite::Entry> = b.bib.entries().iter().filter(|e| e.formatted.listed).collect();
    if !listed.is_empty() {
        blocks.push(Block::PageBreak);
        blocks.push(p(
            PKind::RefHeading,
            Align::Center,
            vec![bold(style_ref_heading(style))],
        ));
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
            blocks.push(Block::P(Para {
                kind: PKind::Reference,
                align: Align::Left,
                indent: 0,
                runs,
            }));
        }
    }
    let header = match style {
        CitationStyle::Mla9 => {
            val(&settings.author).map(|a| a.split_whitespace().last().unwrap_or(a).to_string())
        }
        _ => val(&settings.running_head).map(|h| h.to_uppercase()),
    };
    // Web addresses and DOIs become links in every format that has them.
    for blk in &mut blocks {
        match blk {
            Block::P(p) => p.runs = linkify(std::mem::take(&mut p.runs)),
            Block::Table(t) => {
                for row in &mut t.rows {
                    for cell in row {
                        *cell = linkify(std::mem::take(cell));
                    }
                }
            }
            _ => {}
        }
    }
    let notes = b.notes.into_iter().map(linkify).collect();
    Ok(Doc {
        style,
        title,
        blocks,
        notes,
        header,
        title_page,
        // APA 7 numbers the title page; Chicago counts it but does not show the number.
        number_title_page: style != CitationStyle::Chicago17Notes
            && style != CitationStyle::Chicago17AuthorDate,
    })
}
