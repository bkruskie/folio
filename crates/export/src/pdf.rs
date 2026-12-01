//! PDF written by hand: Letter pages, one-inch margins, the standard Times fonts (no embedding,
//! WinAnsi encoding), double-spaced text with real line breaking, page numbers in the header,
//! tables with rules, JPEG images (DCTDecode) and plain PNG images (Flate with PNG predictors,
//! no decoding needed). Notes are printed on a "Notes" page at the end, after the references.

use crate::img;
use crate::model::{Align, Block, Doc, PKind, Para, Run};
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

/// Times-Roman advance widths (1/1000 em) for ASCII 32–126, from the standard AFM.
const TIMES: [u16; 95] = [
    250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500, 500, 500, 500,
    500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667, 722, 611, 556, 722, 722, 333,
    389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722, 722, 611, 333, 278, 333, 469,
    500, 333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500, 278, 778, 500, 500, 500, 500, 333, 389,
    278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541,
];

/// Unicode → WinAnsi (cp1252) byte; '?' for anything the standard fonts cannot show.
pub fn win_ansi(c: char) -> u8 {
    match c as u32 {
        0x20..=0x7E => c as u8,
        0xA0..=0xFF => c as u32 as u8,
        0x20AC => 0x80,
        0x2026 => 0x85,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201C => 0x93,
        0x201D => 0x94,
        0x2022 => 0x95,
        0x2013 => 0x96,
        0x2014 => 0x97,
        0x2122 => 0x99,
        0x0152 => 0x8C,
        0x0153 => 0x9C,
        0x0160 => 0x8A,
        0x0161 => 0x9A,
        0x017D => 0x8E,
        0x017E => 0x9E,
        0x0178 => 0x9F,
        0x09 => b' ',
        _ => b'?',
    }
}

fn byte_width(b: u8) -> f64 {
    let w = match b {
        32..=126 => TIMES[(b - 32) as usize],
        0x85 | 0x97 => 1000,
        0x91 | 0x92 => 333,
        0x93 | 0x94 => 444,
        0x95 => 350,
        0x96 => 500,
        _ => 556,
    };
    w as f64
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Font {
    bold: bool,
    italic: bool,
}
impl Font {
    fn name(self) -> &'static str {
        match (self.bold, self.italic) {
            (false, false) => "F1",
            (true, false) => "F2",
            (false, true) => "F3",
            (true, true) => "F4",
        }
    }
}

fn width(text: &str, f: Font, size: f64) -> f64 {
    // Bold faces run a little wider; this errs on the side of breaking early.
    let k = if f.bold { 1.06 } else { 1.0 };
    text.chars().map(|c| byte_width(win_ansi(c))).sum::<f64>() * size / 1000.0 * k
}

fn pdf_string(text: &str) -> String {
    let mut s = String::from("(");
    for c in text.chars() {
        let b = win_ansi(c);
        match b {
            b'(' | b')' | b'\\' => {
                s.push('\\');
                s.push(b as char);
            }
            32..=126 => s.push(b as char),
            _ => s.push_str(&format!("\\{b:03o}")),
        }
    }
    s.push(')');
    s
}

/// A piece of a line: text in one font, or a superscript note number.
#[derive(Clone)]
struct Piece {
    text: String,
    font: Font,
    sup: bool,
    underline: bool,
}

impl Piece {
    fn width(&self) -> f64 {
        if self.sup {
            width(&self.text, self.font, 8.0)
        } else {
            width(&self.text, self.font, SIZE)
        }
    }
}

/// Break runs into lines no wider than the widths given (first line, then the rest).
fn lines(runs: &[Run], first_w: f64, rest_w: f64) -> Vec<Vec<Piece>> {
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
            tokens.push(Some(Piece {
                text: n.to_string(),
                font: Font {
                    bold: false,
                    italic: false,
                },
                sup: true,
                underline: false,
            }));
            continue;
        }
        let mut cur = String::new();
        for c in r.text.chars() {
            cur.push(c);
            if c == ' ' {
                tokens.push(Some(Piece {
                    text: std::mem::take(&mut cur),
                    font,
                    sup: false,
                    underline: r.underline,
                }));
            }
        }
        if !cur.is_empty() {
            tokens.push(Some(Piece {
                text: cur,
                font,
                sup: false,
                underline: r.underline,
            }));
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
        let w_trim = width(t.text.trim_end(), t.font, if t.sup { 8.0 } else { SIZE });
        if used + w_trim > limit && used > 0.0 {
            out.push(Vec::new());
            used = 0.0;
        }
        // A single word longer than the line is cut where it must be.
        let limit = if out.len() == 1 { first_w } else { rest_w };
        while t.width() > limit && t.text.chars().count() > 1 && used == 0.0 {
            let mut head = String::new();
            for c in t.text.chars() {
                if width(&format!("{head}{c}"), t.font, SIZE) > limit {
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

struct Image {
    dict: String,
    data: Vec<u8>,
}

/// An image XObject, for the kinds a PDF can take as they are.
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
            },
            j.width,
            j.height,
        ));
    }
    if media == "image/png" {
        let h = img::png_header(bytes)?;
        if h.bit_depth != 8 || h.interlace != 0 {
            return None;
        }
        let (idat, plte) = img::png_chunks(bytes)?;
        let (cs, colors) = match h.color_type {
            0 => ("/DeviceGray".to_string(), 1),
            2 => ("/DeviceRGB".to_string(), 3),
            3 => {
                let p = plte?;
                let hex: String = p.iter().map(|b| format!("{b:02X}")).collect();
                (format!("[/Indexed /DeviceRGB {} <{hex}>]", p.len() / 3 - 1), 1)
            }
            // Alpha channels would need decoding; those are shown as a labelled placeholder.
            _ => return None,
        };
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {cs} /BitsPerComponent 8 /Filter /FlateDecode \
             /DecodeParms << /Predictor 15 /Colors {colors} /BitsPerComponent 8 /Columns {} >>",
            h.width, h.height, h.width
        );
        return Some((Image { dict, data: idat }, h.width, h.height));
    }
    None
}

