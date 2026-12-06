//! PDF written by hand: each section's page size, margins (mirrored if asked) and columns;
//! every paragraph laid out in its style (typeface, size, colour, alignment including
//! justification, spacing, indents, tab stops); widows and orphans, keep-with-next and
//! keep-lines-together honoured; headers and footers per section (first page, odd and even
//! pages) with page numbers in the section's format; line numbers; tables with spans, widths,
//! shading, borders and repeated header rows; contents lists with leaders and page numbers;
//! internal links and cross-references.
//!
//! * **Layout:** every block becomes measured items (a line, a table row, a picture); the items
//!   are then placed in columns and pages. An item that may not end a page (keep-with-next,
//!   widow and orphan control, keep-lines-together) takes the items it must stay with to the
//!   next column; a multi-column section ended by a continuous break is balanced.
//! * **Fonts:** Liberation Serif, Sans and Mono (the metrics of Times New Roman, Arial and
//!   Courier New) and Source Serif 4, each embedded as a subsetted `CIDFontType2` font with
//!   Identity-H encoding and a `ToUnicode` map, so any character the face has prints, and every
//!   character — even one it lacks — can be searched and copied.
//! * **Notes** sit at the foot of the page that refers to them, under a short rule; a note too
//!   long for the space left continues at the foot of the next page.
//! * **Links:** web addresses and DOIs are link annotations (`/URI` actions) over their text;
//!   links to places in the paper go to named destinations.
//! * **Images:** pictures arrive decoded (in the limited extractor child) as 8-bit RGBA and are
//!   embedded with Flate as grey or RGB, their alpha as a soft mask. A picture that could not be
//!   decoded gets a labelled placeholder; nothing here parses a picture file.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use miniz_oxide::deflate::compress_to_vec_zlib;

use crate::font::{self, Face, FACES};
use crate::img;
use crate::model::{
    fill_fields, format_number, Block, Borders, Code, Doc, FontFamily, HAlign, LineNumberRestart, PKind,
    Para, PictureLayout, Run, Section, Start, Style, Table, TextAlign, Toc, VAlign, Vert,
};
use crate::{placeholder, Asset, Assets, Picture};

const NOTE_SIZE: f64 = 10.0;
const NOTE_LEAD: f64 = 12.0;
/// Space between two notes.
const NOTE_GAP: f64 = 4.0;
/// Space kept between the last line of text and the notes' rule, and below the rule.
const NOTE_SEP: f64 = 8.0;
/// Single spacing as a multiple of the font size (Word's single line for these faces).
const SINGLE: f64 = 1.15;
/// Headers and footers sit half an inch from the edge of the page, as Word places them.
const HF_EDGE: f64 = 36.0;
/// The footer line (an instructor report's record fingerprint): 8 pt, near the bottom edge.
const FOOTER_SIZE: f64 = 8.0;
const FOOTER_Y: f64 = 34.0;
/// Line spacing of single-spaced report sections, in 240ths (about 17 pt at 12 pt).
const REPORT_LINE: u32 = 296;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Font {
    family: FontFamily,
    bold: bool,
    italic: bool,
}

impl Font {
    fn idx(self) -> usize {
        font::index(self.family, self.bold, self.italic)
    }
    fn face(self) -> &'static Face {
        font::face(self.family, self.bold, self.italic)
    }
    fn roman(family: FontFamily) -> Font {
        Font {
            family,
            bold: false,
            italic: false,
        }
    }
}

/// Characters as they are typeset: control characters become spaces.
fn norm(c: char) -> char {
    if (c as u32) < 0x20 || c == '\u{7F}' {
        ' '
    } else {
        c
    }
}

fn width(text: &str, f: Font, size: f64) -> f64 {
    let face = f.face();
    text.chars()
        .map(|c| face.advance(face.glyph(norm(c))))
        .sum::<f64>()
        * size
        / 1000.0
}

/// A piece of a line: text in one font and size, possibly raised, coloured, highlighted,
/// struck, underlined or linked.
#[derive(Clone, Debug)]
struct Piece {
    text: String,
    font: Font,
    size: f64,
    rise: f64,
    underline: bool,
    strike: bool,
    color: [u8; 3],
    highlight: Option<[u8; 3]>,
    link: Option<String>,
    anchor: Option<String>,
    /// The note this superscript number refers to.
    note: Option<u32>,
    /// The width of a tab (the piece has no text).
    tab: f64,
    /// The piece ends a word with a space: a gap justification may widen.
    gap: bool,
    /// An inline equation, laid out (its width is the piece's width; ADR-0049).
    math: Option<Arc<math::MathBox>>,
    /// The comments (numbers) this text is under, in an export with comments (ADR-0066).
    comments: Vec<u32>,
    /// A place an index points at (no text; ADR-0072): the line it is on is a destination.
    dest: Option<String>,
}

impl Piece {
    fn width(&self) -> f64 {
        match &self.math {
            Some(m) => m.width,
            None => width(&self.text, self.font, self.size) + self.tab,
        }
    }
    fn trimmed_width(&self) -> f64 {
        match &self.math {
            Some(m) => m.width,
            None => width(self.text.trim_end(), self.font, self.size) + self.tab,
        }
    }
}

/// The character formatting a paragraph's style gives its text.
#[derive(Clone, Copy)]
struct Base {
    family: FontFamily,
    size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    small_caps: bool,
    color: [u8; 3],
}

impl Base {
    fn of(s: &Style) -> Base {
        Base {
            family: s.font,
            size: s.size as f64 / 2.0,
            bold: s.bold,
            italic: s.italic,
            underline: s.underline,
            small_caps: s.small_caps,
            color: s.color,
        }
    }
}

/// Words: pieces that stay on one line together; a line may break after each.
#[derive(Default)]
struct Word {
    pieces: Vec<Piece>,
    /// A forced line break follows.
    brk: bool,
    /// A tab (its width depends on where it falls).
    tab: bool,
    /// Never hyphenated: part of a citation, a link or a cross-reference (ADR-0076).
    whole: bool,
}

impl Word {
    fn width(&self) -> f64 {
        self.pieces.iter().map(Piece::width).sum()
    }
    fn trimmed_width(&self) -> f64 {
        let w = self.width();
        w - self
            .pieces
            .last()
            .map(|p| p.width() - p.trimmed_width())
            .unwrap_or(0.0)
    }
}

/// Small capitals: lower-case letters set as capitals at 80 per cent.
fn small_caps(text: &str, p: &Piece) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for c in text.chars() {
        let lower = c.is_lowercase();
        let t: String = if lower {
            c.to_uppercase().collect()
        } else {
            c.to_string()
        };
        let size = if lower { p.size * 0.8 } else { p.size };
        match out.last_mut() {
            Some(l) if (l.size - size).abs() < 0.01 => l.text.push_str(&t),
            _ => out.push(Piece {
                text: t,
                size,
                ..p.clone()
            }),
        }
    }
    out
}

/// Runs to words in the paragraph's character formatting.
fn words(runs: &[Run], base: &Base) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut cur = Word::default();
    let finish = |cur: &mut Word, out: &mut Vec<Word>| {
        if !cur.pieces.is_empty() || cur.brk || cur.tab {
            out.push(std::mem::take(cur));
        }
    };
    let mut last_note = false;
    for r in runs {
        if r.line_break {
            cur.brk = true;
            finish(&mut cur, &mut out);
            last_note = false;
            continue;
        }
        let size = r.size.map(|s| s as f64 / 2.0).unwrap_or(base.size);
        if let Some(d) = &r.dest {
            // An index entry: no text, only the place (the pages of the index come from it).
            cur.pieces.push(Piece {
                text: String::new(),
                font: Font::roman(base.family),
                size,
                rise: 0.0,
                underline: false,
                strike: false,
                color: base.color,
                highlight: None,
                link: None,
                anchor: None,
                note: None,
                tab: 0.0,
                gap: false,
                math: None,
                comments: Vec::new(),
                dest: Some(d.clone()),
            });
            continue;
        }
        if let Some(n) = r.note.or(r.endnote) {
            // Two note numbers side by side are told apart with a comma ("3,4", not "34").
            // An endnote's mark is printed the same way; its note is printed with the others.
            let label = r.label.clone().unwrap_or_else(|| n.to_string());
            cur.pieces.push(Piece {
                text: if last_note { format!(",{label}") } else { label },
                font: Font::roman(base.family),
                size: size * 2.0 / 3.0,
                rise: size * 0.4,
                underline: false,
                strike: false,
                color: base.color,
                highlight: None,
                link: None,
                anchor: None,
                note: r.note,
                tab: 0.0,
                gap: false,
                math: None,
                comments: r.comments.clone(),
                dest: None,
            });
            last_note = true;
            continue;
        }
        last_note = false;
        if let Some(latex) = &r.math {
            // An inline equation is one unbreakable piece; LaTeX the exporter cannot read is
            // printed as its source.
            let mut p = Piece {
                comments: r.comments.clone(),
                dest: None,
                text: format!("${latex}$"),
                font: Font::roman(base.family),
                size,
                rise: 0.0,
                underline: false,
                strike: false,
                color: base.color,
                highlight: None,
                link: None,
                anchor: None,
                note: None,
                tab: 0.0,
                gap: false,
                math: None,
            };
            if let Ok(eq) = math::parse(latex) {
                p.text = String::new();
                p.math = Some(Arc::new(math::layout(&eq, false, size, &font::KatexMetrics)));
            }
            cur.pieces.push(p);
            continue;
        }
        let (psize, rise) = match r.vert {
            Vert::Base => (size, 0.0),
            Vert::Super => (size * 0.65, size * 0.35),
            Vert::Sub => (size * 0.65, -size * 0.15),
        };
        let tmpl = Piece {
            text: String::new(),
            font: Font {
                family: r.font.unwrap_or(base.family),
                bold: base.bold || r.bold,
                italic: base.italic || r.italic,
            },
            size: psize,
            rise,
            underline: base.underline || r.underline,
            strike: r.strike,
            color: r.color.unwrap_or(base.color),
            highlight: r.highlight,
            link: r.link.clone(),
            anchor: r.anchor.clone(),
            note: None,
            tab: 0.0,
            gap: false,
            math: None,
            comments: r.comments.clone(),
            dest: None,
        };
        let caps = base.small_caps || r.small_caps;
        let keep = r.whole || r.link.is_some() || r.anchor.is_some() || r.page_of.is_some();
        let push = |text: String, cur: &mut Word| {
            if text.is_empty() {
                return;
            }
            cur.whole |= keep;
            if caps {
                cur.pieces.extend(small_caps(&text, &tmpl));
            } else {
                cur.pieces.push(Piece { text, ..tmpl.clone() });
            }
        };
        let mut s = String::new();
        let mut chars = r.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\t' {
                push(std::mem::take(&mut s), &mut cur);
                finish(&mut cur, &mut out);
                out.push(Word {
                    pieces: vec![Piece { ..tmpl.clone() }],
                    brk: false,
                    tab: true,
                    whole: false,
                });
                continue;
            }
            s.push(c);
            // An address may break after a single slash ("…org/ | data"), never inside "//".
            let slash_break =
                r.link.is_some() && c == '/' && !s.ends_with("//") && chars.peek().is_some_and(|n| *n != '/');
            if c == ' ' || slash_break {
                push(std::mem::take(&mut s), &mut cur);
                if c == ' ' {
                    if let Some(l) = cur.pieces.last_mut() {
                        l.gap = true;
                    }
                }
                finish(&mut cur, &mut out);
            }
        }
        push(s, &mut cur);
    }
    finish(&mut cur, &mut out);
    out
}

struct Line {
    pieces: Vec<Piece>,
    /// Ends with a forced break (or is the paragraph's last): not justified.
    forced: bool,
}

fn line_width(l: &[Piece]) -> f64 {
    let w: f64 = l.iter().map(Piece::width).sum();
    w - l.last().map(|t| t.width() - t.trimmed_width()).unwrap_or(0.0)
}

/// Break words into lines no wider than the widths given (first line, then the rest). Tab
/// stops are measured from `origin` (the column's left edge, relative to where each line
/// starts: `first_x` for the first line and `rest_x` after).
/// The hyphen a broken word ends its line with.
const HYPHEN: &str = "-";

