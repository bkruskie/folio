//! PDF written by hand: Letter pages, one-inch margins, double-spaced text with real line
//! breaking, page numbers in the header, tables with rules and images.
//!
//! * **Fonts:** Source Serif 4 (regular, bold, italic, bold italic) embedded as subsetted
//!   `CIDFontType2` fonts with Identity-H encoding and a `ToUnicode` map, so any character the
//!   face has prints, and every character — even one it lacks — can be searched and copied.
//! * **Notes** sit at the foot of the page that refers to them, under a short rule; a note too
//!   long for the space left continues at the foot of the next page.
//! * **Links:** web addresses and DOIs are link annotations (`/URI` actions) over their text.
//! * **Images:** JPEG is embedded as it is (DCTDecode); PNG of every kind (grey, RGB, palette,
//!   with or without alpha or transparency, 1–16 bits, interlaced or not) is decoded and
//!   embedded with Flate, its alpha as a soft mask. Other formats get a labelled placeholder.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use miniz_oxide::deflate::compress_to_vec_zlib;

use std::sync::Arc;

use crate::font::{self, Face};
use crate::img;
use crate::model::{Align, Block, Code, Doc, PKind, Para, Run};
use crate::Assets;

const PAGE_W: f64 = 612.0;
const PAGE_H: f64 = 792.0;
const MARGIN: f64 = 72.0;
const TEXT_W: f64 = PAGE_W - 2.0 * MARGIN;
const SIZE: f64 = 12.0;
const LEAD: f64 = 24.0; // double spacing
const SINGLE: f64 = 14.0;
const TOP: f64 = PAGE_H - MARGIN - SIZE; // first baseline
const BOTTOM: f64 = MARGIN;
/// The header's baseline: half an inch from the top edge, as Word places it.
const HEADER_Y: f64 = PAGE_H - 36.0 - SIZE * 0.8;
const NOTE_SIZE: f64 = 10.0;
const NOTE_LEAD: f64 = 12.0;
/// Space between two notes.
const NOTE_GAP: f64 = 4.0;
/// Space kept between the last line of text and the notes' rule, and below the rule.
const NOTE_SEP: f64 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Font {
    bold: bool,
    italic: bool,
}
const ROMAN: Font = Font {
    bold: false,
    italic: false,
};
impl Font {
    fn idx(self) -> usize {
        (self.bold as usize) | ((self.italic as usize) << 1)
    }
    fn face(self) -> &'static Face {
        font::face(self.bold, self.italic)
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

/// A piece of a line: text in one font and size, possibly raised (a note number) or linked.
#[derive(Clone, Debug)]
struct Piece {
    text: String,
    font: Font,
    size: f64,
    rise: f64,
    underline: bool,
    link: Option<String>,
    /// The note this superscript number refers to.
    note: Option<u32>,
    /// An inline equation, laid out (its width is the piece's width).
    math: Option<Arc<math::MathBox>>,
}

impl Piece {
    fn width(&self) -> f64 {
        match &self.math {
            Some(m) => m.width,
            None => width(&self.text, self.font, self.size),
        }
    }
    fn trimmed_width(&self) -> f64 {
        match &self.math {
            Some(m) => m.width,
            None => width(self.text.trim_end(), self.font, self.size),
        }
    }
}

/// Break runs into lines no wider than the widths given (first line, then the rest), at
/// `size` points. Web addresses may also break after a slash.
fn lines(runs: &[Run], first_w: f64, rest_w: f64, size: f64) -> Vec<Vec<Piece>> {
    // Tokens: words with their trailing space, so spaces stay with the word before them.
    let mut tokens: Vec<Option<Piece>> = Vec::new(); // None = forced line break
    for r in runs {
        if r.line_break {
            tokens.push(None);
            continue;
        }
        let font = Font {
            bold: r.bold,
            italic: r.italic,
        };
        if let Some(n) = r.note {
            // Two note numbers side by side are told apart with a comma ("3,4", not "34").
            let after_note = matches!(tokens.last(), Some(Some(p)) if p.note.is_some());
            tokens.push(Some(Piece {
                text: if after_note {
                    format!(",{n}")
                } else {
                    n.to_string()
                },
                font: ROMAN,
                size: size * 2.0 / 3.0,
                rise: size * 0.4,
                underline: false,
                link: None,
                note: Some(n),
                math: None,
            }));
            continue;
        }
        if let Some(latex) = &r.math {
            // An inline equation is one unbreakable piece; LaTeX the exporter cannot read is
            // printed as its source.
            match math::parse(latex) {
                Ok(eq) => tokens.push(Some(Piece {
                    text: String::new(),
                    font,
                    size,
                    rise: 0.0,
                    underline: false,
                    link: None,
                    note: None,
                    math: Some(Arc::new(math::layout(&eq, false, size, &font::KatexMetrics))),
                })),
                Err(_) => tokens.push(Some(Piece {
                    text: format!("${latex}$"),
                    font,
                    size,
                    rise: 0.0,
                    underline: false,
                    link: None,
                    note: None,
                    math: None,
                })),
            }
            continue;
        }
        let piece = |text: String| Piece {
            text,
            font,
            size,
            rise: 0.0,
            underline: r.underline,
            link: r.link.clone(),
            note: None,
            math: None,
        };
        let mut cur = String::new();
        let mut chars = r.text.chars().peekable();
        while let Some(c) = chars.next() {
            cur.push(c);
            // An address may break after a single slash ("…org/ | data"), never inside "//".
            let slash_break = r.link.is_some()
                && c == '/'
                && !cur.ends_with("//")
                && chars.peek().is_some_and(|n| *n != '/');
            if c == ' ' || slash_break {
                tokens.push(Some(piece(std::mem::take(&mut cur))));
            }
        }
        if !cur.is_empty() {
            tokens.push(Some(piece(cur)));
        }
    }
    let mut out: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut used = 0.0;
    for t in tokens {
        let Some(mut t) = t else {
            out.push(Vec::new());
            used = 0.0;
            continue;
        };
        let limit = if out.len() == 1 { first_w } else { rest_w };
        if used + t.trimmed_width() > limit && used > 0.0 {
            out.push(Vec::new());
            used = 0.0;
        }
        // A single word longer than the line is cut where it must be.
        let limit = if out.len() == 1 { first_w } else { rest_w };
        while t.width() > limit && t.text.chars().count() > 1 && used == 0.0 {
            let mut head = String::new();
            for c in t.text.chars() {
                if width(&format!("{head}{c}"), t.font, t.size) > limit {
                    break;
                }
                head.push(c);
            }
            if head.is_empty() {
                break;
            }
            let rest: String = t.text.chars().skip(head.chars().count()).collect();
            if let Some(l) = out.last_mut() {
                l.push(Piece {
                    text: head,
                    ..t.clone()
                });
            }
            out.push(Vec::new());
            t.text = rest;
        }
        used += t.width();
        if let Some(l) = out.last_mut() {
            l.push(t);
        }
    }
    out
}

fn line_width(l: &[Piece]) -> f64 {
    let w: f64 = l.iter().map(Piece::width).sum();
    w - l.last().map(|t| t.width() - t.trimmed_width()).unwrap_or(0.0)
}

fn deflate(data: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(data, 6)
}

struct Image {
    dict: String,
    data: Vec<u8>,
    /// The alpha channel: a DeviceGray image used as the soft mask.
    smask: Option<(u32, u32, Vec<u8>)>,
}

/// The largest picture decoded for a PDF (pixels), so a hostile file cannot exhaust memory.
const MAX_PIXELS: u64 = 40_000_000;

/// A decoded PNG as 8-bit samples: width, height, colours (1 grey or 3 RGB), the colour
/// samples and the alpha samples, if any.
type Decoded = (u32, u32, u8, Vec<u8>, Option<Vec<u8>>);

fn decode_png(bytes: &[u8]) -> Option<Decoded> {
    let h = img::png_header(bytes)?;
    if h.width as u64 * h.height as u64 > MAX_PIXELS {
        return None;
    }
    let mut dec = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: (MAX_PIXELS * 8) as usize,
        },
    );
    // Palette and low-bit images expand to 8 bits; 16-bit samples keep their high byte.
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let px = (w as usize) * (h as usize);
    let stride = info.line_size;
    let (colors, has_alpha) = match info.color_type {
        png::ColorType::Grayscale => (1, false),
        png::ColorType::GrayscaleAlpha => (1, true),
        png::ColorType::Rgb => (3, false),
        png::ColorType::Rgba => (3, true),
        png::ColorType::Indexed => return None, // expanded by the transformation
    };
    let per = colors + has_alpha as usize;
    let mut color = Vec::with_capacity(px * colors);
    let mut alpha = has_alpha.then(|| Vec::with_capacity(px));
    for row in buf.chunks(stride).take(h as usize) {
        for p in row.chunks(per).take(w as usize) {
            color.extend_from_slice(&p[..colors]);
            if let Some(a) = alpha.as_mut() {
                a.push(p[colors]);
            }
        }
    }
    // A fully opaque alpha channel needs no mask.
    if alpha.as_ref().is_some_and(|a| a.iter().all(|&v| v == 255)) {
        alpha = None;
    }
    Some((w, h, colors as u8, color, alpha))
}