struct Writer<'a> {
    doc: &'a Doc,
    assets: &'a Assets,
    pages: Vec<String>,
    images: Vec<Image>,
    y: f64,
}

impl Writer<'_> {
    fn new_page(&mut self) {
        let n = self.pages.len() + 1;
        let mut c = String::new();
        // Header: page number flush right; APA running head flush left, MLA surname before the number.
        let num = n.to_string();
        let hy = PAGE_H - 48.0;
        let f = Font {
            bold: false,
            italic: false,
        };
        match (&self.doc.header, self.doc.style) {
            (Some(h), cite::CitationStyle::Mla9) => {
                let t = format!("{h} {num}");
                c.push_str(&text_at(PAGE_W - MARGIN - width(&t, f, SIZE), hy, &t, f, SIZE));
            }
            (Some(h), _) => {
                c.push_str(&text_at(MARGIN, hy, h, f, SIZE));
                c.push_str(&text_at(
                    PAGE_W - MARGIN - width(&num, f, SIZE),
                    hy,
                    &num,
                    f,
                    SIZE,
                ));
            }
            (None, _) => c.push_str(&text_at(
                PAGE_W - MARGIN - width(&num, f, SIZE),
                hy,
                &num,
                f,
                SIZE,
            )),
        }
        self.pages.push(c);
        self.y = TOP;
    }

    fn cur(&mut self) -> &mut String {
        if self.pages.is_empty() {
            self.new_page();
        }
        self.pages.last_mut().expect("page")
    }

    fn ensure(&mut self, h: f64) {
        if self.y - h < BOTTOM - SIZE * 0.3 {
            self.new_page();
        }
    }

    fn draw_line(&mut self, pieces: &[Piece], x0: f64) {
        let y = self.y;
        let mut x = x0;
        let mut s = String::new();
        for p in pieces {
            let (size, rise) = if p.sup { (8.0, 5.0) } else { (SIZE, 0.0) };
            s.push_str(&text_at(x, y + rise, &p.text, p.font, size));
            let w = p.width();
            if p.underline {
                let tw = width(p.text.trim_end(), p.font, size);
                s.push_str(&format!(
                    "0.6 w {:.2} {:.2} m {:.2} {:.2} l S\n",
                    x,
                    y - 2.0,
                    x + tw,
                    y - 2.0
                ));
            }
            x += w;
        }
        self.cur().push_str(&s);
    }

    fn para(&mut self, p: &Para, lead: f64) {
        let left = MARGIN + p.indent as f64 * 36.0;
        let (first_x, rest_x) = match &p.kind {
            PKind::Body => (left + 36.0, left),
            PKind::Reference => (left, left + 36.0),
            PKind::ListItem(_) => (left, left),
            _ => (left, left),
        };
        let marker_w = if let PKind::ListItem(_) = p.kind {
            18.0
        } else {
            0.0
        };
        let lines = lines(
            &p.runs,
            MARGIN + TEXT_W - first_x - marker_w,
            MARGIN + TEXT_W - rest_x - marker_w,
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
            self.ensure(0.0);
            let mut x = if i == 0 { first_x } else { rest_x };
            if let PKind::ListItem(m) = &p.kind {
                if i == 0 {
                    let f = Font {
                        bold: false,
                        italic: false,
                    };
                    let t = text_at(x - 18.0 + 18.0, self.y, m, f, SIZE);
                    self.cur().push_str(&t);
                }
                x += marker_w;
            }
            if p.align == Align::Center {
                let w: f64 = l.iter().map(Piece::width).sum::<f64>()
                    - l.last()
                        .map(|t| t.width() - width(t.text.trim_end(), t.font, SIZE))
                        .unwrap_or(0.0);
                x = MARGIN + (TEXT_W - w) / 2.0;
            }
            self.draw_line(l, x);
            self.y -= lead;
        }
    }

    fn table(&mut self, t: &crate::model::Table) {
        let cols = t.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let cw = TEXT_W / cols as f64;
        self.ensure(SINGLE * 2.0);
        let rule = |w: &mut Self, width: f64| {
            let y = w.y + SIZE;
            w.cur().push_str(&format!(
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
                    lines(&runs, cw - 8.0, cw - 8.0)
                })
                .collect();
            let n = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            self.ensure(n as f64 * SINGLE);
            let top = self.y;
            for (k, c) in cells.iter().enumerate() {
                self.y = top;
                for l in c {
                    self.draw_line(l, MARGIN + k as f64 * cw + 4.0);
                    self.y -= SINGLE;
                }
            }
            self.y = top - n as f64 * SINGLE - 4.0;
            rule(self, if head || ri + 1 == t.rows.len() { 1.0 } else { 0.4 });
        }
        self.y -= LEAD - SINGLE;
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
                self.cur()
                    .push_str(&format!("q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im{n} Do Q\n"));
                self.y -= h + (LEAD - SIZE);
            }
            None => {
                let label = if self.assets.contains_key(asset_id) {
                    format!("[Image: {alt} (this picture format is not placed in PDF; see the Word or web export)]")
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

fn text_at(x: f64, y: f64, text: &str, f: Font, size: f64) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!(
        "BT /{} {size} Tf {x:.2} {y:.2} Td {} Tj ET\n",
        f.name(),
        pdf_string(text)
    )
}

pub fn write(doc: &Doc, assets: &Assets) -> Vec<u8> {
    let mut w = Writer {
        doc,
        assets,
        pages: Vec::new(),
        images: Vec::new(),
        y: TOP,
    };
    w.new_page();
    let mut fresh = true; // nothing on this page yet
    for b in &doc.blocks {
        match b {
            Block::PageBreak => {
                if !fresh {
                    w.new_page();
                    fresh = true;
                }
                continue;
            }
            Block::P(p) => w.para(p, LEAD),
            Block::Table(t) => w.table(t),
            Block::Image { asset_id, alt } => w.image(asset_id, alt),
        }
        fresh = false;
    }
    if !doc.notes.is_empty() {
        if !fresh {
            w.new_page();
        }
        let h = Para {
            kind: PKind::RefHeading,
            align: Align::Center,
            indent: 0,
            runs: vec![Run {
                text: "Notes".into(),
                bold: true,
                ..Default::default()
            }],
        };
        w.para(&h, LEAD);
        for (i, n) in doc.notes.iter().enumerate() {
            let mut runs = vec![Run::plain(&format!("{}. ", i + 1))];
            runs.extend(n.iter().cloned());
            let p = Para {
                kind: PKind::Body,
                align: Align::Left,
                indent: 0,
                runs,
            };
            w.para(&p, LEAD);
        }
    }
    assemble(&w.pages, &w.images, &doc.title)
}

fn assemble(pages: &[String], images: &[Image], title: &str) -> Vec<u8> {
    // Object numbers: 1 catalog, 2 pages, 3–6 fonts, 7 info, then images, then page/content pairs.
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let n_img = images.len();
    let first_page = 8 + n_img;
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", first_page + 2 * i))
        .collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    for base in ["Times-Roman", "Times-Bold", "Times-Italic", "Times-BoldItalic"] {
        objs.push(
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>")
                .into_bytes(),
        );
    }
    objs.push(format!("<< /Title {} /Producer (Folio) >>", pdf_string(title)).into_bytes());
    for im in images {
        let mut o = format!("<< {} /Length {} >>\nstream\n", im.dict, im.data.len()).into_bytes();
        o.extend_from_slice(&im.data);
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    let xobjects: String = (0..n_img)
        .map(|i| format!("/Im{} {} 0 R ", i + 1, 8 + i))
        .collect();
    for (i, content) in pages.iter().enumerate() {
        let content_id = first_page + 2 * i + 1;
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents {content_id} 0 R \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >> /XObject << {xobjects}>> >> >>"
            )
            .into_bytes(),
        );
        let mut o = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        o.extend_from_slice(content.as_bytes());
        o.extend_from_slice(b"\nendstream");
        objs.push(o);
    }
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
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
        assert_eq!(pdf_string("a(b)\\"), "(a\\(b\\)\\\\)");
        assert_eq!(pdf_string("\u{201C}x\u{2013}"), "(\\223x\\226)");
        assert_eq!(pdf_string("é"), "(\\351)");
    }
    #[test]
    fn lines_fit_their_width() {
        let r = vec![Run::plain(&"word ".repeat(200))];
        for l in lines(&r, 400.0, 468.0).iter().skip(1) {
            let w: f64 = l
                .iter()
                .map(|p| width(p.text.trim_end(), p.font, SIZE))
                .sum::<f64>();
            assert!(w <= 468.0 + 30.0, "{w}");
        }
    }
}
