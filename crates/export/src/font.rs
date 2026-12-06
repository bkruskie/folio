//! The typefaces Folio embeds in PDFs, regular, italic, bold and bold italic, bundled in the
//! binary: Source Serif 4 (SIL Open Font License 1.1, `fonts/OFL-SourceSerif4.md`) and
//! Liberation Serif, Sans and Mono (SIL OFL 1.1, `fonts/OFL-Liberation.md`), which have the
//! metrics of Times New Roman, Arial and Courier New and stand in for them.
//!
//! Just enough TrueType reading to typeset with it — the character map, advance widths and the
//! metrics a PDF font descriptor needs — and a subsetter: the embedded font keeps every glyph
//! number but carries outlines only for the glyphs the paper uses (and the parts of composite
//! glyphs), so a paper embeds tens of kilobytes rather than the whole face.
//!
//! Coverage: Latin (with Latin Extended and Vietnamese), Greek, Cyrillic, general punctuation,
//! arrows and common mathematical signs. Not covered: CJK, Arabic, Hebrew, Indic scripts and
//! other scripts; such characters print as the font's empty box but stay in the PDF's text
//! (each has its own character code with a Unicode mapping), so they can be searched and copied.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use csm::layout::FontFamily;

const REGULAR: &[u8] = include_bytes!("../fonts/SourceSerif4-Regular.ttf");
const ITALIC: &[u8] = include_bytes!("../fonts/SourceSerif4-It.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/SourceSerif4-Bold.ttf");
const BOLD_ITALIC: &[u8] = include_bytes!("../fonts/SourceSerif4-BoldIt.ttf");

/// Liberation faces: (name, bytes) in the order regular, bold, italic, bold italic.
macro_rules! liberation {
    ($fam:literal) => {
        [
            (
                concat!("Liberation", $fam, "-Regular"),
                include_bytes!(concat!("../fonts/Liberation", $fam, "-Regular.ttf")).as_slice(),
            ),
            (
                concat!("Liberation", $fam, "-Bold"),
                include_bytes!(concat!("../fonts/Liberation", $fam, "-Bold.ttf")).as_slice(),
            ),
            (
                concat!("Liberation", $fam, "-Italic"),
                include_bytes!(concat!("../fonts/Liberation", $fam, "-Italic.ttf")).as_slice(),
            ),
            (
                concat!("Liberation", $fam, "-BoldItalic"),
                include_bytes!(concat!("../fonts/Liberation", $fam, "-BoldItalic.ttf")).as_slice(),
            ),
        ]
    };
}
const SERIF: [(&str, &[u8]); 4] = liberation!("Serif");
const SANS: [(&str, &[u8]); 4] = liberation!("Sans");
const MONO: [(&str, &[u8]); 4] = liberation!("Mono");

/// One face, parsed.
pub struct Face {
    pub name: &'static str,
    data: &'static [u8],
    tables: HashMap<[u8; 4], (usize, usize)>,
    cmap: HashMap<u32, u16>,
    advances: Vec<u16>,
    pub units_per_em: u16,
    pub bbox: [i16; 4],
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub italic_angle: f64,
    pub italic: bool,
    pub bold: bool,
    long_loca: bool,
    num_glyphs: u16,
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn i16_at(d: &[u8], o: usize) -> Option<i16> {
    u16_at(d, o).map(|v| v as i16)
}
fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *d.get(o)?,
        *d.get(o + 1)?,
        *d.get(o + 2)?,
        *d.get(o + 3)?,
    ]))
}