/// Break a word at the last place its language allows that leaves the first part (with its
/// hyphen) within `room`: the first part's piece, and the word that goes on to the next line.
/// Only plain words of letters (with punctuation around them) are broken: never a word in a
/// citation, link or cross-reference, a capitalised abbreviation, or one with a note, an
/// equation or a change of formatting inside (ADR-0076).
fn hyphenate(w: &Word, room: f64, hy: &crate::hyphen::Hyphenator) -> Option<(Piece, Word)> {
    if w.whole || w.tab {
        return None;
    }
    let p0 = w.pieces.first()?;
    if p0.math.is_some() || p0.note.is_some() || p0.dest.is_some() || p0.link.is_some() || p0.tab > 0.0 {
        return None;
    }
    // The rest of the word may only be a note mark or an index place (nothing to break).
    if w.pieces[1..]
        .iter()
        .any(|p| !p.text.is_empty() && p.note.is_none())
    {
        return None;
    }
    let text = p0.text.as_str();
    let lead: String = text.chars().take_while(|c| !c.is_alphabetic()).collect();
    let after_lead = &text[lead.len()..];
    let core: String = after_lead.chars().take_while(|c| c.is_alphabetic()).collect();
    let tail = &after_lead[core.len()..];
    // Anything but punctuation and spaces after the letters ("e-mail", "COVID-19", "x2"): whole.
    let joins = |c: char| {
        c.is_alphanumeric() || matches!(c, '-' | '/' | '@' | '\u{2010}' | '_' | '.' | '\'' | '\u{2019}')
    };
    let tail_ok = tail
        .trim_end()
        .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\u{201d}']);
    if tail_ok.chars().any(joins) || lead.chars().any(|c| c.is_alphanumeric() || c == '/' || c == '@') {
        return None;
    }
    if core.chars().count() < 5 || core.chars().all(|c| c.is_uppercase()) {
        return None;
    }
    let breaks = hy.breaks(&core);
    for b in breaks.into_iter().rev() {
        let head: String = core.chars().take(b).collect();
        let first = format!("{lead}{head}{HYPHEN}");
        let fw = width(&first, p0.font, p0.size);
        if fw <= room + 0.01 {
            let rest: String = core.chars().skip(b).collect();
            let piece = Piece {
                text: first,
                gap: false,
                ..p0.clone()
            };
            let mut pieces = vec![Piece {
                text: format!("{rest}{tail}"),
                ..p0.clone()
            }];
            pieces.extend(w.pieces[1..].iter().cloned());
            return Some((
                piece,
                Word {
                    pieces,
                    brk: w.brk,
                    tab: false,
                    whole: false,
                },
            ));
        }
    }
    None
}

fn lines(
    words: Vec<Word>,
    widths: (f64, f64),
    starts: (f64, f64),
    tabs: &[f64],
    hy: Option<&crate::hyphen::Hyphenator>,
) -> Vec<Line> {
    let mut out: Vec<Line> = vec![Line {
        pieces: Vec::new(),
        forced: false,
    }];
    let mut used = 0.0;
    let mut queue: std::collections::VecDeque<Word> = words.into();
    while let Some(mut w) = queue.pop_front() {
        let first = out.len() == 1;
        let limit = if first { widths.0 } else { widths.1 };
        if w.tab {
            let at = if first { starts.0 } else { starts.1 } + used;
            let stop = tabs
                .iter()
                .copied()
                .find(|t| *t > at + 0.5)
                .unwrap_or_else(|| ((at / 36.0).floor() + 1.0) * 36.0);
            if let Some(p) = w.pieces.first_mut() {
                p.tab = (stop - at).max(0.0);
            }
        }
        let tw = w.trimmed_width();
        if used + tw > limit + 0.01 && used > 0.0 {
            // Automatic hyphenation: the part of the word that fits ends this line.
            if let Some((head, rest)) = hy.and_then(|h| hyphenate(&w, limit - used, h)) {
                if let Some(l) = out.last_mut() {
                    l.pieces.push(head);
                }
                out.push(Line {
                    pieces: Vec::new(),
                    forced: false,
                });
                used = 0.0;
                queue.push_front(rest);
                continue;
            }
            out.push(Line {
                pieces: Vec::new(),
                forced: false,
            });
            used = 0.0;
        }
        let limit = if out.len() == 1 { widths.0 } else { widths.1 };
        // A word longer than the line is cut where it must be.
        if w.trimmed_width() > limit
            && used == 0.0
            && w.pieces.iter().map(|p| p.text.chars().count()).sum::<usize>() > 1
        {
            let mut room = limit;
            for p in w.pieces.drain(..) {
                let mut rest = p.text.clone();
                while !rest.is_empty() {
                    let mut head = String::new();
                    for c in rest.chars() {
                        if width(&format!("{head}{c}"), p.font, p.size) > room
                            && !(head.is_empty() && room == limit)
                        {
                            break;
                        }
                        head.push(c);
                    }
                    let taken = head.chars().count();
                    if taken > 0 {
                        let piece = Piece {
                            text: head,
                            ..p.clone()
                        };
                        room -= piece.width();
                        used += piece.width();
                        if let Some(l) = out.last_mut() {
                            l.pieces.push(piece);
                        }
                    }
                    rest = rest.chars().skip(taken).collect();
                    if !rest.is_empty() || taken == 0 {
                        out.push(Line {
                            pieces: Vec::new(),
                            forced: false,
                        });
                        used = 0.0;
                        room = widths.1;
                    }
                }
            }
        } else {
            used += w.width();
            if let Some(l) = out.last_mut() {
                l.pieces.append(&mut w.pieces);
            }
        }
        if w.brk {
            if let Some(l) = out.last_mut() {
                l.forced = true;
            }
            out.push(Line {
                pieces: Vec::new(),
                forced: false,
            });
            used = 0.0;
        }
    }
    // A trailing forced break leaves an empty last line only when it is all there is.
    if out.len() > 1 && out.last().is_some_and(|l| l.pieces.is_empty()) && out[out.len() - 2].forced {
        out.pop();
    }
    if let Some(l) = out.last_mut() {
        l.forced = true;
    }
    out
}

fn deflate_bytes(data: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(data, 6)
}

/// What an item draws, relative to the item's top-left corner in its column (y measured down
/// from the item's top).
#[derive(Clone, Debug)]
enum Draw {
    /// A line of text with its baseline `base` below the top; `extra` widens each gap.
    Line {
        pieces: Vec<Piece>,
        x: f64,
        base: f64,
        extra: f64,
    },
    /// A rule from `x0` to `x1` at `dy`; `top` rules are drawn only where the item starts its
    /// table on this page or column, or is the table's first row.
    Rule {
        x0: f64,
        x1: f64,
        dy: f64,
        w: f64,
        color: [u8; 3],
        top: bool,
    },
    /// A vertical rule.
    VRule {
        x: f64,
        dy0: f64,
        dy1: f64,
        w: f64,
        color: [u8; 3],
    },
    Rect {
        x: f64,
        dy: f64,
        w: f64,
        h: f64,
        color: [u8; 3],
    },
    Image {
        n: usize,
        x: f64,
        w: f64,
        h: f64,
    },
    /// A place links and contents point at.
    Anchor(String),
    /// A display equation with its baseline `base` below the top, scaled by `k` (ADR-0049).
    Math {
        b: Arc<math::MathBox>,
        x: f64,
        base: f64,
        k: f64,
    },
}

#[derive(Clone, Debug, Default)]
struct Item {
    h: f64,
    /// How far below the top must lie within the page (a line's baseline; a box's bottom).
    fit: f64,
    /// Space above (not at the top of a column) and below.
    before: f64,
    after: f64,
    /// This item may not end a column.
    keep_next: bool,
    page_break_before: bool,
    notes: Vec<u32>,
    draws: Vec<Draw>,
    /// A line of a paragraph (counted by line numbers), with its baseline and size.
    numbered: Option<(f64, f64)>,
    /// The table this row belongs to (an index of the paper's tables), and whether it is a
    /// header row; `first` for its first row.
    table: Option<(usize, bool, bool)>,
}

struct NoteLine {
    pieces: Vec<Piece>,
    x: f64,
    /// Space above this line (between notes).
    gap: f64,
}

impl Clone for NoteLine {
    fn clone(&self) -> Self {
        NoteLine {
            pieces: self.pieces.clone(),
            x: self.x,
            gap: self.gap,
        }
    }
}

struct PageOut {
    sec: usize,
    number: u64,
    first_of_section: bool,
    notes: Vec<NoteLine>,
    /// Whether anything of the paper has been placed on this page.
    body: bool,
    /// The lowest point (from the top) any column's content reaches.
    low: f64,
}

#[derive(Clone)]
struct Placement {
    item: usize,
    page: usize,
    sec: usize,
    col: usize,
    top: f64,
    at_top: bool,
    band: usize,
}

/// The layout state before an item was placed, to go back to.
#[derive(Clone)]
struct Snapshot {
    placements: usize,
    page: usize,
    col: usize,
    cursor: f64,
    col_empty: bool,
    notes: usize,
    carry: Vec<NoteLine>,
    placed: HashSet<u32>,
    body: bool,
    low: f64,
}

/// Character codes per face: each character the paper uses gets its own CID (from 1), in the
/// order first used, so the ToUnicode map is exact even for characters the face lacks.
struct FontUse {
    cids: Vec<BTreeMap<char, u16>>,
    order: Vec<Vec<char>>,
}

impl Default for FontUse {
    fn default() -> Self {
        FontUse {
            cids: vec![BTreeMap::new(); FACES],
            order: vec![Vec::new(); FACES],
        }
    }
}

impl FontUse {
    fn encode(&mut self, text: &str, f: Font) -> String {
        let i = f.idx();
        let mut s = String::with_capacity(text.len() * 4 + 2);
        s.push('<');
        for c in text.chars().map(norm) {
            let next = self.order[i].len() as u16 + 1;
            let cid = *self.cids[i].entry(c).or_insert(next);
            if cid == next {
                self.order[i].push(c);
            }
            s.push_str(&format!("{cid:04X}"));
        }
        s.push('>');
        s
    }
}

/// Character codes per math face (KaTeX fonts): each (glyph, meaning) pair gets its own CID, so
/// a glyph drawn for "ℝ" from the blackboard face copies as "ℝ", not "R".
#[derive(Default)]
struct MathUse {
    cids: [BTreeMap<(u16, String), u16>; 14],
    order: [Vec<(u16, String)>; 14],
}

impl MathUse {
    fn encode(&mut self, face: usize, gid: u16, unicode: &str) -> u16 {
        let next = self.order[face].len() as u16 + 1;
        let key = (gid, unicode.to_string());
        let cid = *self.cids[face].entry(key.clone()).or_insert(next);
        if cid == next {
            self.order[face].push(key);
        }
        cid
    }
}

struct Image {
    dict: String,
    data: Vec<u8>,
    /// The alpha channel: a DeviceGray image used as the soft mask.
    smask: Option<(u32, u32, Vec<u8>)>,
}

/// A page as drawn.
#[derive(Default)]
struct Drawn {
    content: String,
    /// Link rectangles: x0, y0, x1, y1, external address or internal destination.
    annots: Vec<(f64, f64, f64, f64, Target)>,
    w: f64,
    h: f64,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Uri(String),
    Dest(String),
}

struct Writer<'a> {
    doc: &'a Doc,
    assets: &'a Assets,
    items: Vec<Item>,
    snaps: Vec<Option<Snapshot>>,
    placed_at: Vec<Option<usize>>,
    placements: Vec<Placement>,
    pages: Vec<PageOut>,
    images: Vec<Image>,
    /// Header rows of each table, to repeat.
    headers: HashMap<usize, Vec<usize>>,
    tables: usize,
    sec: usize,
    col: usize,
    cursor: f64,
    band_top: f64,
    band: usize,
    col_empty: bool,
    /// Items before this one cannot be moved (a page or section break came after them).
    floor: usize,
    carry: Vec<NoteLine>,
    placed: HashSet<u32>,
    /// For each item: the passage (segment id) it belongs to and how far into the passage's
    /// text it starts (0 = its start), when it begins a passage or a line of one.
    origins: Vec<Option<(String, f32)>>,
}

fn pt(tw: impl Into<f64>) -> f64 {
    tw.into() / 20.0
}

impl Section {
    fn w(&self) -> f64 {
        pt(self.width)
    }
    fn h(&self) -> f64 {
        pt(self.height)
    }
    fn col_w(&self) -> f64 {
        let n = self.columns.max(1) as f64;
        (pt(self.text_width()) - pt(self.gap) * (n - 1.0)) / n
    }
    fn same_page(&self, o: &Section) -> bool {
        (
            self.width,
            self.height,
            self.top,
            self.bottom,
            self.left,
            self.right,
            self.gutter,
            self.mirror,
        ) == (
            o.width, o.height, o.top, o.bottom, o.left, o.right, o.gutter, o.mirror,
        )
    }
}

impl<'a> Writer<'a> {
    fn new(doc: &'a Doc, assets: &'a Assets) -> Self {
        Writer {
            doc,
            assets,
            items: Vec::new(),
            snaps: Vec::new(),
            placed_at: Vec::new(),
            placements: Vec::new(),
            pages: Vec::new(),
            images: Vec::new(),
            headers: HashMap::new(),
            tables: 0,
            sec: 0,
            col: 0,
            cursor: 0.0,
            band_top: 0.0,
            band: 0,
            col_empty: true,
            floor: 0,
            carry: Vec::new(),
            placed: HashSet::new(),
            origins: Vec::new(),
        }
    }