/// An image XObject for JPEG (as it is) or PNG (decoded).
fn image_object(media: &str, bytes: &[u8]) -> Option<(Image, u32, u32)> {
    if media == "image/jpeg" || media == "image/jpg" {
        let j = img::jpeg_info(bytes)?;
        let cs = match j.components {
            1 => "/DeviceGray",
            3 => "/DeviceRGB",
            4 => "/DeviceCMYK",
            _ => return None,
        };
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {cs} /BitsPerComponent 8 /Filter /DCTDecode",
            j.width, j.height
        );
        return Some((
            Image {
                dict,
                data: bytes.to_vec(),
                smask: None,
            },
            j.width,
            j.height,
        ));
    }
    if media == "image/png" {
        let (w, h, colors, color, alpha) = decode_png(bytes)?;
        let cs = if colors == 1 { "/DeviceGray" } else { "/DeviceRGB" };
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {cs} /BitsPerComponent 8 /Filter /FlateDecode"
        );
        return Some((
            Image {
                dict,
                data: deflate(&color),
                smask: alpha.map(|a| (w, h, deflate(&a))),
            },
            w,
            h,
        ));
    }
    None
}

/// Character codes per face: each character the paper uses gets its own CID (from 1), in the
/// order first used, so the ToUnicode map is exact even for characters the face lacks.
#[derive(Default)]
struct FontUse {
    cids: [BTreeMap<char, u16>; 4],
    order: [Vec<char>; 4],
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

const CODE_SIZE: f64 = 10.0;
const CODE_LEAD: f64 = 12.0;
/// KaTeX Typewriter's advance (every character the same width), in em.
const MONO_ADVANCE: f64 = 0.525;

struct NoteLine {
    pieces: Vec<Piece>,
    x: f64,
    /// Space above this line (between notes).
    gap: f64,
}

#[derive(Default)]
struct Page {
    content: String,
    /// Link rectangles: x0, y0, x1, y1, address.
    annots: Vec<(f64, f64, f64, f64, String)>,
    notes: Vec<NoteLine>,
    /// Whether anything of the paper has been placed on this page.
    body: bool,
}

impl Page {
    fn notes_h(&self) -> f64 {
        self.notes.iter().map(|l| NOTE_LEAD + l.gap).sum()
    }
}

struct Writer<'a> {
    doc: &'a Doc,
    assets: &'a Assets,
    pages: Vec<Page>,
    images: Vec<Image>,
    fonts: FontUse,
    mfonts: MathUse,
    y: f64,
    /// Note lines that did not fit at the foot of their page.
    carry: Vec<NoteLine>,
    placed: HashSet<u32>,
}