impl Face {
    fn parse(name: &'static str, data: &'static [u8], bold: bool, italic: bool) -> Option<Face> {
        let n = u16_at(data, 4)? as usize;
        let mut tables = HashMap::new();
        for i in 0..n {
            let r = 12 + 16 * i;
            let tag: [u8; 4] = data.get(r..r + 4)?.try_into().ok()?;
            let off = u32_at(data, r + 8)? as usize;
            let len = u32_at(data, r + 12)? as usize;
            data.get(off..off + len)?;
            tables.insert(tag, (off, len));
        }
        let t = |tag: &[u8; 4]| tables.get(tag).copied();
        let (head, _) = t(b"head")?;
        let (hhea, _) = t(b"hhea")?;
        let (maxp, _) = t(b"maxp")?;
        let (hmtx, _) = t(b"hmtx")?;
        let units_per_em = u16_at(data, head + 18)?;
        let bbox = [
            i16_at(data, head + 36)?,
            i16_at(data, head + 38)?,
            i16_at(data, head + 40)?,
            i16_at(data, head + 42)?,
        ];
        let long_loca = i16_at(data, head + 50)? == 1;
        let ascent = i16_at(data, hhea + 4)?;
        let descent = i16_at(data, hhea + 6)?;
        let n_hmetrics = u16_at(data, hhea + 34)? as usize;
        let num_glyphs = u16_at(data, maxp + 4)?;
        let mut advances = Vec::with_capacity(num_glyphs as usize);
        let mut last = 0;
        for g in 0..num_glyphs as usize {
            if g < n_hmetrics {
                last = u16_at(data, hmtx + 4 * g)?;
            }
            advances.push(last);
        }
        let cap_height = t(b"OS/2")
            .and_then(|(o, len)| if len >= 90 { i16_at(data, o + 88) } else { None })
            .unwrap_or(ascent);
        let italic_angle = t(b"post")
            .and_then(|(o, _)| u32_at(data, o + 4))
            .map(|v| (v as i32) as f64 / 65536.0)
            .unwrap_or(0.0);
        let cmap = parse_cmap(data, t(b"cmap")?.0)?;
        Some(Face {
            name,
            data,
            tables,
            cmap,
            advances,
            units_per_em,
            bbox,
            ascent,
            descent,
            cap_height,
            italic_angle,
            italic,
            bold,
            long_loca,
            num_glyphs,
        })
    }

    /// The glyph for a character (0, the empty box, when the face has none).
    pub fn glyph(&self, c: char) -> u16 {
        self.cmap.get(&(c as u32)).copied().unwrap_or(0)
    }

    #[cfg(test)]
    pub fn has(&self, c: char) -> bool {
        self.cmap.contains_key(&(c as u32))
    }

    /// Advance width of a glyph in 1/1000 em.
    pub fn advance(&self, gid: u16) -> f64 {
        let a = self.advances.get(gid as usize).copied().unwrap_or(0);
        a as f64 * 1000.0 / self.units_per_em as f64
    }

    /// Scale font units to 1/1000 em.
    pub fn k(&self, v: i16) -> i32 {
        (v as f64 * 1000.0 / self.units_per_em as f64).round() as i32
    }