    fn section(&self) -> &'a Section {
        &self.doc.sections[self.sec.min(self.doc.sections.len() - 1)]
    }

    fn normal(&self) -> Base {
        self.doc.styles.get("normal").map(Base::of).unwrap_or(Base {
            family: FontFamily::Times,
            size: 12.0,
            bold: false,
            italic: false,
            underline: false,
            small_caps: false,
            color: [0, 0, 0],
        })
    }

    // ---- pages, columns, notes ------------------------------------------------------------

    fn page(&mut self) -> &mut PageOut {
        if self.pages.is_empty() {
            self.new_page();
        }
        self.pages.last_mut().expect("page")
    }

    fn notes_h(&self) -> f64 {
        self.pages
            .last()
            .map(|p| p.notes.iter().map(|l| NOTE_LEAD + l.gap).sum())
            .unwrap_or(0.0)
    }

    /// The lowest point (from the top) content may reach, with the notes on the page and
    /// `extra` more.
    fn limit(&self, extra: f64) -> f64 {
        let s = self.section();
        let h = self.notes_h() + extra;
        let bottom = s.h() - pt(s.bottom);
        if h == 0.0 {
            bottom + self.normal().size * 0.3
        } else {
            bottom - h - 2.0 * NOTE_SEP
        }
    }

    fn new_page(&mut self) {
        let number = match self.pages.last() {
            None => self.section().number_start.unwrap_or(1) as u64,
            Some(p) => p.number + 1,
        };
        self.pages.push(PageOut {
            sec: self.sec,
            number,
            first_of_section: self.pages.is_empty(),
            notes: Vec::new(),
            body: false,
            low: 0.0,
        });
        self.start_band(pt(self.section().top));
        // Notes carried over from the page before come first, in at most the lower half of
        // the page so the text goes on above them.
        let carry = std::mem::take(&mut self.carry);
        let s = self.section();
        let half = (pt(s.top) + s.h() - pt(s.bottom)) / 2.0;
        self.add_notes(carry, half);
    }

    fn start_band(&mut self, top: f64) {
        self.band += 1;
        self.band_top = top;
        self.cursor = top;
        self.col = 0;
        self.col_empty = true;
    }

    fn next_column(&mut self) {
        if self.col + 1 < self.section().columns as usize {
            self.col += 1;
            self.cursor = self.band_top;
            self.col_empty = true;
        } else {
            self.new_page();
        }
    }

    /// Lay out notes for the foot of the page.
    fn note_lines(&self, ids: &[u32]) -> Vec<NoteLine> {
        let base = Base {
            size: NOTE_SIZE,
            ..self.normal()
        };
        let text_w = pt(self.section().text_width());
        let mut out = Vec::new();
        for &id in ids {
            if self.placed.contains(&id) {
                continue;
            }
            let Some(note) = self.doc.notes.get(id as usize - 1) else {
                continue;
            };
            let mut runs = vec![
                Run {
                    note: Some(id),
                    label: Some(self.doc.footnote_label(id)),
                    ..Default::default()
                },
                Run::plain(" "),
            ];
            runs.extend(note.iter().cloned());
            for (i, mut l) in lines(
                words(&runs, &base),
                (text_w - 36.0, text_w),
                (36.0, 0.0),
                &[],
                None,
            )
            .into_iter()
            .enumerate()
            {
                // The number in the note is not a reference to place again.
                for p in &mut l.pieces {
                    p.note = None;
                }
                out.push(NoteLine {
                    pieces: l.pieces,
                    x: if i == 0 { 36.0 } else { 0.0 },
                    gap: if i == 0 { NOTE_GAP } else { 0.0 },
                });
            }
        }
        out
    }

    /// Put note lines at the foot of the current page, below content reaching `low` (from the
    /// top); what does not fit waits for the next page.
    fn add_notes(&mut self, lines: Vec<NoteLine>, low: f64) {
        let s = self.section();
        let bottom = s.h() - pt(s.bottom);
        let mut rest = lines.into_iter();
        for mut l in rest.by_ref() {
            let page = self.page();
            if page.notes.is_empty() {
                l.gap = 0.0;
            }
            let h: f64 = page.notes.iter().map(|x| NOTE_LEAD + x.gap).sum::<f64>() + NOTE_LEAD + l.gap;
            let low = low.max(page.low);
            // At least one line goes on every page, so a long note always moves forward.
            if !page.notes.is_empty() && bottom - h - 2.0 * NOTE_SEP < low {
                l.gap = NOTE_GAP;
                self.carry.push(l);
                break;
            }
            page.notes.push(l);
        }
        self.carry.extend(rest);
    }

    fn snapshot(&self) -> Snapshot {
        let p = self.pages.last();
        Snapshot {
            placements: self.placements.len(),
            page: self.pages.len(),
            col: self.col,
            cursor: self.cursor,
            col_empty: self.col_empty,
            notes: p.map(|p| p.notes.len()).unwrap_or(0),
            carry: self.carry.clone(),
            placed: self.placed.clone(),
            body: p.is_some_and(|p| p.body),
            low: p.map(|p| p.low).unwrap_or(0.0),
        }
    }

    fn restore(&mut self, s: &Snapshot) {
        for p in self.placements.drain(s.placements..) {
            self.placed_at[p.item] = None;
        }
        self.pages.truncate(s.page);
        self.col = s.col;
        self.cursor = s.cursor;
        self.col_empty = s.col_empty;
        self.carry = s.carry.clone();
        self.placed = s.placed.clone();
        if let Some(p) = self.pages.last_mut() {
            p.notes.truncate(s.notes);
            p.body = s.body;
            p.low = s.low;
        }
    }

    // ---- placing items --------------------------------------------------------------------

    fn push(&mut self, items: Vec<Item>) {
        let none = vec![None; items.len()];
        self.push_from(items, none);
    }

    /// Push items with where each starts in its passage (see `origins`).
    fn push_from(&mut self, mut items: Vec<Item>, origins: Vec<Option<(String, f32)>>) {
        let mut origins = origins.into_iter();
        for it in items.drain(..) {
            self.origins.push(origins.next().flatten());
            let i = self.items.len();
            // Header rows of a table are kept to repeat on the pages it continues on.
            if let Some((t, true, _)) = it.table {
                self.headers.entry(t).or_default().push(i);
            }
            self.items.push(it);
            self.snaps.push(None);
            self.placed_at.push(None);
            self.place(i);
        }
    }

    fn place(&mut self, i: usize) {
        if self.pages.is_empty() {
            self.new_page();
        }
        if self.items[i].page_break_before && self.page().body {
            self.new_page();
            self.floor = i;
        }
        loop {
            // A table row starting a column mid-table: its header rows come first.
            if self.col_empty {
                if let Some((t, false, false)) = self.items[i].table {
                    let prev_same = self
                        .placements
                        .last()
                        .is_some_and(|p| self.items[p.item].table.map(|x| x.0) == Some(t));
                    if prev_same {
                        let heads = self.headers.get(&t).cloned().unwrap_or_default();
                        for h in heads {
                            let copy = self.items[h].clone();
                            let k = self.items.len();
                            self.items.push(Item {
                                keep_next: false,
                                ..copy
                            });
                            self.snaps.push(None);
                            self.placed_at.push(None);
                            self.commit(k);
                        }
                    }
                }
            }
            let it = &self.items[i];
            let space = if self.col_empty { 0.0 } else { it.before };
            let lines = self.note_lines(&it.notes);
            let all: f64 = lines.iter().map(|l| NOTE_LEAD + l.gap).sum();
            let first: f64 = lines.iter().take(2).map(|l| NOTE_LEAD + l.gap).sum();
            let bottom = self.cursor + space + it.fit;
            // When the notes do not all fit, the line still stays if it and the first lines of
            // its notes do (the rest of a long note continues on the next page, as Word does).
            let fits = bottom <= self.limit(all) || (!lines.is_empty() && bottom <= self.limit(first));
            if fits || self.col_empty {
                self.snaps[i] = Some(self.snapshot());
                self.commit(i);
                return;
            }
            // It does not fit: the items it must stay with go to the next column together.
            let mut j = i;
            while j > self.floor
                && self.items[j - 1].keep_next
                && self.placed_at[j - 1].is_some_and(|p| {
                    let p = &self.placements[p];
                    p.page + 1 == self.pages.len() && p.col == self.col && p.band == self.band
                })
            {
                j -= 1;
            }
            if j < i {
                let at_top = self.placed_at[j]
                    .map(|p| self.placements[p].at_top)
                    .unwrap_or(true);
                if !at_top {
                    if let Some(s) = self.snaps[j].clone() {
                        self.restore(&s);
                        self.next_column();
                        for k in j..=i {
                            self.place(k);
                        }
                        return;
                    }
                }
            }
            self.next_column();
        }
    }

    fn commit(&mut self, i: usize) {
        let space = if self.col_empty { 0.0 } else { self.items[i].before };
        let top = self.cursor + space;
        let at_top = self.col_empty;
        let notes = self.items[i].notes.clone();
        let lines = self.note_lines(&notes);
        self.placements.push(Placement {
            item: i,
            page: self.pages.len() - 1,
            sec: self.sec,
            col: self.col,
            top,
            at_top,
            band: self.band,
        });
        self.placed_at[i] = Some(self.placements.len() - 1);
        let it = &self.items[i];
        let (h, after, fit) = (it.h, it.after, it.fit);
        self.cursor = top + h + after;
        self.col_empty = false;
        let low = top + fit;
        {
            let p = self.page();
            p.body = true;
            p.low = p.low.max(low);
        }
        for n in &notes {
            self.placed.insert(*n);
        }
        self.add_notes(lines, low);
    }

    /// A page or section break: nothing before it moves after it.
    fn barrier(&mut self) {
        self.floor = self.items.len();
    }

    fn page_break(&mut self) {
        if self.page().body {
            self.new_page();
        }
        self.barrier();
    }

    /// End a multi-column band by balancing its columns; returns where the next band starts.
    fn balance(&mut self) -> f64 {
        let cols = self.section().columns as usize;
        let ps: Vec<usize> = (0..self.placements.len())
            .filter(|&k| {
                let p = &self.placements[k];
                p.band == self.band && p.page + 1 == self.pages.len()
            })
            .collect();
        if ps.is_empty() {
            return self.band_top;
        }
        if cols <= 1 {
            return self.cursor;
        }
        let ext = |k: usize, first: bool| {
            let it = &self.items[self.placements[k].item];
            (if first { 0.0 } else { it.before }) + it.h + it.after
        };
        let total: f64 = ps.iter().enumerate().map(|(n, &k)| ext(k, n == 0)).sum();
        let tallest = ps.iter().map(|&k| ext(k, true)).fold(0.0, f64::max);
        let assign = |hgt: f64| -> Option<Vec<(usize, f64)>> {
            let mut out = Vec::new();
            let (mut col, mut y) = (0usize, 0.0);
            for &k in &ps {
                let e = ext(k, y == 0.0);
                if y > 0.0 && y + e > hgt + 0.01 {
                    col += 1;
                    y = 0.0;
                    if col >= cols {
                        return None;
                    }
                }
                let it = &self.items[self.placements[k].item];
                let before = if y == 0.0 { 0.0 } else { it.before };
                out.push((col, y + before));
                y += ext(k, y == 0.0);
            }
            Some(out)
        };
        let (mut lo, mut hi) = (tallest.max(total / cols as f64), total.max(tallest));
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if assign(mid).is_some() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let Some(layout) = assign(hi) else {
            return self.cursor;
        };
        let mut low: f64 = 0.0;
        for (&k, (col, y)) in ps.iter().zip(layout) {
            let it = &self.items[self.placements[k].item];
            let p = &mut self.placements[k];
            p.col = col;
            p.top = self.band_top + y;
            p.at_top = y == 0.0;
            low = low.max(p.top + it.h + it.after);
        }
        low
    }

    fn section_break(&mut self, n: usize) {
        let next = &self.doc.sections[n];
        let continuous =
            next.start == Start::Continuous && next.same_page(self.section()) && !self.pages.is_empty();
        if continuous {
            let top = self.balance();
            self.sec = n;
            self.start_band(top);
        } else {
            let blank = !self.pages.last().is_some_and(|p| p.body);
            self.sec = n;
            if blank && !self.pages.is_empty() {
                // Nothing on this page yet: the new section starts here.
                let start = next.number_start;
                if let Some(p) = self.pages.last_mut() {
                    p.sec = n;
                    p.first_of_section = true;
                    if let Some(s) = start {
                        p.number = s as u64;
                    }
                }
                let top = pt(next.top);
                self.start_band(top);
            } else {
                self.new_page();
                if let Some(p) = self.pages.last_mut() {
                    p.first_of_section = true;
                    if let Some(s) = next.number_start {
                        p.number = s as u64;
                    }
                }
            }
            // Odd or even page: a blank page goes in between when needed.
            let parity = |p: u64| match next.start {
                Start::OddPage => !p.is_multiple_of(2),
                Start::EvenPage => p.is_multiple_of(2),
                _ => true,
            };
            if self.pages.last().is_some_and(|p| !parity(p.number)) {
                if let Some(p) = self.pages.last_mut() {
                    p.body = true;
                }
                self.new_page();
                if let Some(p) = self.pages.last_mut() {
                    p.first_of_section = true;
                }
            }
        }
        self.barrier();
    }

    // ---- building items -------------------------------------------------------------------

    fn para_items(&self, p: &Para, col_w: f64) -> Vec<Item> {
        let r = p.resolve(&self.doc.styles);
        let st = &r.style;
        let base = Base::of(st);
        let left = pt(st.left);
        let right = pt(st.right);
        let first = pt(st.first);
        let list = matches!(p.kind, PKind::ListItem(_));
        // A list item's marker hangs before its text; the text starts at the indent.
        let first_x = if list { left } else { left + first };
        let rest_x = left;
        let tabs: Vec<f64> = r.tabs.iter().map(|t| pt(*t)).collect();
        // Automatic hyphenation in the paper's language: body text, quotations, list items and
        // captions; never headings, title lines or references, nor a paragraph that refuses it.
        let hy = (self.doc.hyphenate
            && p.fmt.no_hyphen != Some(true)
            && matches!(
                p.kind,
                PKind::Body | PKind::Quote | PKind::ListItem(_) | PKind::Caption | PKind::Plain
            )
            && p.style != "toc")
            .then(|| crate::hyphen::for_language(self.doc.language.as_deref()))
            .flatten();
        let ls = lines(
            words(&p.runs, &base),
            (col_w - right - first_x, col_w - right - rest_x),
            (first_x, rest_x),
            &tabs,
            hy,
        );
        let n = ls.len();
        let mut items = Vec::with_capacity(n);
        for (i, l) in ls.into_iter().enumerate() {
            let size = l
                .pieces
                .iter()
                .filter(|p| p.note.is_none())
                .map(|p| p.size)
                .fold(0.0, f64::max);
            let size = if size == 0.0 { base.size } else { size };
            let lead = size * SINGLE * st.line as f64 / 240.0;
            let x0 = if i == 0 { first_x } else { rest_x };
            let avail = col_w - right - x0;
            let w = line_width(&l.pieces);
            let gaps = l
                .pieces
                .iter()
                .take(l.pieces.len().saturating_sub(1))
                .filter(|p| p.gap)
                .count();
            let (x, extra) = match st.align {
                TextAlign::Center => (x0 + (avail - w) / 2.0, 0.0),
                TextAlign::Right => (x0 + avail - w, 0.0),
                TextAlign::Justify if !l.forced && gaps > 0 => (x0, ((avail - w) / gaps as f64).max(0.0)),
                _ => (x0, 0.0),
            };
            let mut draws = Vec::new();
            if i == 0 {
                for a in p.seg.iter().chain(p.bookmark.iter()) {
                    draws.push(Draw::Anchor(a.clone()));
                }
                if let PKind::ListItem(m) = &p.kind {
                    let mp = Piece {
                        text: m.marker.clone(),
                        font: Font::roman(base.family),
                        size: base.size,
                        rise: 0.0,
                        underline: false,
                        strike: false,
                        color: base.color,
                        highlight: None,
                        link: None,
                        anchor: None,
                        note: None,
                        tab: 0.0,
                        gap: false,
                        math: None,
                        comments: Vec::new(),
                        dest: None,
                    };
                    draws.push(Draw::Line {
                        pieces: vec![mp],
                        x: left + first,
                        base: size,
                        extra: 0.0,
                    });
                }
            }
            let notes: Vec<u32> = l.pieces.iter().filter_map(|p| p.note).collect();
            for d in l.pieces.iter().filter_map(|p| p.dest.as_ref()) {
                draws.push(Draw::Anchor(d.clone()));
            }
            draws.push(Draw::Line {
                pieces: l.pieces,
                x,
                base: size,
                extra,
            });
            let mut keep = st.keep_lines && i + 1 < n;
            if st.widow && n >= 2 && (i == 0 || i + 2 == n) {
                keep = true;
            }
            if i + 1 == n && st.keep_next {
                keep = true;
            }
            items.push(Item {
                h: lead,
                fit: size,
                before: if i == 0 { pt(st.before) } else { 0.0 },
                after: if i + 1 == n { pt(st.after) } else { 0.0 },
                keep_next: keep,
                page_break_before: i == 0 && st.page_break_before,
                notes,
                draws,
                numbered: Some((size, size)),
                table: None,
            });
        }
        items
    }

    /// A display equation, centred, its number at the right margin (ADR-0049).
    fn equation_items(&self, latex: &str, number: Option<&str>, col_w: f64) -> Vec<Item> {
        let base = self.normal();
        let Ok(eq) = math::parse(latex) else {
            let mut p = Para::new(
                PKind::Front,
                "normal",
                vec![Run::plain(&format!("[equation not converted: {latex}]"))],
            );
            p.fmt.align = Some(TextAlign::Center);
            p.fmt.first = Some(0);
            return self.para_items(&p, col_w);
        };
        let b = math::layout(&eq, true, base.size, &font::KatexMetrics);
        let f = Font::roman(base.family);
        let num_w = number.map(|n| width(n, f, base.size) + 18.0).unwrap_or(0.0);
        let room = col_w - 2.0 * num_w;
        let k = if b.width > room && b.width > 0.0 {
            (room / b.width).max(0.4)
        } else {
            1.0
        };
        let lead = base.size * SINGLE;
        let above = (b.height * k).max(base.size * 0.8);
        let below = (b.depth * k).max(base.size * 0.3);
        let mut draws = vec![Draw::Math {
            b: Arc::new(b.clone()),
            x: (col_w - b.width * k) / 2.0,
            base: above,
            k,
        }];
        if let Some(n) = number {
            draws.push(Draw::Line {
                pieces: vec![Piece {
                    text: n.to_string(),
                    font: f,
                    size: base.size,
                    rise: 0.0,
                    underline: false,
                    strike: false,
                    color: base.color,
                    highlight: None,
                    link: None,
                    anchor: None,
                    note: None,
                    tab: 0.0,
                    gap: false,
                    math: None,
                    comments: Vec::new(),
                    dest: None,
                }],
                x: col_w - width(n, f, base.size),
                base: above,
                extra: 0.0,
            });
        }
        let h = above + below;
        vec![Item {
            h,
            fit: h,
            before: lead * 0.5,
            after: lead * 0.5,
            draws,
            ..Default::default()
        }]
    }

    /// A code listing: label and caption, then the code in Courier New (Liberation Mono) at
    /// 10 pt, single spaced, long lines wrapped by character, optional line numbers.
    fn code_items(&self, c: &Code, col_w: f64) -> Vec<Item> {
        let mut out = Vec::new();
        if let Some(l) = &c.label {
            let mut runs = vec![Run {
                text: l.clone(),
                bold: true,
                ..Default::default()
            }];
            if let Some(cap) = &c.caption {
                runs.push(Run {
                    line_break: true,
                    ..Default::default()
                });
                runs.push(Run {
                    text: cap.clone(),
                    italic: true,
                    ..Default::default()
                });
            }
            let mut p = Para::new(PKind::Caption, "normal", runs);
            p.fmt.first = Some(0);
            p.fmt.keep_next = Some(true);
            out.extend(self.para_items(&p, col_w));
        }
        let normal = self.normal();
        let mono = Font::roman(FontFamily::Courier);
        let size = 10.0;
        let lead = size * SINGLE;
        let cell = width("M", mono, size).max(0.1);
        let lines = crate::mathcode::code_lines(&c.code);
        let digits = lines.len().to_string().len();
        let gutter = if c.line_numbers {
            (digits as f64 + 2.0) * cell
        } else {
            0.0
        };
        let x0 = 18.0 + gutter;
        let per_line = (((col_w - x0) / cell).floor() as usize).max(8);
        let piece = |text: String| Piece {
            text,
            font: mono,
            size,
            rise: 0.0,
            underline: false,
            strike: false,
            color: normal.color,
            highlight: None,
            link: None,
            anchor: None,
            note: None,
            tab: 0.0,
            gap: false,
            math: None,
            comments: Vec::new(),
            dest: None,
        };
        let total: usize = lines
            .iter()
            .map(|l| l.chars().count().div_ceil(per_line).max(1))
            .sum();
        let mut k = 0usize;
        for (n, line) in lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let parts: Vec<String> = if chars.is_empty() {
                vec![String::new()]
            } else {
                chars.chunks(per_line).map(|p| p.iter().collect()).collect()
            };
            for (j, part) in parts.into_iter().enumerate() {
                k += 1;
                let mut draws = Vec::new();
                if c.line_numbers && j == 0 {
                    draws.push(Draw::Line {
                        pieces: vec![piece(format!("{:>digits$}", n + 1))],
                        x: 18.0,
                        base: size,
                        extra: 0.0,
                    });
                }
                if !part.is_empty() {
                    draws.push(Draw::Line {
                        pieces: vec![piece(part)],
                        x: x0,
                        base: size,
                        extra: 0.0,
                    });
                }
                out.push(Item {
                    h: lead,
                    fit: lead,
                    before: if k == 1 { lead * 0.5 } else { 0.0 },
                    after: if k == total {
                        normal.size * SINGLE * 0.5
                    } else {
                        0.0
                    },
                    keep_next: k < total && total <= 6,
                    draws,
                    ..Default::default()
                });
            }
        }
        out
    }

    fn rule_item(&self, col_w: f64) -> Item {
        let b = self.normal();
        let h = b.size * SINGLE;
        Item {
            h,
            fit: h,
            draws: vec![Draw::Rule {
                x0: 0.0,
                x1: col_w,
                dy: h / 2.0,
                w: 0.75,
                color: [0x55, 0x55, 0x55],
                top: false,
            }],
            ..Default::default()
        }
    }

    fn toc_items(&self, t: &Toc, col_w: f64) -> Vec<Item> {
        let mut out = Vec::new();
        if let Some(title) = &t.title {
            let mut p = Para::new(PKind::Front, "title", vec![Run::plain(title)]);
            p.fmt.keep_next = Some(true);
            out.extend(self.para_items(&p, col_w));
        }
        let st = self.doc.styles.get("toc").cloned();
        let base = st.as_ref().map(Base::of).unwrap_or_else(|| self.normal());
        let line = st.as_ref().map(|s| s.line).unwrap_or(480) as f64 / 240.0;
        let lead = base.size * SINGLE * line;
        if t.entries.is_empty() {
            let what = match t.kind.as_str() {
                "figures" => "No figures yet.",
                "tables" => "No tables yet.",
                "listings" => "No listings yet.",
                _ => "No headings yet.",
            };
            let p = Para::new(PKind::Body, "toc", vec![Run::plain(what)]);
            out.extend(self.para_items(&p, col_w));
            return out;
        }
        for e in &t.entries {
            let indent = 18.0 * (e.level.saturating_sub(1)) as f64;
            let run = Run {
                text: e.text.clone(),
                anchor: Some(e.target.clone()),
                ..Default::default()
            };
            let num = Piece {
                text: e.page.clone(),
                font: Font {
                    family: base.family,
                    bold: base.bold,
                    italic: base.italic,
                },
                size: base.size,
                rise: 0.0,
                underline: false,
                strike: false,
                color: base.color,
                highlight: None,
                link: None,
                anchor: Some(e.target.clone()),
                note: None,
                tab: 0.0,
                gap: false,
                math: None,
                comments: Vec::new(),
                dest: None,
            };
            let nw = num.width();
            let ls = lines(
                words(&[run], &base),
                (col_w - indent - nw - 24.0, col_w - indent - nw - 24.0),
                (indent, indent),
                &[],
                None,
            );
            let k = ls.len();
            for (i, l) in ls.into_iter().enumerate() {
                let mut draws = vec![];
                let w = line_width(&l.pieces);
                draws.push(Draw::Line {
                    pieces: l.pieces,
                    x: indent,
                    base: base.size,
                    extra: 0.0,
                });
                if i + 1 == k {
                    // Leaders, then the page flush right.
                    let dot = Piece {
                        text: ".".into(),
                        anchor: None,
                        ..num.clone()
                    };
                    let dw = dot.width().max(0.1) * 2.0;
                    let from = indent + w + 6.0;
                    let to = col_w - nw - 6.0;
                    let count = ((to - from) / dw).floor().max(0.0) as usize;
                    if count > 0 {
                        draws.push(Draw::Line {
                            pieces: vec![Piece {
                                text: ". ".repeat(count).trim_end().to_string(),
                                ..dot
                            }],
                            x: to - count as f64 * dw + dw / 2.0,
                            base: base.size,
                            extra: 0.0,
                        });
                    }
                    draws.push(Draw::Line {
                        pieces: vec![num.clone()],
                        x: col_w - nw,
                        base: base.size,
                        extra: 0.0,
                    });
                }
                out.push(Item {
                    h: lead,
                    fit: base.size,
                    keep_next: i + 1 < k,
                    draws,
                    ..Default::default()
                });
            }
        }
        out
    }

    fn table_items(&mut self, t: &Table, col_w: f64) -> Vec<Item> {
        self.tables += 1;
        let tid = self.tables;
        let cols = t.columns();
        let total: f64 = t.widths.iter().map(|w| *w as f64).sum();
        let widths: Vec<f64> = if t.widths.len() == cols && total > 0.0 {
            t.widths.iter().map(|w| col_w * *w as f64 / total).collect()
        } else {
            vec![col_w / cols as f64; cols]
        };
        let xs: Vec<f64> = std::iter::once(0.0)
            .chain(widths.iter().scan(0.0, |a, w| {
                *a += w;
                Some(*a)
            }))
            .collect();
        let grid = t.grid();
        let base = self.normal();
        let lead = base.size * SINGLE;
        let pad = 4.0;
        // Each cell's lines.
        let cell_lines: Vec<Vec<Vec<Line>>> = t
            .rows
            .iter()
            .enumerate()
            .map(|(ri, row)| {
                row.iter()
                    .enumerate()
                    .map(|(ci, c)| {
                        let (_, gc) = grid[ri][ci];
                        let end = (gc + c.colspan.max(1) as usize).min(cols);
                        let w = xs[end] - xs[gc] - 2.0 * pad;
                        let cb = Base {
                            bold: base.bold || c.header || t.header.get(ri).copied().unwrap_or(false),
                            ..base
                        };
                        lines(words(&c.runs, &cb), (w, w), (0.0, 0.0), &[], None)
                    })
                    .collect()
            })
            .collect();
        // Rows are grouped where a cell spans down into the next rows.
        let n = t.rows.len();
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut r = 0;
        while r < n {
            let mut end = r + 1;
            let mut k = r;
            while k < end {
                for c in &t.rows[k] {
                    end = end.max((k + c.rowspan.max(1) as usize).min(n));
                }
                k += 1;
            }
            groups.push((r, end));
            r = end;
        }
        // Row heights: each row as tall as its tallest single-row cell; a spanning cell's
        // extra height goes on the group's last row.
        let mut heights = vec![lead + 2.0 * pad; n];
        for (ri, row) in t.rows.iter().enumerate() {
            for (ci, c) in row.iter().enumerate() {
                if c.rowspan.max(1) == 1 {
                    let h = cell_lines[ri][ci].len().max(1) as f64 * lead + 2.0 * pad;
                    heights[ri] = heights[ri].max(h);
                }
            }
        }
        for (ri, row) in t.rows.iter().enumerate() {
            for (ci, c) in row.iter().enumerate() {
                let span = c.rowspan.max(1) as usize;
                if span > 1 {
                    let end = (ri + span).min(n);
                    let have: f64 = heights[ri..end].iter().sum();
                    let need = cell_lines[ri][ci].len().max(1) as f64 * lead + 2.0 * pad;
                    if need > have {
                        heights[end - 1] += need - have;
                    }
                }
            }
        }
        let thick = 1.0;
        let thin = 0.4;
        let color = t.border_color;
        let mut items = Vec::new();
        for (gi, &(r0, r1)) in groups.iter().enumerate() {
            let gh: f64 = heights[r0..r1].iter().sum();
            let mut draws = Vec::new();
            let mut notes = Vec::new();
            if gi == 0 {
                if let Some(s) = &t.seg {
                    draws.push(Draw::Anchor(s.clone()));
                }
            }
            let row_top = |r: usize| heights[r0..r].iter().sum::<f64>();
            for ri in r0..r1 {
                for (ci, c) in t.rows[ri].iter().enumerate() {
                    let (_, gc) = grid[ri][ci];
                    let end = (gc + c.colspan.max(1) as usize).min(cols);
                    let rend = (ri + c.rowspan.max(1) as usize).min(r1);
                    let (x0, x1) = (xs[gc], xs[end]);
                    let (y0, y1) = (row_top(ri), row_top(rend));
                    if let Some(shade) = c.shade {
                        draws.push(Draw::Rect {
                            x: x0,
                            dy: y0,
                            w: x1 - x0,
                            h: y1 - y0,
                            color: shade,
                        });
                    }
                    let ls = &cell_lines[ri][ci];
                    let text_h = ls.len().max(1) as f64 * lead;
                    let off = match c.valign {
                        VAlign::Top => pad,
                        VAlign::Middle => ((y1 - y0) - text_h) / 2.0,
                        VAlign::Bottom => (y1 - y0) - pad - text_h,
                    };
                    for (li, l) in ls.iter().enumerate() {
                        let w = line_width(&l.pieces);
                        let inner = x1 - x0 - 2.0 * pad;
                        let x = x0
                            + pad
                            + match c.align {
                                TextAlign::Center => (inner - w) / 2.0,
                                TextAlign::Right => inner - w,
                                _ => 0.0,
                            };
                        notes.extend(l.pieces.iter().filter_map(|p| p.note));
                        draws.push(Draw::Line {
                            pieces: l.pieces.clone(),
                            x,
                            base: y0 + off + li as f64 * lead + base.size * 0.85,
                            extra: 0.0,
                        });
                    }
                    if t.borders == Borders::All {
                        for (a, b, d) in [(x0, x1, y0), (x0, x1, y1)] {
                            draws.push(Draw::Rule {
                                x0: a,
                                x1: b,
                                dy: d,
                                w: 0.5,
                                color,
                                top: false,
                            });
                        }
                        for x in [x0, x1] {
                            draws.push(Draw::VRule {
                                x,
                                dy0: y0,
                                dy1: y1,
                                w: 0.5,
                                color,
                            });
                        }
                    }
                }
            }
            let head = t.header.get(r0).copied().unwrap_or(false);
            let last = r1 == n;
            let next_is_body = !t.header.get(r1).copied().unwrap_or(false);
            match t.borders {
                Borders::Academic => {
                    draws.push(Draw::Rule {
                        x0: 0.0,
                        x1: col_w,
                        dy: 0.0,
                        w: thick,
                        color,
                        top: true,
                    });
                    let w = if (head && next_is_body) || last {
                        thick
                    } else {
                        thin
                    };
                    draws.push(Draw::Rule {
                        x0: 0.0,
                        x1: col_w,
                        dy: gh,
                        w,
                        color,
                        top: false,
                    });
                }
                Borders::Horizontal => {
                    draws.push(Draw::Rule {
                        x0: 0.0,
                        x1: col_w,
                        dy: 0.0,
                        w: 0.5,
                        color,
                        top: true,
                    });
                    draws.push(Draw::Rule {
                        x0: 0.0,
                        x1: col_w,
                        dy: gh,
                        w: 0.5,
                        color,
                        top: false,
                    });
                }
                Borders::Outer => {
                    draws.push(Draw::Rule {
                        x0: 0.0,
                        x1: col_w,
                        dy: 0.0,
                        w: 0.75,
                        color,
                        top: true,
                    });
                    if last {
                        draws.push(Draw::Rule {
                            x0: 0.0,
                            x1: col_w,
                            dy: gh,
                            w: 0.75,
                            color,
                            top: false,
                        });
                    }
                    draws.push(Draw::VRule {
                        x: 0.0,
                        dy0: 0.0,
                        dy1: gh,
                        w: 0.75,
                        color,
                    });
                    draws.push(Draw::VRule {
                        x: col_w,
                        dy0: 0.0,
                        dy1: gh,
                        w: 0.75,
                        color,
                    });
                }
                Borders::All | Borders::None => {}
            }
            items.push(Item {
                h: gh,
                fit: gh,
                before: 0.0,
                after: if last { 10.0 } else { 0.0 },
                keep_next: head && t.repeat_header,
                notes,
                draws,
                table: Some((tid, head && t.repeat_header, gi == 0)),
                ..Default::default()
            });
        }
        items
    }

    /// A picture on its own lines, at its side of the column and its width (ADR-0074). PDF does
    /// not flow words beside a picture: a square wrap is laid out as top-and-bottom.
    fn image_item(&mut self, asset_id: &str, alt: &str, layout: PictureLayout, col_w: f64) -> Vec<Item> {
        let obj = self
            .assets
            .get(asset_id)
            .and_then(Asset::picture)
            // Cropped, mirrored and turned as the paper shows it (the original is untouched).
            .map(|p| image_object(&img::shown(p, &layout)));
        let s = self.section();
        let lead = self.normal().size * SINGLE * 2.0;
        match obj {
            Some((im, pw, ph)) => {
                let room = s.h() - pt(s.top) - pt(s.bottom) - lead;
                let (w, h) = layout.fit(pw, ph, col_w, room);
                self.images.push(im);
                let n = self.images.len();
                vec![Item {
                    h: h + (lead - self.normal().size),
                    fit: h,
                    draws: vec![Draw::Image {
                        n,
                        x: match layout.align {
                            HAlign::Left => 0.0,
                            HAlign::Center => (col_w - w) / 2.0,
                            HAlign::Right => col_w - w,
                        },
                        w,
                        h,
                    }],
                    ..Default::default()
                }]
            }
            None => {
                let label = placeholder(self.assets, asset_id, alt);
                let mut p = Para::new(PKind::Front, "normal", vec![Run::plain(&label)]);
                p.fmt.align = Some(TextAlign::Center);
                p.fmt.first = Some(0);
                self.para_items(&p, col_w)
            }
        }
    }

    fn run(&mut self) {
        self.new_page();
        for (i, b) in self.doc.blocks.iter().enumerate() {
            let col_w = self.section().col_w();
            let single = self.doc.single_spaced.iter().any(|r| r.contains(&i));
            match b {
                Block::PageBreak => self.page_break(),
                Block::SectionBreak(n) => self.section_break(*n),
                Block::P(p) if single && p.fmt.line.is_none() => {
                    // Report sections: about 17 pt between 12 pt lines.
                    let mut q = p.clone();
                    q.fmt.line = Some(REPORT_LINE);
                    let items = self.para_items(&q, col_w);
                    let o = line_origins(&items, p.seg.as_deref());
                    self.push_from(items, o);
                }
                Block::P(p) => {
                    let items = self.para_items(p, col_w);
                    let o = line_origins(&items, p.seg.as_deref());
                    self.push_from(items, o);
                }
                Block::Table(t) => {
                    let items = self.table_items(t, col_w);
                    let mut o = vec![None; items.len()];
                    if let (Some(first), Some(seg)) = (o.first_mut(), t.seg.as_ref()) {
                        *first = Some((seg.clone(), 0.0));
                    }
                    self.push_from(items, o);
                }
                Block::Image {
                    asset_id,
                    alt,
                    layout,
                } => {
                    let items = self.image_item(asset_id, alt, *layout, col_w);
                    self.push(items);
                }
                Block::TextBox { paras, seg } => {
                    let t = crate::model::text_box_table(paras, seg);
                    let items = self.table_items(&t, col_w);
                    let mut o = vec![None; items.len()];
                    if let (Some(first), Some(seg)) = (o.first_mut(), t.seg.as_ref()) {
                        *first = Some((seg.clone(), 0.0));
                    }
                    self.push_from(items, o);
                }
                Block::Rule => {
                    let it = self.rule_item(col_w);
                    self.push(vec![it]);
                }
                Block::Toc(t) => {
                    let items = self.toc_items(t, col_w);
                    self.push(items);
                }
                Block::Equation { latex, number } => {
                    let items = self.equation_items(latex, number.as_deref(), col_w);
                    self.push(items);
                }
                Block::Code(c) => {
                    let items = self.code_items(c, col_w);
                    self.push(items);
                }
                Block::Index(x) => {
                    for p in x.paras() {
                        let items = self.para_items(&p, col_w);
                        self.push(items);
                    }
                }
                // Expanded into "Notes" before the PDF is written (`Doc::expand_endnotes`).
                Block::Endnotes | Block::SectionEndnotes(_) => {}
            }
        }
        // Notes whose reference was never placed (none in practice) and notes still waiting go
        // on pages of their own rather than being lost.
        let rest: Vec<u32> = (1..=self.doc.notes.len() as u32)
            .filter(|n| !self.placed.contains(n))
            .collect();
        let lines = self.note_lines(&rest);
        self.carry.extend(lines);
        while !self.carry.is_empty() {
            if let Some(p) = self.pages.last_mut() {
                p.body = true;
            }
            self.new_page();
        }
    }

    /// Where each page begins: the first passage (or line of one) placed on it. A page that
    /// begins with something that is not a passage (a picture, an equation) is said to begin
    /// after the last passage before it.
    fn page_starts(&self) -> Vec<PageStart> {
        let mut out: Vec<PageStart> = Vec::new();
        let mut seen = HashSet::new();
        let mut last: Option<(String, f32)> = None;
        let mut furthest: Option<usize> = None;
        for (n, p) in self.placements.iter().enumerate() {
            // Header rows repeated on a later page are not where anything begins.
            let repeat = furthest.is_some_and(|f| p.item <= f);
            let origin = if repeat {
                None
            } else {
                self.origins.get(p.item).cloned().flatten()
            };
            if seen.insert(p.page) {
                let page = &self.pages[p.page];
                let sec = &self.doc.sections[p.sec];
                let number = format_number(page.number, sec.number_format);
                // Nothing of the paper's own before (a title page, a running title): the
                // page begins before the first passage placed on it, if any.
                let ahead = || {
                    self.placements[n..]
                        .iter()
                        .take_while(|q| q.page == p.page)
                        .find_map(|q| self.origins.get(q.item).cloned().flatten())
                };
                let (segment, at, after) = match (&origin, &last) {
                    (Some((s, a)), _) => (Some(s.clone()), *a, false),
                    (None, Some((s, _))) => (Some(s.clone()), 1.0, true),
                    (None, None) => match ahead() {
                        Some((s, a)) => (Some(s), a, false),
                        None => (None, 0.0, false),
                    },
                };
                out.push(PageStart {
                    index: p.page as u32,
                    number,
                    segment,
                    at,
                    after,
                    columns: sec.columns.max(1),
                });
            }
            if origin.is_some() {
                last = origin;
            }
            furthest = Some(furthest.map_or(p.item, |f| f.max(p.item)));
        }
        out
    }

    /// The page each anchored place is on, as printed.
    fn anchors(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for p in &self.placements {
            for d in &self.items[p.item].draws {
                if let Draw::Anchor(a) = d {
                    let page = &self.pages[p.page];
                    let f = self.doc.sections[p.sec].number_format;
                    out.entry(a.clone())
                        .or_insert_with(|| format_number(page.number, f));
                }
            }
        }
        out
    }
}