fn notes_in(l: &[Piece]) -> impl Iterator<Item = u32> + '_ {
    l.iter().filter_map(|p| p.note)
}

impl Writer<'_> {
    fn text_at(&mut self, x: f64, y: f64, text: &str, f: Font, size: f64) -> String {
        if text.is_empty() {
            return String::new();
        }
        format!(
            "BT /F{} {size} Tf {x:.2} {y:.2} Td {} Tj ET\n",
            f.idx(),
            self.fonts.encode(text, f)
        )
    }

    fn page(&mut self) -> &mut Page {
        if self.pages.is_empty() {
            self.new_page();
        }
        self.pages.last_mut().expect("page")
    }

    /// Draw the current page's notes at its foot.
    fn finish_page(&mut self) {
        let Some(page) = self.pages.last_mut() else {
            return;
        };
        if page.notes.is_empty() {
            return;
        }
        let notes = std::mem::take(&mut page.notes);
        let total: f64 = notes.iter().map(|l| NOTE_LEAD + l.gap).sum();
        let mut y = BOTTOM - 2.0 + total - NOTE_LEAD;
        let rule_y = y + NOTE_SEP + NOTE_SIZE * 0.4;
        self.page().content.push_str(&format!(
            "0.5 w {MARGIN:.2} {rule_y:.2} m {:.2} {rule_y:.2} l S\n",
            MARGIN + 144.0
        ));
        for (i, l) in notes.iter().enumerate() {
            if i > 0 {
                y -= NOTE_LEAD + l.gap;
            }
            self.draw_line(&l.pieces, l.x, y);
        }
    }

    fn new_page(&mut self) {
        self.finish_page();
        let n = self.pages.len() + 1;
        self.pages.push(Page::default());
        self.y = TOP;
        // Header: page number flush right; APA running head flush left, MLA surname before the number.
        let show_number = n > 1 || !self.doc.title_page || self.doc.number_title_page;
        let num = if show_number { n.to_string() } else { String::new() };
        let right = |t: &str| PAGE_W - MARGIN - width(t, ROMAN, SIZE);
        let c = match (self.doc.header.clone(), self.doc.style) {
            (Some(h), cite::CitationStyle::Mla9) => {
                let t = format!("{h} {num}");
                self.text_at(right(&t), HEADER_Y, &t, ROMAN, SIZE)
            }
            (Some(h), _) => {
                let mut c = self.text_at(MARGIN, HEADER_Y, &h, ROMAN, SIZE);
                c.push_str(&self.text_at(right(&num), HEADER_Y, &num, ROMAN, SIZE));
                c
            }
            (None, _) => self.text_at(right(&num), HEADER_Y, &num, ROMAN, SIZE),
        };
        self.page().content.push_str(&c);
        // Notes carried over from the page before come first, in at most the lower half of
        // the page so the text goes on above them.
        let carry = std::mem::take(&mut self.carry);
        self.add_notes(carry, (TOP + BOTTOM) / 2.0);
    }

    /// The lowest baseline text may use, given the notes already at the foot of the page and
    /// `extra` more.
    fn limit(&self, extra: f64) -> f64 {
        let h = self.pages.last().map(Page::notes_h).unwrap_or(0.0) + extra;
        if h == 0.0 {
            BOTTOM - SIZE * 0.3
        } else {
            BOTTOM + h + 2.0 * NOTE_SEP
        }
    }

    /// Lay out notes for the foot of the page.
    fn note_lines(&mut self, ids: &[u32]) -> Vec<NoteLine> {
        let mut out = Vec::new();
        for &id in ids {
            if !self.placed.insert(id) {
                continue;
            }
            let Some(note) = self.doc.notes.get(id as usize - 1) else {
                continue;
            };
            let mut runs = vec![
                Run {
                    note: Some(id),
                    ..Default::default()
                },
                Run::plain(" "),
            ];
            runs.extend(note.iter().cloned());
            for (i, mut l) in lines(&runs, TEXT_W - 36.0, TEXT_W, NOTE_SIZE)
                .into_iter()
                .enumerate()
            {
                // The number in the note is not a reference to place again.
                for p in &mut l {
                    p.note = None;
                }
                out.push(NoteLine {
                    pieces: l,
                    x: if i == 0 { MARGIN + 36.0 } else { MARGIN },
                    gap: if i == 0 { NOTE_GAP } else { 0.0 },
                });
            }
        }
        out
    }

    /// Put note lines at the foot of the current page, above a text line at baseline `y`;
    /// what does not fit waits for the next page.
    fn add_notes(&mut self, lines: Vec<NoteLine>, y: f64) {
        let mut rest = lines.into_iter();
        for mut l in rest.by_ref() {
            let page = self.page();
            if page.notes.is_empty() {
                l.gap = 0.0;
            }
            let h = page.notes_h() + NOTE_LEAD + l.gap;
            // At least one line goes on every page, so a long note always moves forward.
            if !page.notes.is_empty() && BOTTOM + h + 2.0 * NOTE_SEP > y {
                l.gap = NOTE_GAP;
                self.carry.push(l);
                break;
            }
            page.notes.push(l);
        }
        self.carry.extend(rest);
    }

    /// Make room for something `h` points tall at the current position, together with the
    /// notes it refers to; start a new page when it does not fit.
    fn reserve(&mut self, h: f64, notes: &[u32]) {
        let lines = self.note_lines(notes);
        let extra: f64 = lines.iter().map(|l| NOTE_LEAD + l.gap).sum();
        let body = self.page().body;
        // When the notes do not all fit, the line still stays on this page if it and the first
        // lines of its notes do (the rest of a long note continues on the next page, as Word
        // does); otherwise it moves on. On a page with nothing else yet, what fits is placed
        // and the rest carried.
        let first: f64 = lines.iter().take(2).map(|l| NOTE_LEAD + l.gap).sum();
        if body && self.y - h < self.limit(extra) && self.y - h < self.limit(first) {
            self.new_page();
        }
        self.page().body = true;
        let y = self.y - h;
        self.add_notes(lines, y);
    }

    fn ensure(&mut self, h: f64) {
        if self.y - h < self.limit(0.0) && self.page().body {
            self.new_page();
        }
        self.page().body = true;
    }

    fn draw_line(&mut self, pieces: &[Piece], x0: f64, y: f64) {
        let mut x = x0;
        let mut s = String::new();
        let mut annots: Vec<(f64, f64, f64, f64, String)> = Vec::new();
        // Neighbouring pieces in the same font, size and height are shown as one string (the
        // advances are the font's own, so the positions are the same).
        let mut group: Option<(f64, Font, f64, f64, String)> = None;
        for p in pieces {
            if let Some(m) = &p.math {
                if let Some((gx, f, size, rise, text)) = group.take() {
                    s.push_str(&self.text_at(gx, y + rise, &text, f, size));
                }
                s.push_str(&self.math_at(x, y, m, 1.0));
                x += m.width;
                continue;
            }
            let same = group
                .as_ref()
                .is_some_and(|g| g.1 == p.font && g.2 == p.size && g.3 == p.rise);
            if !same {
                if let Some((gx, f, size, rise, text)) = group.take() {
                    s.push_str(&self.text_at(gx, y + rise, &text, f, size));
                }
                group = Some((x, p.font, p.size, p.rise, String::new()));
            }
            if let Some(g) = group.as_mut() {
                g.4.push_str(&p.text);
            }
            let w = p.width();
            let tw = p.trimmed_width();
            if p.underline {
                s.push_str(&format!(
                    "0.6 w {:.2} {:.2} m {:.2} {:.2} l S\n",
                    x,
                    y - 2.0,
                    x + tw,
                    y - 2.0
                ));
            }
            if let Some(href) = &p.link {
                let (y0, y1) = (y - p.size * 0.25, y + p.size * 0.85);
                match annots.last_mut() {
                    Some(a) if a.4 == *href && (a.2 - x).abs() < 3.0 => a.2 = x + tw,
                    _ => annots.push((x, y0, x + tw, y1, href.clone())),
                }
            }
            x += w;
        }
        if let Some((gx, f, size, rise, text)) = group.take() {
            s.push_str(&self.text_at(gx, y + rise, &text, f, size));
        }
        let page = self.page();
        page.content.push_str(&s);
        page.annots.extend(annots);
    }

    fn para(&mut self, p: &Para, lead: f64) {
        let left = MARGIN + p.indent as f64 * 36.0;
        let (first_x, rest_x) = match &p.kind {
            PKind::Body => (left + 36.0, left),
            PKind::Reference => (left, left + 36.0),
            PKind::ListItem(_) => (left - 18.0, left),
            _ => (left, left),
        };
        // A list item's first line starts at the text, after its hanging marker.
        let first_text_x = if let PKind::ListItem(_) = p.kind {
            rest_x
        } else {
            first_x
        };
        let lines = lines(
            &p.runs,
            MARGIN + TEXT_W - first_text_x,
            MARGIN + TEXT_W - rest_x,
            SIZE,
        );
        if p.runs.is_empty() {
            self.ensure(lead);
            self.y -= lead;
            return;
        }
        // Headings stay with the line after them.
        if matches!(p.kind, PKind::Heading(_) | PKind::RefHeading) {
            self.ensure(lead * 2.0);
        }
        for (i, l) in lines.iter().enumerate() {
            let notes: Vec<u32> = notes_in(l).collect();
            self.reserve(0.0, &notes);
            let mut x = if i == 0 { first_x } else { rest_x };
            if let PKind::ListItem(m) = &p.kind {
                if i == 0 {
                    // The marker hangs in the half inch before the text.
                    let y = self.y;
                    let t = self.text_at(first_x, y, &m.marker, ROMAN, SIZE);
                    self.page().content.push_str(&t);
                    x = rest_x;
                }
            }
            if p.align == Align::Center {
                x = MARGIN + (TEXT_W - line_width(l)) / 2.0;
            }
            let y = self.y;
            self.draw_line(l, x, y);
            self.y -= lead;
        }
    }

    fn table(&mut self, t: &crate::model::Table) {
        let cols = t.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let cw = TEXT_W / cols as f64;
        self.ensure(SINGLE * 2.0);
        let rule = |w: &mut Self, width: f64| {
            let y = w.y + SIZE;
            w.page().content.push_str(&format!(
                "{width} w {MARGIN:.2} {y:.2} m {:.2} {y:.2} l S\n",
                MARGIN + TEXT_W
            ));
        };
        rule(self, 1.0);
        for (ri, row) in t.rows.iter().enumerate() {
            let head = t.header.get(ri).copied().unwrap_or(false);
            let cells: Vec<Vec<Vec<Piece>>> = (0..cols)
                .map(|k| {
                    let runs: Vec<Run> = row
                        .get(k)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|r| Run {
                            bold: r.bold || head,
                            ..r
                        })
                        .collect();
                    lines(&runs, cw - 8.0, cw - 8.0, SIZE)
                })
                .collect();
            let n = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let notes: Vec<u32> = cells.iter().flatten().flat_map(|l| notes_in(l)).collect();
            let before = self.pages.len();
            self.reserve((n - 1) as f64 * SINGLE, &notes);
            if self.pages.len() != before {
                rule(self, 1.0);
            }
            let top = self.y;
            for (k, c) in cells.iter().enumerate() {
                let mut y = top;
                for l in c {
                    self.draw_line(l, MARGIN + k as f64 * cw + 4.0, y);
                    y -= SINGLE;
                }
            }
            self.y = top - n as f64 * SINGLE - 4.0;
            rule(self, if head || ri + 1 == t.rows.len() { 1.0 } else { 0.4 });
        }
        self.y -= LEAD - SINGLE;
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
                    let f = &font::math_faces()[i];
                    let gid = f.lookup(*ch).unwrap_or(0);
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

    /// A display equation, centred, its number at the right margin.
    fn equation(&mut self, latex: &str, number: Option<&str>) {
        let Ok(eq) = math::parse(latex) else {
            let p = Para {
                kind: PKind::Front,
                align: Align::Center,
                indent: 0,
                runs: vec![Run::plain(&format!("[equation not converted: {latex}]"))],
            };
            self.para(&p, LEAD);
            return;
        };
        let b = math::layout(&eq, true, SIZE, &font::KatexMetrics);
        let num_w = number.map(|n| width(n, ROMAN, SIZE) + 18.0).unwrap_or(0.0);
        let room = TEXT_W - 2.0 * num_w;
        let k = if b.width > room && b.width > 0.0 {
            (room / b.width).max(0.4)
        } else {
            1.0
        };
        let above = (b.height * k - SIZE * 0.75).max(0.0);
        let below = (b.depth * k - SIZE * 0.25).max(0.0);
        self.ensure(LEAD + above + below);
        let y = self.y - above;
        let x = MARGIN + (TEXT_W - b.width * k) / 2.0;
        let mut c = self.math_at(x, y, &b, k);
        if let Some(n) = number {
            c.push_str(&self.text_at(MARGIN + TEXT_W - width(n, ROMAN, SIZE), y, n, ROMAN, SIZE));
        }
        self.page().content.push_str(&c);
        self.y = y - below - LEAD;
    }

    /// A code listing: label and caption, then the code in KaTeX Typewriter, 10 pt, single
    /// spaced, long lines wrapped by character, optional line numbers in a gutter.
    fn code(&mut self, c: &Code) {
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
            let p = Para {
                kind: PKind::Caption,
                align: Align::Left,
                indent: 0,
                runs,
            };
            self.ensure(LEAD * 2.0 + CODE_LEAD * 2.0);
            self.para(&p, LEAD);
        }
        let lines = crate::mathcode::code_lines(&c.code);
        let cell = MONO_ADVANCE * CODE_SIZE;
        let digits = lines.len().to_string().len();
        let gutter = if c.line_numbers {
            (digits as f64 + 2.0) * cell
        } else {
            0.0
        };
        let x0 = MARGIN + 18.0 + gutter;
        let per_line = (((MARGIN + TEXT_W - x0) / cell).floor() as usize).max(8);
        let tw = font::math_face(math::Face::Typewriter);
        let ti = math::Face::ALL
            .iter()
            .position(|f| *f == math::Face::Typewriter)
            .unwrap_or(0);
        // The text above sits on a double-spaced baseline; the code starts a single line lower.
        self.y += LEAD - CODE_LEAD - (LEAD - SIZE) / 2.0;
        for (n, line) in lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let pieces: Vec<&[char]> = if chars.is_empty() {
                vec![&chars[..]]
            } else {
                chars.chunks(per_line).collect()
            };
            for (k, piece) in pieces.into_iter().enumerate() {
                self.ensure(CODE_LEAD);
                let y = self.y;
                let mut s = String::new();
                if c.line_numbers && k == 0 {
                    let num = format!("{:>digits$}", n + 1);
                    s.push_str(&self.mono_at(MARGIN + 18.0, y, &num.chars().collect::<Vec<_>>(), tw, ti));
                }
                s.push_str(&self.mono_at(x0, y, piece, tw, ti));
                self.page().content.push_str(&s);
                self.y -= CODE_LEAD;
            }
        }
        self.y -= LEAD - CODE_LEAD;
    }

    /// Monospaced text at fixed cells: KaTeX Typewriter where it has the character, Source
    /// Serif in the same cell where it does not.
    fn mono_at(&mut self, x: f64, y: f64, chars: &[char], tw: &Face, ti: usize) -> String {
        let cell = MONO_ADVANCE * CODE_SIZE;
        let mut s = String::new();
        let mut run = String::new();
        let mut run_x = x;
        let flush = |s: &mut String, run: &mut String, run_x: f64, me: &mut Self| {
            if run.is_empty() {
                return;
            }
            let mut hex = String::new();
            for ch in run.chars() {
                let g = tw.lookup(ch).unwrap_or(0);
                let cid = me.mfonts.encode(ti, g, &ch.to_string());
                hex.push_str(&format!("{cid:04X}"));
            }
            s.push_str(&format!(
                "BT /M{ti} {CODE_SIZE} Tf {run_x:.2} {y:.2} Td <{hex}> Tj ET\n"
            ));
            run.clear();
        };
        for (i, ch) in chars.iter().enumerate() {
            let cx = x + i as f64 * cell;
            if *ch == ' ' || tw.lookup(*ch).is_some() {
                if run.is_empty() {
                    run_x = cx;
                }
                run.push(*ch);
            } else {
                flush(&mut s, &mut run, run_x, self);
                let t = ch.to_string();
                let w = width(&t, ROMAN, CODE_SIZE);
                s.push_str(&self.text_at(cx + (cell - w).max(0.0) / 2.0, y, &t, ROMAN, CODE_SIZE));
            }
        }
        flush(&mut s, &mut run, run_x, self);
        s
    }

    fn image(&mut self, asset_id: &str, alt: &str) {
        let obj = self
            .assets
            .get(asset_id)
            .and_then(|a| image_object(&a.media_type, &a.bytes));
        match obj {
            Some((im, pw, ph)) => {
                let (w, h) = img::fit_points(pw, ph, TEXT_W, PAGE_H - 2.0 * MARGIN - LEAD);
                self.ensure(h);
                let n = self.images.len() + 1;
                self.images.push(im);
                let x = MARGIN + (TEXT_W - w) / 2.0;
                let y = self.y + SIZE - h;
                self.page()
                    .content
                    .push_str(&format!("q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im{n} Do Q\n"));
                self.y -= h + (LEAD - SIZE);
            }
            None => {
                let label = if self.assets.contains_key(asset_id) {
                    format!("[Image: {alt} (this picture could not be placed in the PDF; see the Word or web export)]")
                } else {
                    format!("[Image not available: {alt}]")
                };
                let p = Para {
                    kind: PKind::Front,
                    align: Align::Center,
                    indent: 0,
                    runs: vec![Run::plain(&label)],
                };
                self.para(&p, LEAD);
            }
        }
    }
}