    fn table(&self, tag: &[u8; 4]) -> Option<&'static [u8]> {
        let (o, l) = self.tables.get(tag).copied()?;
        self.data.get(o..o + l)
    }

    fn glyph_data(&self, gid: u16) -> Option<&'static [u8]> {
        let loca = self.table(b"loca")?;
        let glyf = self.table(b"glyf")?;
        let g = gid as usize;
        let (a, b) = if self.long_loca {
            (u32_at(loca, 4 * g)? as usize, u32_at(loca, 4 * g + 4)? as usize)
        } else {
            (
                u16_at(loca, 2 * g)? as usize * 2,
                u16_at(loca, 2 * g + 2)? as usize * 2,
            )
        };
        if b < a {
            return None;
        }
        glyf.get(a..b)
    }

    /// A glyph's outline in font units (y up): closed contours of points, quadratic curves
    /// flattened. Composite glyphs are assembled from their parts (offsets and a uniform scale);
    /// `depth` guards against a malformed font that refers to itself.
    pub fn outline(&self, gid: u16) -> Vec<Vec<(f64, f64)>> {
        self.outline_at(gid, 0)
    }

    fn outline_at(&self, gid: u16, depth: u8) -> Vec<Vec<(f64, f64)>> {
        let mut out = Vec::new();
        let Some(g) = self.glyph_data(gid) else {
            return out;
        };
        if g.len() < 10 || depth > 4 {
            return out;
        }
        let n = i16_at(g, 0).unwrap_or(0);
        if n < 0 {
            let mut i = 10;
            while let (Some(flags), Some(c)) = (u16_at(g, i), u16_at(g, i + 2)) {
                i += 4;
                let (dx, dy) = if flags & 0x0001 != 0 {
                    let v = (i16_at(g, i).unwrap_or(0), i16_at(g, i + 2).unwrap_or(0));
                    i += 4;
                    v
                } else {
                    let v = (
                        g.get(i).map_or(0, |b| *b as i8) as i16,
                        g.get(i + 1).map_or(0, |b| *b as i8) as i16,
                    );
                    i += 2;
                    v
                };
                let mut k = 1.0;
                if flags & 0x0008 != 0 {
                    k = i16_at(g, i).unwrap_or(16384) as f64 / 16384.0;
                    i += 2;
                } else if flags & 0x0040 != 0 {
                    i += 4;
                } else if flags & 0x0080 != 0 {
                    i += 8;
                }
                // Only offsets given as x/y values (ARGS_ARE_XY_VALUES) are placed.
                let (ox, oy) = if flags & 0x0002 != 0 {
                    (dx as f64, dy as f64)
                } else {
                    (0.0, 0.0)
                };
                for c in self.outline_at(c, depth + 1) {
                    out.push(c.into_iter().map(|(x, y)| (x * k + ox, y * k + oy)).collect());
                }
                if flags & 0x0020 == 0 {
                    break;
                }
            }
            return out;
        }
        let n = n as usize;
        let mut ends = Vec::with_capacity(n);
        for k in 0..n {
            ends.push(u16_at(g, 10 + 2 * k).unwrap_or(0) as usize);
        }
        let count = ends.last().map_or(0, |e| e + 1);
        let ins = u16_at(g, 10 + 2 * n).unwrap_or(0) as usize;
        let mut i = 12 + 2 * n + ins;
        let mut flags = Vec::with_capacity(count);
        while flags.len() < count {
            let Some(&f) = g.get(i) else { return Vec::new() };
            i += 1;
            flags.push(f);
            if f & 0x08 != 0 {
                let r = g.get(i).copied().unwrap_or(0);
                i += 1;
                for _ in 0..r {
                    flags.push(f);
                }
            }
        }
        flags.truncate(count);
        let mut read = |short: u8, same: u8| -> Vec<f64> {
            let mut v = 0i32;
            let mut out = Vec::with_capacity(count);
            for f in &flags {
                if f & short != 0 {
                    let d = g.get(i).copied().unwrap_or(0) as i32;
                    i += 1;
                    v += if f & same != 0 { d } else { -d };
                } else if f & same == 0 {
                    v += i16_at(g, i).unwrap_or(0) as i32;
                    i += 2;
                }
                out.push(v as f64);
            }
            out
        };
        let xs = read(0x02, 0x10);
        let ys = read(0x04, 0x20);
        let mut start = 0;
        for &end in &ends {
            if end < start || end >= count {
                break;
            }
            let pts: Vec<(f64, f64, bool)> =
                (start..=end).map(|k| (xs[k], ys[k], flags[k] & 1 != 0)).collect();
            start = end + 1;
            if pts.len() < 2 {
                continue;
            }
            out.push(flatten_quadratic(&pts));
        }
        out
    }

    /// The glyphs a composite glyph is built from.
    fn components(&self, gid: u16) -> Vec<u16> {
        let mut out = Vec::new();
        let Some(g) = self.glyph_data(gid) else {
            return out;
        };
        if g.len() < 10 || i16_at(g, 0).unwrap_or(0) >= 0 {
            return out;
        }
        let mut i = 10;
        while let (Some(flags), Some(c)) = (u16_at(g, i), u16_at(g, i + 2)) {
            out.push(c);
            i += 4;
            i += if flags & 0x0001 != 0 { 4 } else { 2 };
            if flags & 0x0008 != 0 {
                i += 2;
            } else if flags & 0x0040 != 0 {
                i += 4;
            } else if flags & 0x0080 != 0 {
                i += 8;
            }
            if flags & 0x0020 == 0 {
                break;
            }
        }
        out
    }

    /// A TrueType font with the same glyph numbers whose outlines are only those of `used`
    /// (glyph 0 and composite parts included). Hinting tables are kept if the face has them.
    pub fn subset(&self, used: &BTreeSet<u16>) -> Vec<u8> {
        let mut keep: BTreeSet<u16> = used.clone();
        keep.insert(0);
        let mut stack: Vec<u16> = keep.iter().copied().collect();
        while let Some(g) = stack.pop() {
            for c in self.components(g) {
                if c < self.num_glyphs && keep.insert(c) {
                    stack.push(c);
                }
            }
        }
        let mut glyf = Vec::new();
        let mut loca = Vec::with_capacity((self.num_glyphs as usize + 1) * 4);
        for g in 0..self.num_glyphs {
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            if keep.contains(&g) {
                if let Some(d) = self.glyph_data(g) {
                    glyf.extend_from_slice(d);
                    while glyf.len() % 4 != 0 {
                        glyf.push(0);
                    }
                }
            }
        }
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        let mut head = self.table(b"head").unwrap_or_default().to_vec();
        if head.len() >= 52 {
            head[8..12].copy_from_slice(&[0, 0, 0, 0]); // checkSumAdjustment, set below
            head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long loca
        }
        let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![(*b"glyf", glyf), (*b"head", head), (*b"loca", loca)];
        for tag in [b"hhea", b"hmtx", b"maxp", b"cvt ", b"fpgm", b"prep"] {
            if let Some(t) = self.table(tag) {
                tables.push((*tag, t.to_vec()));
            }
        }
        tables.sort_by_key(|a| a.0);
        build_sfnt(tables)
    }
}