// ---- drawing ----------------------------------------------------------------------------------

fn colour_op(c: [u8; 3], stroke: bool) -> String {
    format!(
        "{:.3} {:.3} {:.3} {}",
        c[0] as f64 / 255.0,
        c[1] as f64 / 255.0,
        c[2] as f64 / 255.0,
        if stroke { "RG" } else { "rg" }
    )
}

struct Painter {
    fonts: FontUse,
    /// Math faces (KaTeX fonts) used by equations.
    mfonts: MathUse,
    pages: Vec<Drawn>,
    dests: Vec<(String, usize, f64)>,
    /// Open comments' colours by number, in an export with comments in the margin (ADR-0066).
    comment_colors: HashMap<u32, [u8; 3]>,
    /// Where each comment's words begin: (number, page, x, baseline y), first place only.
    spots: Vec<(u32, usize, f64, f64)>,
}

/// A colour mixed with white (`k` of the colour), for highlights and balloon fills.
fn tint(c: [u8; 3], k: f64) -> [u8; 3] {
    let m = |v: u8| (255.0 - (255.0 - v as f64) * k).round().clamp(0.0, 255.0) as u8;
    [m(c[0]), m(c[1]), m(c[2])]
}

impl Painter {
    fn text_at(&mut self, x: f64, y: f64, text: &str, f: Font, size: f64, color: [u8; 3]) -> String {
        if text.is_empty() {
            return String::new();
        }
        format!(
            "BT {} /F{} {size} Tf {x:.2} {y:.2} Td {} Tj ET\n",
            colour_op(color, false),
            f.idx(),
            self.fonts.encode(text, f)
        )
    }