pub fn write(doc: &Doc, assets: &Assets) -> Vec<u8> {
    let mut w = Writer {
        doc,
        assets,
        pages: Vec::new(),
        images: Vec::new(),
        fonts: FontUse::default(),
        mfonts: MathUse::default(),
        y: TOP,
        carry: Vec::new(),
        placed: HashSet::new(),
    };
    w.new_page();
    for b in &doc.blocks {
        match b {
            Block::PageBreak => {
                if w.page().body {
                    w.new_page();
                }
            }
            Block::P(p) => w.para(p, LEAD),
            Block::Table(t) => w.table(t),
            Block::Image { asset_id, alt } => w.image(asset_id, alt),
            Block::Equation { latex, number } => w.equation(latex, number.as_deref()),
            Block::Code(c) => w.code(c),
        }
    }
    // Notes whose reference was never placed (none in practice) and notes still waiting go on
    // pages of their own rather than being lost.
    let rest: Vec<u32> = (1..=doc.notes.len() as u32)
        .filter(|n| !w.placed.contains(n))
        .collect();
    let lines = w.note_lines(&rest);
    w.carry.extend(lines);
    while !w.carry.is_empty() {
        w.new_page();
    }
    w.finish_page();
    assemble(&w, &doc.title)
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

fn assemble(w: &Writer, title: &str) -> Vec<u8> {
    let mut objs = Objs::default();
    let catalog = objs.reserve();
    let pages_id = objs.reserve();
    let info = objs.add(format!("<< /Title {} /Producer (Folio) >>", pdf_text_string(title)).into_bytes());

    // Fonts: only the faces the paper uses.
    let mut font_refs = String::new();
    for (i, chars) in w.fonts.order.iter().enumerate() {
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
            &deflate(&sub),
        );
        let mut map = vec![0u8, 0u8]; // CID 0 → glyph 0
        for g in &gids {
            map.extend_from_slice(&g.to_be_bytes());
        }
        let cid_to_gid = objs.stream("/Filter /FlateDecode", &deflate(&map));
        let tu = objs.stream("/Filter /FlateDecode", &deflate(to_unicode(chars).as_bytes()));
        let flags = 2 | 32 | if face.italic { 64 } else { 0 };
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
    for (i, used) in w.mfonts.order.iter().enumerate() {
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
            &deflate(&sub),
        );
        let mut map = vec![0u8, 0u8];
        for g in &gids {
            map.extend_from_slice(&g.to_be_bytes());
        }
        let cid_to_gid = objs.stream("/Filter /FlateDecode", &deflate(&map));
        let strings: Vec<String> = used.iter().map(|(_, u)| u.clone()).collect();
        let tu = objs.stream(
            "/Filter /FlateDecode",
            &deflate(to_unicode_strings(&strings).as_bytes()),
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

    let mut kids = Vec::new();
    for p in &w.pages {
        let content = objs.stream("/Filter /FlateDecode", &deflate(p.content.as_bytes()));
        let annots: Vec<String> = p
            .annots
            .iter()
            .map(|(x0, y0, x1, y1, href)| {
                let id = objs.add(
                    format!(
                        "<< /Type /Annot /Subtype /Link /Rect [{x0:.2} {y0:.2} {x1:.2} {y1:.2}] /Border [0 0 0] \
                         /A << /Type /Action /S /URI /URI {} >> >>",
                        uri_string(href)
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
        let page = objs.add(
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents {content} 0 R \
                 /Resources << /Font << {font_refs}>> /XObject << {xobjects}>> >>{annots} >>"
            )
            .into_bytes(),
        );
        kids.push(format!("{page} 0 R"));
    }
    objs.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R /Lang (en-US) >>").into_bytes(),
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
        assert_eq!(f.encode("abca", ROMAN), "<0001000200030001>");
        assert_eq!(
            f.encode("中", ROMAN),
            "<0004>",
            "a character the face lacks still gets a code"
        );
    }
    #[test]
    fn lines_fit_their_width() {
        let r = vec![Run::plain(&"word ".repeat(200))];
        for l in lines(&r, 400.0, 468.0, SIZE).iter().skip(1) {
            assert!(line_width(l) <= 468.0 + 0.01, "{}", line_width(l));
        }
    }
    #[test]
    fn palette_transparency_becomes_a_soft_mask() {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, 2, 1);
            e.set_color(png::ColorType::Indexed);
            e.set_depth(png::BitDepth::Eight);
            e.set_palette(vec![255, 0, 0, 0, 0, 255]);
            e.set_trns(vec![0]); // entry 0 fully transparent
            let mut w = e.write_header().expect("header");
            w.write_image_data(&[0, 1]).expect("data");
        }
        let (w, h, colors, color, alpha) = decode_png(&out).expect("decodes");
        assert_eq!((w, h, colors), (2, 1, 3));
        assert_eq!(color, vec![255, 0, 0, 0, 0, 255]);
        assert_eq!(alpha, Some(vec![0, 255]));
        let (im, _, _) = image_object("image/png", &out).expect("image");
        assert!(im.smask.is_some());
    }
    #[test]
    fn to_unicode_maps_each_code_and_astral_characters() {
        let t = to_unicode(&['A', '\u{1D400}']);
        assert!(t.contains("<0001> <0041>"));
        assert!(t.contains("<0002> <D835DC00>"));
    }
}