/// A TrueType contour (on- and off-curve points) as a polygon: implied on-curve points between
/// two off-curve ones, each quadratic piece cut into eight lines.
fn flatten_quadratic(pts: &[(f64, f64, bool)]) -> Vec<(f64, f64)> {
    let n = pts.len();
    // Start at an on-curve point (or the midpoint of the first two off-curve points).
    let first = pts.iter().position(|p| p.2);
    let (sx, sy, rot) = match first {
        Some(k) => (pts[k].0, pts[k].1, k),
        None => ((pts[0].0 + pts[1].0) / 2.0, (pts[0].1 + pts[1].1) / 2.0, 0),
    };
    let mut out = vec![(sx, sy)];
    let mut cur = (sx, sy);
    let mut ctrl: Option<(f64, f64)> = None;
    let quad = |out: &mut Vec<(f64, f64)>, a: (f64, f64), c: (f64, f64), b: (f64, f64)| {
        for k in 1..=8 {
            let t = k as f64 / 8.0;
            let u = 1.0 - t;
            out.push((
                u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0,
                u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1,
            ));
        }
    };
    for k in 1..=n {
        let p = pts[(rot + k) % n];
        let at = (p.0, p.1);
        if p.2 {
            match ctrl.take() {
                Some(c) => quad(&mut out, cur, c, at),
                None => out.push(at),
            }
            cur = at;
        } else if let Some(c) = ctrl {
            let mid = ((c.0 + at.0) / 2.0, (c.1 + at.1) / 2.0);
            quad(&mut out, cur, c, mid);
            cur = mid;
            ctrl = Some(at);
        } else {
            ctrl = Some(at);
        }
    }
    if let Some(c) = ctrl {
        quad(&mut out, cur, c, (sx, sy));
    }
    out
}

fn checksum(d: &[u8]) -> u32 {
    let mut s = 0u32;
    for ch in d.chunks(4) {
        let mut b = [0u8; 4];
        b[..ch.len()].copy_from_slice(ch);
        s = s.wrapping_add(u32::from_be_bytes(b));
    }
    s
}