    /// Draw a laid-out equation with its baseline at (x, y), scaled by `k`.
    fn math_at(&mut self, x: f64, y: f64, b: &math::MathBox, k: f64) -> String {
        let mut s = String::new();
        for it in &b.items {
            match it {
                math::Item::Glyph {
                    face,
                    ch,
                    unicode,
                    x: gx,
                    y: gy,
                    size,
                    sx,
                    sy,
                } => {
                    let i = math::Face::ALL.iter().position(|f| f == face).unwrap_or(0);
                    let gid = font::math_faces()[i].lookup(*ch).unwrap_or(0);
                    let cid = self.mfonts.encode(i, gid, unicode);
                    s.push_str(&format!(
                        "BT /M{i} 1 Tf {:.3} 0 0 {:.3} {:.2} {:.2} Tm <{cid:04X}> Tj ET\n",
                        size * sx * k,
                        size * sy * k,
                        x + gx * k,
                        y + gy * k
                    ));
                }
                math::Item::Rule { x: rx, y: ry, w, h } => {
                    s.push_str(&format!(
                        "{:.2} {:.2} {:.2} {:.2} re f\n",
                        x + rx * k,
                        y + ry * k,
                        w * k,
                        h.max(0.4) * k
                    ));
                }
            }
        }
        s
    }

    /// Draw a line of pieces with its baseline at `y` (PDF coordinates); `extra` widens gaps.
    fn line(&mut self, page: usize, pieces: &[Piece], x0: f64, y: f64, extra: f64) {
        let mut x = x0;
        let mut back = String::new();
        let mut s = String::new();
        let mut fore = String::new();
        let mut annots: Vec<(f64, f64, f64, f64, Target)> = Vec::new();
        // Neighbouring pieces in the same font, size, height and colour are shown as one
        // string (the advances are the font's own, so the positions are the same).
        let mut group: Option<(f64, Font, f64, f64, [u8; 3], String)> = None;
        let n = pieces.len();
        for (k, p) in pieces.iter().enumerate() {
            if let Some(m) = &p.math {
                if let Some((gx, f, size, rise, c, text)) = group.take() {
                    s.push_str(&self.text_at(gx, y + rise, &text, f, size, c));
                }
                s.push_str(&self.math_at(x, y, m, 1.0));
                x += m.width;
                continue;
            }
            let same = extra == 0.0
                && p.tab == 0.0
                && (k == 0 || pieces[k - 1].tab == 0.0)
                && group
                    .as_ref()
                    .is_some_and(|g| g.1 == p.font && g.2 == p.size && g.3 == p.rise && g.4 == p.color);
            if !same {
                if let Some((gx, f, size, rise, c, text)) = group.take() {
                    s.push_str(&self.text_at(gx, y + rise, &text, f, size, c));
                }
                group = Some((x, p.font, p.size, p.rise, p.color, String::new()));
            }
            if let Some(g) = group.as_mut() {
                g.5.push_str(&p.text);
            }
            let w = p.width();
            let tw = p.trimmed_width();
            if let Some(c) = p
                .comments
                .iter()
                .find_map(|n| self.comment_colors.get(n).map(|c| (*n, *c)))
            {
                back.push_str(&format!(
                    "{} {:.2} {:.2} {:.2} {:.2} re f\n",
                    colour_op(tint(c.1, 0.28), false),
                    x,
                    y - p.size * 0.28 + p.rise,
                    if k + 1 < n { w } else { tw },
                    p.size * 1.16
                ));
                for m in &p.comments {
                    if self.comment_colors.contains_key(m) && !self.spots.iter().any(|s| s.0 == *m) {
                        self.spots.push((*m, page, x, y));
                    }
                }
            }
            if let Some(h) = p.highlight {
                back.push_str(&format!(
                    "{} {:.2} {:.2} {:.2} {:.2} re f\n",
                    colour_op(h, false),
                    x,
                    y - p.size * 0.25 + p.rise,
                    if k + 1 < n { w } else { tw },
                    p.size * 1.1
                ));
            }
            if p.underline {
                fore.push_str(&format!(
                    "{} 0.6 w {:.2} {:.2} m {:.2} {:.2} l S\n",
                    colour_op(p.color, true),
                    x,
                    y - 2.0,
                    x + tw,
                    y - 2.0
                ));
            }
            if p.strike {
                let sy = y + p.rise + p.size * 0.28;
                fore.push_str(&format!(
                    "{} 0.6 w {:.2} {sy:.2} m {:.2} {sy:.2} l S\n",
                    colour_op(p.color, true),
                    x,
                    x + tw
                ));
            }
            let target = p
                .link
                .clone()
                .map(Target::Uri)
                .or_else(|| p.anchor.clone().map(Target::Dest));
            if let Some(t) = target {
                let (y0, y1) = (y - p.size * 0.25, y + p.size * 0.85);
                match annots.last_mut() {
                    Some(a) if a.4 == t && (a.2 - x).abs() < 3.0 + extra => a.2 = x + tw,
                    _ => annots.push((x, y0, x + tw, y1, t)),
                }
            }
            x += w;
            if p.gap {
                x += extra;
            }
        }
        if let Some((gx, f, size, rise, c, text)) = group.take() {
            s.push_str(&self.text_at(gx, y + rise, &text, f, size, c));
        }
        let pg = &mut self.pages[page];
        pg.content.push_str(&back);
        pg.content.push_str(&s);
        pg.content.push_str(&fore);
        pg.content.push_str("0 0 0 rg 0 0 0 RG\n");
        pg.annots.extend(annots);
    }
}

fn paint(w: &Writer) -> Painter {
    let doc = w.doc;
    let mut pt_ = Painter {
        fonts: FontUse::default(),
        mfonts: MathUse::default(),
        pages: w
            .pages
            .iter()
            .map(|p| {
                let s = &doc.sections[p.sec];
                Drawn {
                    w: s.w(),
                    h: s.h(),
                    ..Default::default()
                }
            })
            .collect(),
        dests: Vec::new(),
        comment_colors: doc
            .comments
            .iter()
            .filter(|c| !c.resolved)
            .map(|c| (c.number, c.color))
            .collect(),
        spots: Vec::new(),
    };
    let normal = w.normal();
    // The document's footer line (an instructor report's fingerprint), centred on every page.
    if let Some(f) = &doc.footer {
        for pg in pt_.pages.iter_mut() {
            let fw = Font::roman(normal.family);
            let x = ((pg.w - width(f, fw, FOOTER_SIZE)) / 2.0).max(36.0);
            pg.content.push_str(&format!(
                "BT 0 0 0 rg /F{} {FOOTER_SIZE} Tf {x:.2} {FOOTER_Y:.2} Td {} Tj ET\n",
                fw.idx(),
                pt_.fonts.encode(f, fw)
            ));
        }
    }
    // Headers and footers first (read first by assistive technology and text extraction), with the page number in the section's format.
    let total = w.pages.len().to_string();
    for (k, page) in w.pages.iter().enumerate() {
        let s = &doc.sections[page.sec];
        let (hdr, ftr) = s.header_footer(page.first_of_section, page.number.is_multiple_of(2));
        let num = format_number(page.number, s.number_format);
        let (ml, mr) = s.margins(page.number as usize);
        let (left, right) = (pt(ml), s.w() - pt(mr));
        let f = Font::roman(normal.family);
        let size = normal.size;
        for (hf, y) in [(hdr, s.h() - HF_EDGE - size * 0.8), (ftr, HF_EDGE + size * 0.25)] {
            for (slot, which) in [(&hf.left, 0), (&hf.center, 1), (&hf.right, 2)] {
                let t = fill_fields(slot, doc, &num, &total);
                if t.is_empty() {
                    continue;
                }
                let tw = width(&t, f, size);
                let x = match which {
                    0 => left,
                    1 => (left + right - tw) / 2.0,
                    _ => right - tw,
                };
                let c = pt_.text_at(x, y, &t, f, size, normal.color);
                pt_.pages[k].content.push_str(&c);
            }
        }
    }
    // Line numbers, counted in reading order.
    let mut line_no: u64 = 0;
    let mut last: Option<(usize, usize)> = None; // (page, section)
    for p in &w.placements {
        let it = &w.items[p.item];
        let page = &w.pages[p.page];
        let s = &doc.sections[p.sec];
        let ph = s.h();
        let (ml, _) = s.margins(page.number as usize);
        let x0 = pt(ml) + p.col as f64 * (s.col_w() + pt(s.gap));
        let top = ph - p.top;
        if let (true, Some((size, base))) = (s.line_numbers, it.numbered) {
            let restart = match (s.line_restart, last) {
                (_, None) => true,
                (LineNumberRestart::Page, Some((pg, _))) => pg != p.page,
                (LineNumberRestart::Section, Some((_, sec))) => sec != p.sec,
                (LineNumberRestart::Continuous, _) => false,
            };
            if restart {
                line_no = 0;
            }
            line_no += 1;
            last = Some((p.page, p.sec));
            let t = line_no.to_string();
            let f = Font::roman(normal.family);
            let sz = (size * 0.8).min(10.0);
            let tw = width(&t, f, sz);
            let c = pt_.text_at(x0 - 9.0 - tw, top - base, &t, f, sz, [0x55, 0x55, 0x55]);
            pt_.pages[p.page].content.push_str(&c);
        }
        for d in &it.draws {
            match d {
                Draw::Line {
                    pieces,
                    x,
                    base,
                    extra,
                } => pt_.line(p.page, pieces, x0 + x, top - base, *extra),
                Draw::Rule {
                    x0: a,
                    x1: b,
                    dy,
                    w: lw,
                    color,
                    top: only_top,
                } => {
                    let first_row = it.table.is_some_and(|t| t.2);
                    if *only_top && !(p.at_top || first_row) {
                        continue;
                    }
                    let y = top - dy;
                    pt_.pages[p.page].content.push_str(&format!(
                        "{} {lw} w {:.2} {y:.2} m {:.2} {y:.2} l S 0 0 0 RG\n",
                        colour_op(*color, true),
                        x0 + a,
                        x0 + b
                    ));
                }
                Draw::VRule {
                    x,
                    dy0,
                    dy1,
                    w: lw,
                    color,
                } => {
                    pt_.pages[p.page].content.push_str(&format!(
                        "{} {lw} w {:.2} {:.2} m {:.2} {:.2} l S 0 0 0 RG\n",
                        colour_op(*color, true),
                        x0 + x,
                        top - dy0,
                        x0 + x,
                        top - dy1
                    ));
                }
                Draw::Rect {
                    x,
                    dy,
                    w: rw,
                    h,
                    color,
                } => {
                    pt_.pages[p.page].content.push_str(&format!(
                        "{} {:.2} {:.2} {rw:.2} {h:.2} re f 0 0 0 rg\n",
                        colour_op(*color, false),
                        x0 + x,
                        top - dy - h
                    ));
                }
                Draw::Image { n, x, w: iw, h } => {
                    let y = top - h;
                    pt_.pages[p.page].content.push_str(&format!(
                        "q {iw:.2} 0 0 {h:.2} {:.2} {y:.2} cm /Im{n} Do Q\n",
                        x0 + x
                    ));
                }
                Draw::Anchor(a) => pt_.dests.push((a.clone(), p.page, top + 2.0)),
                Draw::Math { b, x, base, k } => {
                    let c = pt_.math_at(x0 + x, top - base, b, *k);
                    pt_.pages[p.page].content.push_str(&c);
                }
            }
        }
    }
    // Notes at the foot of each page, under a short rule.
    for (k, page) in w.pages.iter().enumerate() {
        if page.notes.is_empty() {
            continue;
        }
        let s = &doc.sections[page.sec];
        let (ml, _) = s.margins(page.number as usize);
        let left = pt(ml);
        let bottom = pt(s.bottom);
        let total: f64 = page.notes.iter().map(|l| NOTE_LEAD + l.gap).sum();
        let mut y = bottom - 2.0 + total - NOTE_LEAD;
        let rule_y = y + NOTE_SEP + NOTE_SIZE * 0.4;
        pt_.pages[k].content.push_str(&format!(
            "0.5 w {left:.2} {rule_y:.2} m {:.2} {rule_y:.2} l S\n",
            left + 144.0
        ));
        for (i, l) in page.notes.iter().enumerate() {
            if i > 0 {
                y -= NOTE_LEAD + l.gap;
            }
            pt_.line(k, &l.pieces, left + l.x, y, 0.0);
        }
    }
    pt_
}