fn build_sfnt(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let n = tables.len() as u16;
    let mut pow = 1u16;
    let mut log = 0u16;
    while pow * 2 <= n {
        pow *= 2;
        log += 1;
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&(pow * 16).to_be_bytes());
    out.extend_from_slice(&log.to_be_bytes());
    out.extend_from_slice(&(n * 16 - pow * 16).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    let mut head_at = None;
    for (tag, data) in &tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        if tag == b"head" {
            head_at = Some(offset);
        }
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    out.extend_from_slice(&body);
    if let Some(h) = head_at {
        let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[h + 8..h + 12].copy_from_slice(&adj.to_be_bytes());
    }
    out
}

/// Unicode → glyph, from the best Unicode subtable (format 12, else format 4).
fn parse_cmap(d: &[u8], cmap: usize) -> Option<HashMap<u32, u16>> {
    let n = u16_at(d, cmap + 2)? as usize;
    let mut f4 = None;
    let mut f12 = None;
    for i in 0..n {
        let r = cmap + 4 + 8 * i;
        let (pid, eid) = (u16_at(d, r)?, u16_at(d, r + 2)?);
        let off = cmap + u32_at(d, r + 4)? as usize;
        let unicode = pid == 0 || (pid == 3 && (eid == 1 || eid == 10));
        if !unicode {
            continue;
        }
        match u16_at(d, off)? {
            12 => f12 = Some(off),
            4 => f4 = Some(off),
            _ => {}
        }
    }
    let mut m = HashMap::new();
    if let Some(o) = f12 {
        let groups = u32_at(d, o + 12)? as usize;
        for g in 0..groups {
            let r = o + 16 + 12 * g;
            let (start, end, gid) = (u32_at(d, r)?, u32_at(d, r + 4)?, u32_at(d, r + 8)?);
            for (k, c) in (start..=end.min(0x10FFFF)).enumerate() {
                m.insert(c, (gid + k as u32) as u16);
            }
        }
        return Some(m);
    }
    let o = f4?;
    let segs = u16_at(d, o + 6)? as usize / 2;
    let ends = o + 14;
    let starts = ends + 2 * segs + 2;
    let deltas = starts + 2 * segs;
    let ranges = deltas + 2 * segs;
    for s in 0..segs {
        let end = u16_at(d, ends + 2 * s)?;
        let start = u16_at(d, starts + 2 * s)?;
        let delta = u16_at(d, deltas + 2 * s)?;
        let ro = u16_at(d, ranges + 2 * s)? as usize;
        if start == 0xFFFF {
            continue;
        }
        for c in start..=end {
            let g = if ro == 0 {
                c.wrapping_add(delta)
            } else {
                let a = ranges + 2 * s + ro + 2 * (c - start) as usize;
                match u16_at(d, a)? {
                    0 => 0,
                    g => g.wrapping_add(delta),
                }
            };
            if g != 0 {
                m.insert(c as u32, g);
            }
        }
    }
    Some(m)
}

// ---- Math and code faces (ADR-0045) -------------------------------------------------------
// The KaTeX fonts (SIL OFL 1.1, `fonts/katex/OFL-KaTeX.md`): Computer Modern shapes, the same
// fonts the editor previews equations with. Typewriter also sets code listings.

macro_rules! katex {
    ($($f:literal),* $(,)?) => { [$( ($f, include_bytes!(concat!("../fonts/katex/KaTeX_", $f, ".ttf")) as &[u8]) ),*] };
}

/// In the order of `math::Face::ALL`.
pub const KATEX: [(&str, &[u8]); 14] = katex!(
    "Main-Regular",
    "Main-Bold",
    "Main-Italic",
    "Math-Italic",
    "Math-BoldItalic",
    "AMS-Regular",
    "Size1-Regular",
    "Size2-Regular",
    "Size3-Regular",
    "Size4-Regular",
    "Caligraphic-Regular",
    "Fraktur-Regular",
    "SansSerif-Regular",
    "Typewriter-Regular",
);

pub fn math_faces() -> &'static [Face; 14] {
    static F: OnceLock<[Face; 14]> = OnceLock::new();
    F.get_or_init(|| {
        KATEX.map(|(n, d)| {
            let name: &'static str = Box::leak(format!("KaTeX_{n}").into_boxed_str());
            let italic = n.contains("Italic");
            Face::parse(name, d, n.contains("Bold"), italic).expect("bundled font parses")
        })
    })
}

pub fn math_face(f: math::Face) -> &'static Face {
    let i = math::Face::ALL.iter().position(|x| *x == f).unwrap_or(0);
    &math_faces()[i]
}

impl Face {
    /// The glyph for a character, if the face has one.
    pub fn lookup(&self, c: char) -> Option<u16> {
        self.cmap.get(&(c as u32)).copied()
    }

    /// A glyph's bottom and top (yMin, yMax) in 1/1000 em; (0, 0) for an empty glyph.
    pub fn extent(&self, gid: u16) -> (f64, f64) {
        match self.glyph_data(gid) {
            Some(g) if g.len() >= 10 => {
                let k = |v: i16| v as f64 * 1000.0 / self.units_per_em as f64;
                (k(i16_at(g, 4).unwrap_or(0)), k(i16_at(g, 8).unwrap_or(0)))
            }
            _ => (0.0, 0.0),
        }
    }
}