/// Where one page of the laid-out paper begins (ADR-0055, live pagination in the editor).
#[derive(Debug, Clone, PartialEq)]
pub struct PageStart {
    /// The page's place in the PDF (0 = the first sheet).
    pub index: u32,
    /// Its number as printed ("3", "iv").
    pub number: String,
    /// The passage it begins in (segment id), when known.
    pub segment: Option<String>,
    /// How far into that passage's text the page begins (0 = at its start, 0.5 = half way),
    /// counted in printed characters.
    pub at: f32,
    /// The page begins after that passage (with something that is not a passage).
    pub after: bool,
    /// Columns in the page's section.
    pub columns: u8,
}

/// For a paragraph's line items: the passage and how far into its printed text each line
/// starts (the list marker is not counted).
fn line_origins(items: &[Item], seg: Option<&str>) -> Vec<Option<(String, f32)>> {
    let Some(seg) = seg else {
        return vec![None; items.len()];
    };
    let chars: Vec<usize> = items
        .iter()
        .map(|it| {
            it.draws
                .iter()
                .rev()
                .find_map(|d| match d {
                    Draw::Line { pieces, .. } => Some(pieces.iter().map(|p| p.text.chars().count()).sum()),
                    _ => None,
                })
                .unwrap_or(0)
        })
        .collect();
    let total: usize = chars.iter().sum::<usize>().max(1);
    let mut before = 0usize;
    chars
        .iter()
        .map(|n| {
            let at = before as f32 / total as f32;
            before += n;
            Some((seg.to_string(), at))
        })
        .collect()
}

/// Lay the paper out and return where each page begins (the editor's live pagination).
/// Every line of text as laid out, in order (for tests of line breaking).
#[cfg(test)]
pub(crate) fn laid_out_lines(doc: &Doc, assets: &Assets) -> Vec<String> {
    let mut w = Writer::new(doc, assets);
    w.run();
    w.items
        .iter()
        .flat_map(|i| i.draws.iter())
        .filter_map(|d| match d {
            Draw::Line { pieces, .. } => Some(pieces.iter().map(|p| p.text.as_str()).collect::<String>()),
            _ => None,
        })
        .collect()
}

pub fn page_starts(doc: &Doc, assets: &Assets) -> Vec<PageStart> {
    let mut w = Writer::new(doc, assets);
    w.run();
    w.page_starts()
}

/// Lay the paper out and return the page (as printed) of every anchored place: segment ids of
/// headings, figures, tables and passages, and bookmark names.
pub fn page_map(doc: &Doc, assets: &Assets) -> HashMap<String, String> {
    let mut w = Writer::new(doc, assets);
    w.run();
    w.anchors()
}

pub fn write(doc: &Doc, assets: &Assets) -> Vec<u8> {
    let mut w = Writer::new(doc, assets);
    w.run();
    let mut painted = paint(&w);
    if !painted.comment_colors.is_empty() {
        balloons(&mut painted, doc);
    }
    assemble(&w, painted, &doc.title)
}

/// Width of the comment margin added to the right of every page (ADR-0066).
pub(crate) const PANE: f64 = 210.0;
const BALLOON_SIZE: f64 = 8.5;
const BALLOON_LEAD: f64 = 10.5;
const BALLOON_PAD: f64 = 6.0;
const BALLOON_GAP: f64 = 6.0;
/// Longest balloon, in lines (a longer comment ends with "…"; the DOCX keeps every word).
const BALLOON_MAX_LINES: usize = 24;
const INK: [u8; 3] = [0x22, 0x22, 0x22];

/// Words wrapped to `max` points in `f` at `size` (a word longer than a line is cut).
fn wrap(text: &str, f: Font, size: f64, max: f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&cand, f, size) <= max {
                line = cand;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // The word alone; cut it while it is wider than a line.
            let mut rest = word.to_string();
            while width(&rest, f, size) > max && rest.chars().count() > 1 {
                let mut head = String::new();
                for ch in rest.chars() {
                    let mut next = head.clone();
                    next.push(ch);
                    if width(&next, f, size) > max && !head.is_empty() {
                        break;
                    }
                    head = next;
                }
                rest = rest[head.len()..].to_string();
                out.push(head);
            }
            line = rest;
        }
        out.push(line);
    }
    out
}

/// A balloon's line: text, bold, indent.
type BalloonLine = (String, bool, f64);

/// A balloon's lines.
fn balloon_lines(c: &crate::model::CommentNote, inner: f64) -> Vec<BalloonLine> {
    let bold = Font {
        family: FontFamily::Arial,
        bold: true,
        italic: false,
    };
    let roman = Font::roman(FontFamily::Arial);
    let mut out = Vec::new();
    let head = match &c.kind {
        Some(k) => format!("Comment [{}] {} \u{b7} {k}", c.number, c.author),
        None => format!("Comment [{}] {}", c.number, c.author),
    };
    for l in wrap(&head, bold, BALLOON_SIZE, inner) {
        out.push((l, true, 0.0));
    }
    for l in wrap(&c.text, roman, BALLOON_SIZE, inner) {
        out.push((l, false, 0.0));
    }
    for r in &c.replies {
        for l in wrap(
            &format!("Reply \u{2014} {}:", r.author),
            bold,
            BALLOON_SIZE,
            inner - 8.0,
        ) {
            out.push((l, true, 8.0));
        }
        for l in wrap(&r.text, roman, BALLOON_SIZE, inner - 8.0) {
            out.push((l, false, 8.0));
        }
    }
    if out.len() > BALLOON_MAX_LINES {
        out.truncate(BALLOON_MAX_LINES);
        if let Some(last) = out.last_mut() {
            last.0.push('\u{2026}');
        }
    }
    out
}

/// Draw each open comment as a balloon in a margin added to the right of its page, beside the
/// line its words begin on, stacked without overlapping (pushed down, then up from the foot, as
/// Word does), joined to its words by a thin line in its colour.
fn balloons(pt_: &mut Painter, doc: &Doc) {
    let by_number: HashMap<u32, &crate::model::CommentNote> =
        doc.comments.iter().map(|c| (c.number, c)).collect();
    let inner = PANE - 24.0 - 2.0 * BALLOON_PAD;
    let spots = std::mem::take(&mut pt_.spots);
    for k in 0..pt_.pages.len() {
        let mut content = String::new();
        let (edge, ph) = (pt_.pages[k].w, pt_.pages[k].h);
        let pg = &mut content;
        // The margin's own ground and its rule.
        pg.push_str(&format!(
            "{} {edge:.2} 0 {PANE:.2} {ph:.2} re f {} 0.5 w {edge:.2} 0 m {edge:.2} {ph:.2} l S 0 0 0 rg 0 0 0 RG\n",
            colour_op([0xF7, 0xF5, 0xF0], false),
            colour_op([0xD8, 0xD3, 0xC8], true),
        ));
        let mut here: Vec<(u32, f64, f64)> = spots
            .iter()
            .filter(|s| s.1 == k)
            .map(|s| (s.0, s.2, s.3))
            .collect();
        here.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        // Place: tops wanted at each anchor line, pushed down so none overlap.
        // n, x, anchor y, top, lines
        let mut boxes: Vec<(u32, f64, f64, f64, Vec<BalloonLine>)> = Vec::new();
        let mut floor = ph - 24.0;
        for (n, x, y) in here {
            let Some(c) = by_number.get(&n) else { continue };
            let lines = balloon_lines(c, inner);
            let h = lines.len() as f64 * BALLOON_LEAD + 2.0 * BALLOON_PAD;
            let top = (y + BALLOON_SIZE + 2.0).min(floor);
            floor = top - h - BALLOON_GAP;
            boxes.push((n, x, y, top, lines));
        }
        // Too low: push up from the foot.
        let mut limit = 24.0;
        for b in boxes.iter_mut().rev() {
            let h = b.4.len() as f64 * BALLOON_LEAD + 2.0 * BALLOON_PAD;
            if b.3 - h < limit {
                b.3 = limit + h;
            }
            limit = b.3 + BALLOON_GAP;
        }
        let bx = edge + 12.0;
        let bw = PANE - 24.0;
        for (n, x, y, top, lines) in boxes {
            let Some(c) = by_number.get(&n) else { continue };
            let h = lines.len() as f64 * BALLOON_LEAD + 2.0 * BALLOON_PAD;
            // The connector: from the words, along the line to the page's edge, to the balloon.
            pg.push_str(&format!(
                "{} 0.6 w [2 1.5] 0 d {:.2} {:.2} m {:.2} {:.2} l {bx:.2} {:.2} l S [] 0 d\n",
                colour_op(c.color, true),
                x,
                y - 2.0,
                edge - 4.0,
                y - 2.0,
                top - 8.0
            ));
            pg.push_str(&format!(
                "{} {} 0.9 w {bx:.2} {:.2} {bw:.2} {h:.2} re B 0 0 0 rg 0 0 0 RG\n",
                colour_op(tint(c.color, 0.16), false),
                colour_op(c.color, true),
                top - h
            ));
            let mut ly = top - BALLOON_PAD - BALLOON_SIZE;
            for (text, bold, indent) in &lines {
                let f = Font {
                    family: FontFamily::Arial,
                    bold: *bold,
                    italic: false,
                };
                if !text.is_empty() {
                    let s = format!(
                        "BT {} /F{} {BALLOON_SIZE} Tf {:.2} {ly:.2} Td {} Tj ET\n",
                        colour_op(INK, false),
                        f.idx(),
                        bx + BALLOON_PAD + indent,
                        pt_.fonts.encode(text, f)
                    );
                    pg.push_str(&s);
                }
                ly -= BALLOON_LEAD;
            }
        }
        let p = &mut pt_.pages[k];
        p.w += PANE;
        p.content.push_str(&content);
    }
}

/// An image XObject from samples decoded in the extractor child: grey or RGB, alpha as a mask.
fn image_object(p: &Picture) -> (Image, u32, u32) {
    let (w, h) = (p.width(), p.height());
    let pl = img::planes(p);
    let cs = if pl.colors == 1 {
        "/DeviceGray"
    } else {
        "/DeviceRGB"
    };
    let dict = format!(
        "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {cs} /BitsPerComponent 8 /Filter /FlateDecode"
    );
    (
        Image {
            dict,
            data: deflate_bytes(&pl.color),
            smask: pl.alpha.map(|a| (w, h, deflate_bytes(&a))),
        },
        w,
        h,
    )
}