/// The math crate's metrics, from the bundled fonts.
pub struct KatexMetrics;

impl math::Metrics for KatexMetrics {
    fn glyph(&self, face: math::Face, c: char) -> Option<math::GlyphInfo> {
        let f = math_face(face);
        let g = f.lookup(c)?;
        let (lo, hi) = f.extent(g);
        Some(math::GlyphInfo {
            advance: f.advance(g) / 1000.0,
            height: (hi / 1000.0).max(0.0),
            depth: (-lo / 1000.0).max(0.0),
        })
    }
}

/// Number of faces: four families, four styles each.
pub const FACES: usize = 16;

/// Index of a face: family × 4 + (bold | italic << 1).
pub fn index(family: FontFamily, bold: bool, italic: bool) -> usize {
    let f = match family {
        FontFamily::Times => 0,
        FontFamily::SourceSerif => 1,
        FontFamily::Arial => 2,
        FontFamily::Courier => 3,
    };
    f * 4 + ((bold as usize) | ((italic as usize) << 1))
}

/// Every face, by [`index`].
pub fn faces() -> &'static [Face; FACES] {
    static F: OnceLock<[Face; FACES]> = OnceLock::new();
    F.get_or_init(|| {
        // The fonts are compiled in; failing to read them is a build defect, caught by tests.
        let p = |n, d, b, i| Face::parse(n, d, b, i).expect("bundled font parses");
        let lib =
            |set: [(&'static str, &'static [u8]); 4], k: usize| p(set[k].0, set[k].1, k & 1 == 1, k & 2 == 2);
        [
            lib(SERIF, 0),
            lib(SERIF, 1),
            lib(SERIF, 2),
            lib(SERIF, 3),
            p("SourceSerif4-Regular", REGULAR, false, false),
            p("SourceSerif4-Bold", BOLD, true, false),
            p("SourceSerif4-It", ITALIC, false, true),
            p("SourceSerif4-BoldIt", BOLD_ITALIC, true, true),
            lib(SANS, 0),
            lib(SANS, 1),
            lib(SANS, 2),
            lib(SANS, 3),
            lib(MONO, 0),
            lib(MONO, 1),
            lib(MONO, 2),
            lib(MONO, 3),
        ]
    })
}