/// A literal PDF string (for the document title and link addresses): ASCII as it is,
/// anything else as UTF-16BE with a byte-order mark.
fn pdf_text_string(text: &str) -> String {
    if text.chars().all(|c| (' '..='~').contains(&c)) {
        let mut s = String::from("(");
        for c in text.chars() {
            if matches!(c, '(' | ')' | '\\') {
                s.push('\\');
            }
            s.push(c);
        }
        s.push(')');
        return s;
    }
    let mut s = String::from("<FEFF");
    for u in text.encode_utf16() {
        s.push_str(&format!("{u:04X}"));
    }
    s.push('>');
    s
}

/// A URI string: 7-bit ASCII, with anything else percent-encoded.
fn uri_string(href: &str) -> String {
    let mut ascii = String::new();
    for b in href.bytes() {
        if (0x21..0x7F).contains(&b) {
            ascii.push(b as char);
        } else {
            ascii.push_str(&format!("%{b:02X}"));
        }
    }
    pdf_text_string(&ascii)
}

fn subset_tag(face: &Face, chars: &[char]) -> String {
    // FNV-1a over the face and its characters: the same paper gives the same tag.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in face
        .name
        .bytes()
        .chain(chars.iter().flat_map(|c| (*c as u32).to_be_bytes()))
    {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (0..6)
        .map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char)
        .collect()
}

fn to_unicode(chars: &[char]) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    for (k, chunk) in chars.chunks(100).enumerate() {
        s.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (i, c) in chunk.iter().enumerate() {
            let cid = k * 100 + i + 1;
            let mut u = String::new();
            for unit in c.encode_utf16(&mut [0; 2]) {
                u.push_str(&format!("{unit:04X}"));
            }
            s.push_str(&format!("<{cid:04X}> <{u}>\n"));
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

/// A ToUnicode map whose codes (from 1) may each stand for several characters.
fn to_unicode_strings(strings: &[String]) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    for (k, chunk) in strings.chunks(100).enumerate() {
        s.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (i, text) in chunk.iter().enumerate() {
            let cid = k * 100 + i + 1;
            let mut u = String::new();
            for unit in text.encode_utf16() {
                u.push_str(&format!("{unit:04X}"));
            }
            if u.is_empty() {
                u.push_str("0020");
            }
            s.push_str(&format!("<{cid:04X}> <{u}>\n"));
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

/// The objects of a PDF, numbered from 1.
#[derive(Default)]
struct Objs(Vec<Vec<u8>>);

impl Objs {
    fn add(&mut self, o: Vec<u8>) -> usize {
        self.0.push(o);
        self.0.len()
    }
    fn reserve(&mut self) -> usize {
        self.add(Vec::new())
    }
    fn set(&mut self, id: usize, o: Vec<u8>) {
        self.0[id - 1] = o;
    }
    fn stream(&mut self, dict: &str, data: &[u8]) -> usize {
        let mut o = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        o.extend_from_slice(data);
        o.extend_from_slice(b"\nendstream");
        self.add(o)
    }
}

fn assemble(w: &Writer, painted: Painter, title: &str) -> Vec<u8> {
    let Painter {
        fonts,
        mfonts,
        pages,
        dests,
        ..
    } = painted;
    let mut objs = Objs::default();
    let catalog = objs.reserve();
    let pages_id = objs.reserve();
    let info = objs.add(format!("<< /Title {} /Producer (Folio) >>", pdf_text_string(title)).into_bytes());

    // Fonts: only the faces the paper uses.
    let mut font_refs = String::new();
    for (i, chars) in fonts.order.iter().enumerate() {
        if chars.is_empty() {
            continue;
        }
        let face = &font::faces()[i];
        let gids: Vec<u16> = chars.iter().map(|c| face.glyph(*c)).collect();
        let used: BTreeSet<u16> = gids.iter().copied().collect();
        let name = format!("{}+{}", subset_tag(face, chars), face.name);
        let sub = face.subset(&used);
        let file = objs.stream(
            &format!("/Length1 {} /Filter /FlateDecode", sub.len()),
            &deflate_bytes(&sub),
        );
        let mut map = vec![0u8, 0u8]; // CID 0 → glyph 0
        for g in &gids {
            map.extend_from_slice(&g.to_be_bytes());
        }
        let cid_to_gid = objs.stream("/Filter /FlateDecode", &deflate_bytes(&map));
        let tu = objs.stream(
            "/Filter /FlateDecode",
            &deflate_bytes(to_unicode(chars).as_bytes()),
        );
        let fixed = if face.name.contains("Mono") { 1 } else { 0 };
        let serif = if face.name.contains("Sans") || face.name.contains("Mono") {
            0
        } else {
            2
        };
        let flags = fixed | serif | 32 | if face.italic { 64 } else { 0 };
        let b = face.bbox;
        let desc = objs.add(
            format!(
                "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [{} {} {} {}] \
                 /ItalicAngle {:.1} /Ascent {} /Descent {} /CapHeight {} /StemV {} /FontFile2 {file} 0 R >>",
                face.k(b[0]),
                face.k(b[1]),
                face.k(b[2]),
                face.k(b[3]),
                face.italic_angle,
                face.k(face.ascent),
                face.k(face.descent),
                face.k(face.cap_height),
                if face.bold { 140 } else { 80 },
            )
            .into_bytes(),
        );
        let widths: Vec<String> = gids
            .iter()
            .map(|g| format!("{}", face.advance(*g).round() as i64))
            .collect();
        let cid_font = objs.add(
            format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
                 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                 /FontDescriptor {desc} 0 R /DW 1000 /W [1 [{}]] /CIDToGIDMap {cid_to_gid} 0 R >>",
                widths.join(" ")
            )
            .into_bytes(),
        );
        let type0 = objs.add(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
                 /DescendantFonts [{cid_font} 0 R] /ToUnicode {tu} 0 R >>"
            )
            .into_bytes(),
        );
        font_refs.push_str(&format!("/F{i} {type0} 0 R "));
    }

    // Math and code faces: only those used, each subset to its glyphs.
    for (i, used) in mfonts.order.iter().enumerate() {
        if used.is_empty() {
            continue;
        }
        let face = &font::math_faces()[i];
        let gids: Vec<u16> = used.iter().map(|(g, _)| *g).collect();
        let keep: BTreeSet<u16> = gids.iter().copied().collect();
        let tag_chars: Vec<char> = used.iter().flat_map(|(_, u)| u.chars()).collect();
        let name = format!("{}+{}", subset_tag(face, &tag_chars), face.name);
        let sub = face.subset(&keep);
        let file = objs.stream(
            &format!("/Length1 {} /Filter /FlateDecode", sub.len()),
            &deflate_bytes(&sub),
        );
        let mut map = vec![0u8, 0u8];
        for g in &gids {
            map.extend_from_slice(&g.to_be_bytes());
        }
        let cid_to_gid = objs.stream("/Filter /FlateDecode", &deflate_bytes(&map));
        let strings: Vec<String> = used.iter().map(|(_, u)| u.clone()).collect();
        let tu = objs.stream(
            "/Filter /FlateDecode",
            &deflate_bytes(to_unicode_strings(&strings).as_bytes()),
        );
        let b = face.bbox;
        let desc = objs.add(
            format!(
                "<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [{} {} {} {}] \
                 /ItalicAngle {:.1} /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file} 0 R >>",
                face.k(b[0]),
                face.k(b[1]),
                face.k(b[2]),
                face.k(b[3]),
                face.italic_angle,
                face.k(face.ascent),
                face.k(face.descent),
                face.k(face.cap_height),
            )
            .into_bytes(),
        );
        let widths: Vec<String> = gids
            .iter()
            .map(|g| format!("{}", face.advance(*g).round() as i64))
            .collect();
        let cid_font = objs.add(
            format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
                 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                 /FontDescriptor {desc} 0 R /DW 1000 /W [1 [{}]] /CIDToGIDMap {cid_to_gid} 0 R >>",
                widths.join(" ")
            )
            .into_bytes(),
        );
        let type0 = objs.add(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
                 /DescendantFonts [{cid_font} 0 R] /ToUnicode {tu} 0 R >>"
            )
            .into_bytes(),
        );
        font_refs.push_str(&format!("/M{i} {type0} 0 R "));
    }

    let mut xobjects = String::new();
    for (i, im) in w.images.iter().enumerate() {
        let smask = im.smask.as_ref().map(|(mw, mh, data)| {
            objs.stream(
                &format!(
                    "/Type /XObject /Subtype /Image /Width {mw} /Height {mh} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode"
                ),
                data,
            )
        });
        let dict = match smask {
            Some(m) => format!("{} /SMask {m} 0 R", im.dict),
            None => im.dict.clone(),
        };
        let id = objs.stream(&dict, &im.data);
        xobjects.push_str(&format!("/Im{} {id} 0 R ", i + 1));
    }

    // Page objects are numbered first so destinations can name them.
    let page_ids: Vec<usize> = pages.iter().map(|_| objs.reserve()).collect();
    // Named destinations: the first place each name was drawn.
    let mut seen = HashSet::new();
    let mut names: Vec<(String, usize, f64)> =
        dests.into_iter().filter(|d| seen.insert(d.0.clone())).collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    let known: HashSet<&str> = names.iter().map(|d| d.0.as_str()).collect();
    for (k, p) in pages.iter().enumerate() {
        let content = objs.stream("/Filter /FlateDecode", &deflate_bytes(p.content.as_bytes()));
        let annots: Vec<String> = p
            .annots
            .iter()
            .filter(|a| !matches!(&a.4, Target::Dest(d) if !known.contains(d.as_str())))
            .map(|(x0, y0, x1, y1, t)| {
                let action = match t {
                    Target::Uri(href) => format!("/A << /Type /Action /S /URI /URI {} >>", uri_string(href)),
                    Target::Dest(d) => format!("/Dest {}", pdf_text_string(d)),
                };
                let id = objs.add(
                    format!(
                        "<< /Type /Annot /Subtype /Link /Rect [{x0:.2} {y0:.2} {x1:.2} {y1:.2}] /Border [0 0 0] {action} >>"
                    )
                    .into_bytes(),
                );
                format!("{id} 0 R")
            })
            .collect();
        let annots = if annots.is_empty() {
            String::new()
        } else {
            format!(" /Annots [{}]", annots.join(" "))
        };
        objs.set(
            page_ids[k],
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {content} 0 R \
                 /Resources << /Font << {font_refs}>> /XObject << {xobjects}>> >>{annots} >>",
                p.w, p.h
            )
            .into_bytes(),
        );
    }
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    let dests_obj = if names.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = names
            .iter()
            .map(|(n, page, y)| {
                format!(
                    "{} [{} 0 R /XYZ null {y:.2} null]",
                    pdf_text_string(n),
                    page_ids[*page]
                )
            })
            .collect();
        let id = objs.add(format!("<< /Names [{}] >>", list.join(" ")).into_bytes());
        format!(" /Names << /Dests {id} 0 R >>")
    };
    objs.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R /Lang (en-US){dests_obj} >>").into_bytes(),
    );
    objs.set(
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            kids.len()
        )
        .into_bytes(),
    );

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.0.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.0.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.0.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strings_escape_and_encode() {
        assert_eq!(pdf_text_string("a(b)\\"), "(a\\(b\\)\\\\)");
        assert_eq!(pdf_text_string("Łó"), "<FEFF014100F3>");
        assert_eq!(uri_string("https://x.org/a b"), "(https://x.org/a%20b)");
        let mut f = FontUse::default();
        let roman = Font::roman(FontFamily::Times);
        assert_eq!(f.encode("abca", roman), "<0001000200030001>");
        assert_eq!(
            f.encode("中", roman),
            "<0004>",
            "a character the face lacks still gets a code"
        );
    }
    #[test]
    fn lines_fit_their_width() {
        let r = vec![Run::plain(&"word ".repeat(200))];
        let base = Base::of(
            &crate::model::Para::new(PKind::Body, "normal", vec![])
                .resolve(&Default::default())
                .style,
        );
        for l in lines(words(&r, &base), (400.0, 468.0), (0.0, 0.0), &[], None)
            .iter()
            .skip(1)
        {
            assert!(line_width(&l.pieces) <= 468.0 + 0.01, "{}", line_width(&l.pieces));
        }
    }
    #[test]
    fn transparency_becomes_a_soft_mask_and_opaque_pictures_have_none() {
        let p = Picture::new(2, 1, vec![255, 0, 0, 0, 0, 0, 255, 255]).expect("picture");
        let (im, w, h) = image_object(&p);
        assert_eq!((w, h), (2, 1));
        assert!(im.dict.contains("/DeviceRGB"));
        assert!(im.smask.is_some());
        let p = Picture::new(1, 1, vec![9, 9, 9, 255]).expect("picture");
        let (im, _, _) = image_object(&p);
        assert!(im.dict.contains("/DeviceGray") && im.smask.is_none());
    }
    #[test]
    fn to_unicode_maps_each_code_and_astral_characters() {
        let t = to_unicode(&['A', '\u{1D400}']);
        assert!(t.contains("<0001> <0041>"));
        assert!(t.contains("<0002> <D835DC00>"));
    }
}