pub fn face(family: FontFamily, bold: bool, italic: bool) -> &'static Face {
    &faces()[index(family, bold, italic)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faces_parse_and_cover_european_scripts() {
        for f in faces() {
            for c in "Łódź naïve Ψ Москва “quoted” — … € é".chars() {
                assert!(f.has(c), "{} lacks {c:?}", f.name);
            }
            assert!(!f.has('中'), "no CJK in {}", f.name);
            if !f.name.contains("Mono") {
                assert!(f.advance(f.glyph('M')) > f.advance(f.glyph('i')), "{}", f.name);
            }
        }
    }
    #[test]
    fn bundled_fonts_are_the_recorded_files() {
        use sha2::{Digest, Sha256};
        // THIRD_PARTY_NOTICES.md records these; a changed font must be recorded there too.
        for (bytes, want) in [
            (
                REGULAR,
                "e5a4ee6a3d87bb9024796be390c6771e2a0eb1883dae25effaf57ca01668e24b",
            ),
            (
                ITALIC,
                "9d2950a8f1da66e21502c35d646a1d2148e79f9ea43fd2158cf02f5232e7f430",
            ),
            (
                BOLD,
                "7cf4f4e1ad74f45058d5bc61716b82560442fbdcd9d3654d2dea96bf6c683d86",
            ),
            (
                BOLD_ITALIC,
                "7b215b37f8873f5579f3f8d2ded3ca7c588e2f435cd996605ebfc5befe2cd5eb",
            ),
        ] {
            assert_eq!(hex::encode(Sha256::digest(bytes)), want);
        }
        let lib: Vec<String> = [SERIF, SANS, MONO]
            .iter()
            .flatten()
            .map(|(n, b)| format!("{}  {n}.ttf", hex::encode(Sha256::digest(b))))
            .collect();
        let notices = include_str!("../THIRD_PARTY_NOTICES.md");
        for l in lib {
            assert!(notices.contains(&l), "recorded: {l}");
        }
    }
    #[test]
    fn math_fonts_are_the_recorded_files_and_cover_math() {
        use sha2::{Digest, Sha256};
        // THIRD_PARTY_NOTICES.md records these.
        let want = [
            "d0332f52868370fd83ae7fa46470f90c8f2eab2fcf12bc4f88080b340c95a830",
            "138ac28d1663b3037e9c5f52371fa5c63d8324f4a38d22cd573e6ea3a3fd0cf8",
            "0d85ae7cc30f23790a7f1a58c4a112fdca8aae769b6ba11429af1d98b1b6cb3a",
            "08ce98e51b04d58945a301e639e02b6998af29fdfd61a7b8afdd07bbfc479d4a",
            "f9377ab0271cda59af24bcffbd46a4d0c8a3572ffafdbb38de2ad5ea7b0d5ee5",
            "68534840bcfdd2bffb6f0e8deb48684dd01e7f04ea2813267577afb906de1d13",
            "95b6d2f1a50173bfedb8c63e1d1c99b10427d0a4df4201cb44513b226951a22b",
            "a6b2099fb555c60e3a0db3a08842ebf1d732c6eb4e4bf44913613bed4fc4e39b",
            "500e04d54f0d51666332c9d2089aa803be22aa878eca539e59fa53c6e522b082",
            "c647367d1dd4e162468717d020e1fc0f1dc5c26ebfdffbe55261713bf88c5877",
            "ed0b74372feefcbb9c0666b2e210da37b7e49fa7fbbf3eeb11db5f693dacfbb7",
            "1e6f9579e90e2cac37f8f60a597c436e075c114385652b7cbeb0dec0421291b3",
            "f36ea897e19f4a2e571d1e900e4e3710e438deb05a842486045ba0a3e616a4ad",
            "f01f3e87d9c6a61c0c081ceb577abd864eb00a612f7ac1620dd6915fad2ef5aa",
        ];
        for ((_, bytes), w) in KATEX.iter().zip(want) {
            assert_eq!(hex::encode(Sha256::digest(bytes)), w);
        }
        let main = math_face(math::Face::Main);
        // ≠, ∉ and the like are built from = and / by the layout (the fonts have no glyph).
        for c in "0123456789+−=/()[]{}<>∞∂∇≤≥∈→ΓΔΣΩ√".chars() {
            assert!(main.lookup(c).is_some(), "Main lacks {c}");
        }
        for c in "xyzαβγθλπω".chars() {
            assert!(
                math_face(math::Face::MathItalic).lookup(c).is_some(),
                "Math-Italic lacks {c}"
            );
        }
        assert!(math_face(math::Face::Size2).lookup('∑').is_some());
        assert!(math_face(math::Face::Size1).lookup('∫').is_some());
        assert!(math_face(math::Face::Ams).lookup('R').is_some(), "blackboard R");
        assert!(math_face(math::Face::Typewriter).lookup('{').is_some());
        // A tall glyph is taller than a short one.
        let f = math_face(math::Face::Size4);
        let (lo, hi) = f.extent(f.lookup('(').expect("paren"));
        assert!(hi - lo > 2000.0, "{lo} {hi}");
    }

    #[test]
    fn subset_keeps_used_outlines_and_drops_the_rest() {
        let f = face(FontFamily::SourceSerif, false, false);
        let used: BTreeSet<u16> = "Łódź".chars().map(|c| f.glyph(c)).collect();
        let sub = f.subset(&used);
        assert!(sub.len() < f.data.len() / 4, "{} vs {}", sub.len(), f.data.len());
        assert_eq!(checksum(&sub), 0xB1B0_AFBA, "whole-font checksum");
        assert_eq!(&sub[..4], &[0, 1, 0, 0], "TrueType outlines");
        // "ó" and "ź" are composites in this face: their parts are kept too.
        let comp: Vec<u16> = used.iter().flat_map(|g| f.components(*g)).collect();
        assert!(!comp.is_empty(), "accented letters are composites");
    }
}
