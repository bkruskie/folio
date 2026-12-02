//! Equations laid out as boxes for the PDF: glyphs at positions and rules (fraction bars,
//! radicals, over- and underlines), the way TeX does it, simplified. The caller supplies the
//! font metrics ([`Metrics`]); the PDF writer uses the KaTeX fonts (Computer Modern shapes,
//! SIL OFL 1.1), so the PDF looks like the editor's preview.
//!
//! The parameters are TeX's (as KaTeX tabulates them for its fonts): axis height, rule
//! thickness, script shifts and sizes, fraction shifts and large-operator spacing. Delimiters
//! and radicals take the first of the five sizes that is tall enough, and beyond the largest
//! the largest is stretched vertically (it stays a vector glyph).

use crate::{Accent, Class, ColAlign, Equation, Node, TableKind, Variant};

/// The fonts an equation is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Face {
    Main,
    MainBold,
    MainItalic,
    MathItalic,
    MathBoldItalic,
    Ams,
    Size1,
    Size2,
    Size3,
    Size4,
    Caligraphic,
    Fraktur,
    SansSerif,
    Typewriter,
}

impl Face {
    pub const ALL: [Face; 14] = [
        Face::Main,
        Face::MainBold,
        Face::MainItalic,
        Face::MathItalic,
        Face::MathBoldItalic,
        Face::Ams,
        Face::Size1,
        Face::Size2,
        Face::Size3,
        Face::Size4,
        Face::Caligraphic,
        Face::Fraktur,
        Face::SansSerif,
        Face::Typewriter,
    ];
}

/// A glyph's metrics in em: advance width, height above and depth below the baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphInfo {
    pub advance: f64,
    pub height: f64,
    pub depth: f64,
}

/// Font metrics, supplied by the caller.
pub trait Metrics {
    /// `None` when the face has no glyph for the character.
    fn glyph(&self, face: Face, c: char) -> Option<GlyphInfo>;
}

/// One thing to draw, in points, relative to the box's origin (left end of its baseline;
/// `y` grows upwards).
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Glyph {
        face: Face,
        /// The character whose glyph is drawn.
        ch: char,
        /// What the glyph means as text (for copying and searching).
        unicode: String,
        x: f64,
        y: f64,
        size: f64,
        /// Horizontal and vertical stretch (1 = none).
        sx: f64,
        sy: f64,
    },
    Rule {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
}

/// A laid-out equation (or part): width, height above and depth below the baseline, in points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MathBox {
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub items: Vec<Item>,
}

impl MathBox {
    fn place(&mut self, other: MathBox, dx: f64, dy: f64) {
        for it in other.items {
            self.items.push(match it {
                Item::Glyph {
                    face,
                    ch,
                    unicode,
                    x,
                    y,
                    size,
                    sx,
                    sy,
                } => Item::Glyph {
                    face,
                    ch,
                    unicode,
                    x: x + dx,
                    y: y + dy,
                    size,
                    sx,
                    sy,
                },
                Item::Rule { x, y, w, h } => Item::Rule {
                    x: x + dx,
                    y: y + dy,
                    w,
                    h,
                },
            });
        }
    }
    /// The text of the glyphs in drawing order (tests, and a fallback for screen readers).
    pub fn text(&self) -> String {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Glyph { unicode, .. } => Some(unicode.as_str()),
                Item::Rule { .. } => None,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum St {
    D,
    T,
    S,
    SS,
}

impl St {
    fn scale(self) -> f64 {
        match self {
            St::D | St::T => 1.0,
            St::S => 0.7,
            St::SS => 0.5,
        }
    }
    fn sup(self) -> St {
        match self {
            St::D | St::T => St::S,
            _ => St::SS,
        }
    }
    fn frac(self) -> St {
        match self {
            St::D => St::T,
            St::T => St::S,
            _ => St::SS,
        }
    }
    fn display(self) -> bool {
        self == St::D
    }
    fn script(self) -> bool {
        self >= St::S
    }
}

// TeX's parameters in em (KaTeX's table for its fonts).
const AXIS: f64 = 0.25;
const RULE: f64 = 0.04;
const X_HEIGHT: f64 = 0.431;
const SUP1: f64 = 0.413;
const SUP2: f64 = 0.363;
const SUP3: f64 = 0.289;
const SUB1: f64 = 0.15;
const SUB2: f64 = 0.247;
const SUP_DROP: f64 = 0.386;
const SUB_DROP: f64 = 0.05;
const NUM1: f64 = 0.677;
const NUM2: f64 = 0.394;
const NUM3: f64 = 0.444;
const DENOM1: f64 = 0.686;
const DENOM2: f64 = 0.345;
const BIG_OP1: f64 = 0.111;
const BIG_OP2: f64 = 0.166;
const BIG_OP3: f64 = 0.2;
const BIG_OP4: f64 = 0.6;
const BIG_OP5: f64 = 0.1;
const NULL_DELIM: f64 = 0.12;

struct Ctx<'a> {
    m: &'a dyn Metrics,
    base: f64,
}

fn is_lower_greek(c: char) -> bool {
    ('\u{3B1}'..='\u{3C9}').contains(&c) || matches!(c, 'ϵ' | 'ϑ' | 'ϕ' | 'ϱ' | 'ϖ' | 'ϰ')
}

impl Ctx<'_> {
    fn em(&self, st: St) -> f64 {
        self.base * st.scale()
    }

    /// The face a character is drawn from in an alphabet, then the faces tried after it.
    fn faces_for(c: char, v: Variant) -> Vec<Face> {
        let letter = c.is_ascii_alphabetic();
        let first = match v {
            Variant::Normal if letter || is_lower_greek(c) => Face::MathItalic,
            Variant::Normal | Variant::Upright => Face::Main,
            Variant::Italic if letter => Face::MainItalic,
            Variant::Italic => Face::Main,
            Variant::Bold => Face::MainBold,
            Variant::BoldItalic if letter || is_lower_greek(c) => Face::MathBoldItalic,
            Variant::BoldItalic => Face::MainBold,
            Variant::DoubleStruck => Face::Ams,
            Variant::Calligraphic if c.is_ascii_uppercase() => Face::Caligraphic,
            Variant::Calligraphic => Face::MathItalic,
            Variant::Fraktur => Face::Fraktur,
            Variant::SansSerif => Face::SansSerif,
            Variant::Monospace => Face::Typewriter,
        };
        let mut v = vec![first];
        for f in [
            Face::Main,
            Face::MathItalic,
            Face::Ams,
            Face::Size1,
            Face::MainItalic,
        ] {
            if !v.contains(&f) {
                v.push(f);
            }
        }
        v
    }

    fn glyph_box(&self, face: Face, ch: char, unicode: String, size: f64, g: GlyphInfo) -> MathBox {
        MathBox {
            width: g.advance * size,
            height: g.height * size,
            depth: g.depth * size,
            items: vec![Item::Glyph {
                face,
                ch,
                unicode,
                x: 0.0,
                y: 0.0,
                size,
                sx: 1.0,
                sy: 1.0,
            }],
        }
    }

    /// One character in an alphabet. A character no face has is drawn as Main's empty glyph,
    /// keeping its text.
    fn char_box(&self, c: char, v: Variant, size: f64) -> MathBox {
        let unicode = crate::styled_unicode(&c.to_string(), v);
        if c == ' ' || c == '\u{A0}' {
            return MathBox {
                width: 0.25 * size,
                ..Default::default()
            };
        }
        for face in Self::faces_for(c, v) {
            if let Some(g) = self.m.glyph(face, c) {
                return self.glyph_box(face, c, unicode, size, g);
            }
        }
        // Relations the fonts have no glyph for are built as TeX builds them: the relation with
        // a slash over it (≠ is = and /), or two glyphs side by side (≔ is : and =). The first
        // glyph carries the meaning for copying; the others copy as nothing.
        let parts: Option<(char, Option<char>, bool)> = match c {
            '≠' => Some(('=', None, true)),
            '∉' => Some(('∈', None, true)),
            '≢' => Some(('≡', None, true)),
            '≉' => Some(('≈', None, true)),
            '⊄' => Some(('⊂', None, true)),
            '⊅' => Some(('⊃', None, true)),
            '≔' => Some((':', Some('='), false)),
            _ => None,
        };
        if let Some((base, next, slash)) = parts {
            if let Some(g) = self.m.glyph(Face::Main, base) {
                let mut b = self.glyph_box(Face::Main, base, unicode, size, g);
                if let Some(n) = next.and_then(|n| self.m.glyph(Face::Main, n).map(|g| (n, g))) {
                    let nb = self.glyph_box(Face::Main, n.0, String::new(), size, n.1);
                    hput(&mut b, nb, 0.0);
                }
                if slash {
                    if let Some(sg) = self.m.glyph(Face::Main, '/') {
                        let sb = self.glyph_box(Face::Main, '/', String::new(), size, sg);
                        let dx = (b.width - sb.width) / 2.0;
                        let (h, d) = (sb.height, sb.depth);
                        b.place(sb, dx, 0.0);
                        b.height = b.height.max(h);
                        b.depth = b.depth.max(d);
                    }
                }
                return b;
            }
        }
        MathBox {
            width: 0.5 * size,
            height: 0.7 * size,
            depth: 0.0,
            items: vec![Item::Glyph {
                face: Face::Main,
                ch: c,
                unicode,
                x: 0.0,
                y: 0.0,
                size,
                sx: 1.0,
                sy: 1.0,
            }],
        }
    }

    fn text_box(&self, text: &str, v: Variant, size: f64) -> MathBox {
        let mut b = MathBox::default();
        for c in text.chars() {
            let g = self.char_box(c, v, size);
            hput(&mut b, g, 0.0);
        }
        b
    }

    /// A delimiter (or radical) at least `need` points tall (height + depth), centred on
    /// the axis when `axis` is set.
    fn delim(&self, d: &str, need: f64, st: St, center_on_axis: bool) -> MathBox {
        let size = self.em(st);
        let Some(c) = d.chars().next() else {
            return MathBox {
                width: NULL_DELIM * size,
                ..Default::default()
            };
        };
        let mut chosen: Option<(Face, GlyphInfo)> = None;
        for face in [Face::Main, Face::Size1, Face::Size2, Face::Size3, Face::Size4] {
            if let Some(g) = self.m.glyph(face, c) {
                chosen = Some((face, g));
                if (g.height + g.depth) * size >= need {
                    break;
                }
            }
        }
        let Some((face, g)) = chosen else {
            return self.char_box(c, Variant::Upright, size);
        };
        let total = (g.height + g.depth) * size;
        let sy = if total < need && total > 0.0 {
            need / total
        } else {
            1.0
        };
        let mut b = self.glyph_box(face, c, c.to_string(), size, g);
        if let Some(Item::Glyph { sy: s, y, .. }) = b.items.first_mut() {
            *s = sy;
            *y = 0.0;
        }
        b.height *= sy;
        b.depth *= sy;
        if center_on_axis {
            let axis = AXIS * size;
            let shift = (b.height - b.depth) / 2.0 - axis;
            shift_box(&mut b, -shift);
        }
        b
    }

    fn node(&self, n: &Node, st: St) -> MathBox {
        let size = self.em(st);
        match n {
            Node::Atom { text, variant, .. } => {
                let mut v = *variant;
                // Multi-letter names (function names, \mathrm{…}) are upright words.
                if v == Variant::Normal && text.chars().count() > 1 && text.chars().all(char::is_alphabetic) {
                    v = Variant::Upright;
                }
                self.text_box(text, v, size)
            }
            Node::Row(items) => self.row(items, st),
            Node::Text(t) => self.text_box(t, Variant::Upright, size),
            Node::Space(em) => MathBox {
                width: em * size,
                ..Default::default()
            },
            Node::BigOp { text, .. } => self.big_op(text, st),
            Node::Frac {
                num,
                den,
                rule,
                style,
            } => {
                let st = match style {
                    Some(true) => St::D,
                    Some(false) if st == St::D => St::T,
                    _ => st,
                };
                self.frac(num, den, *rule, st)
            }
            Node::Sqrt { index, body } => self.sqrt(index.as_deref(), body, st),
            Node::Scripts {
                base,
                sub,
                sup,
                limits,
            } => self.scripts(base, sub.as_deref(), sup.as_deref(), *limits, st),
            Node::Delimited { open, close, body } => {
                let inner = self.node(body, st);
                self.fence(open, close, inner, st)
            }
            Node::BigDelim { text, size: s, .. } => {
                let need = [1.2, 1.8, 2.4, 3.0][(*s as usize).clamp(1, 4) - 1] * size;
                self.delim(text, need, st, true)
            }
            Node::Accent { accent, body } => self.accent(*accent, body, st),
            Node::Table {
                rows,
                align,
                open,
                close,
                kind,
            } => {
                let inner = self.table(rows, align, *kind, st);
                self.fence(open, close, inner, st)
            }
        }
    }

    fn fence(&self, open: &str, close: &str, inner: MathBox, st: St) -> MathBox {
        if open.is_empty() && close.is_empty() {
            return inner;
        }
        let size = self.em(st);
        let axis = AXIS * size;
        // TeX: cover 90% of the body around the axis, at most 0.5 em short.
        let half = (inner.height - axis).max(inner.depth + axis);
        let need = (2.0 * half * 0.901).max(2.0 * half - 0.5 * size);
        let mut b = MathBox::default();
        hput(&mut b, self.delim(open, need, st, true), 0.0);
        hput(&mut b, inner, 0.0);
        hput(&mut b, self.delim(close, need, st, true), 0.0);
        b
    }

    fn big_op(&self, text: &str, st: St) -> MathBox {
        let size = self.em(st);
        let c = text.chars().next().unwrap_or('∑');
        let face = if st.display() { Face::Size2 } else { Face::Size1 };
        let mut b = match self.m.glyph(face, c) {
            Some(g) => self.glyph_box(face, c, c.to_string(), size, g),
            None => self.char_box(c, Variant::Upright, size),
        };
        let shift = (b.height - b.depth) / 2.0 - AXIS * size;
        shift_box(&mut b, -shift);
        b
    }

    fn frac(&self, num: &Node, den: &Node, rule: bool, st: St) -> MathBox {
        let size = self.em(st);
        let n = self.node(num, st.frac());
        let d = self.node(den, st.frac());
        let t = if rule { RULE * size } else { 0.0 };
        let axis = AXIS * size;
        let (mut up, mut down) = if st.display() {
            (NUM1 * size, DENOM1 * size)
        } else if rule {
            (NUM2 * size, DENOM2 * size)
        } else {
            (NUM3 * size, DENOM2 * size)
        };
        if rule {
            let clr = if st.display() { 3.0 * t } else { t };
            let gap = (up - n.depth) - (axis + t / 2.0);
            if gap < clr {
                up += clr - gap;
            }
            let gap = (axis - t / 2.0) - (d.height - down);
            if gap < clr {
                down += clr - gap;
            }
        } else {
            let clr = if st.display() {
                7.0 * RULE * size
            } else {
                3.0 * RULE * size
            };
            let gap = (up - n.depth) - (d.height - down);
            if gap < clr {
                up += (clr - gap) / 2.0;
                down += (clr - gap) / 2.0;
            }
        }
        let pad = NULL_DELIM * size;
        let w = n.width.max(d.width);
        let mut b = MathBox {
            width: w + 2.0 * pad,
            height: up + n.height,
            depth: down + d.depth,
            items: Vec::new(),
        };
        let (nw, dw) = (n.width, d.width);
        b.place(n, pad + (w - nw) / 2.0, up);
        b.place(d, pad + (w - dw) / 2.0, -down);
        if rule {
            b.items.push(Item::Rule {
                x: pad,
                y: axis - t / 2.0,
                w,
                h: t,
            });
        }
        b
    }

    fn sqrt(&self, index: Option<&Node>, body: &Node, st: St) -> MathBox {
        let size = self.em(st);
        let inner = self.node(body, st);
        let t = RULE * size;
        let clr = if st.display() {
            t + X_HEIGHT * size / 4.0
        } else {
            t + t / 4.0
        };
        let need = inner.height + inner.depth + clr + t;
        let mut rad = self.delim("\u{221A}", need, st, false);
        // The radical's top sits a rule's width above the clearance over the body.
        let top = inner.height + clr + t;
        let dy = top - rad.height;
        shift_box(&mut rad, dy);
        let mut b = MathBox::default();
        if let Some(i) = index {
            let ib = self.node(i, St::SS);
            let raise = 0.6 * (rad.height + rad.depth) - rad.depth;
            let iw = ib.width;
            let mut holder = MathBox {
                height: raise + ib.height,
                ..Default::default()
            };
            holder.place(ib, 0.0, raise);
            // The index overlaps the radical's left part.
            b.height = b.height.max(holder.height);
            let shift = (iw - 0.55 * size).max(0.0);
            b.place(holder, 0.0, 0.0);
            b.width = shift;
        }
        let rx = b.width;
        let rw = rad.width;
        let (rh, rd) = (rad.height, rad.depth);
        b.place(rad, rx, 0.0);
        b.items.push(Item::Rule {
            x: rx + rw,
            y: top - t,
            w: inner.width,
            h: t,
        });
        let (iw, ih, id) = (inner.width, inner.height, inner.depth);
        b.place(inner, rx + rw, 0.0);
        b.width = rx + rw + iw;
        b.height = b.height.max(rh).max(top).max(ih);
        b.depth = rd.max(id);
        b
    }

    fn scripts(&self, base: &Node, sub: Option<&Node>, sup: Option<&Node>, limits: bool, st: St) -> MathBox {
        let size = self.em(st);
        let mut b = self.node(base, st);
        let ss = st.sup();
        let sub_b = sub.map(|s| self.node(s, ss));
        let sup_b = sup.map(|s| self.node(s, ss));
        if limits && st.display() {
            // Under and over, centred.
            let w = b
                .width
                .max(sub_b.as_ref().map_or(0.0, |x| x.width))
                .max(sup_b.as_ref().map_or(0.0, |x| x.width));
            let mut out = MathBox {
                width: w,
                height: b.height,
                depth: b.depth,
                items: Vec::new(),
            };
            if let Some(s) = sup_b {
                let gap = (BIG_OP1 * size).max(BIG_OP3 * size - s.depth);
                let y = b.height + gap + s.depth;
                out.height = y + s.height + BIG_OP5 * size;
                let sw = s.width;
                out.place(s, (w - sw) / 2.0, y);
            }
            if let Some(s) = sub_b {
                let gap = (BIG_OP2 * size).max(BIG_OP4 * size - s.height);
                let y = -(b.depth + gap + s.height);
                out.depth = -y + s.depth + BIG_OP5 * size;
                let sw = s.width;
                out.place(s, (w - sw) / 2.0, y);
            }
            let bw = b.width;
            out.place(std::mem::take(&mut b), (w - bw) / 2.0, 0.0);
            return out;
        }
        // At the side. A single character's base uses the script shifts from the baseline;
        // a taller base raises them (TeX's sup_drop and sub_drop).
        let simple = matches!(base, Node::Atom { text, .. } if text.chars().count() == 1);
        let ssize = self.em(ss);
        let mut u = if simple { 0.0 } else { b.height - SUP_DROP * ssize };
        let mut v = if simple { 0.0 } else { b.depth + SUB_DROP * ssize };
        let mut out = MathBox::default();
        let bw = b.width;
        let italic_gap = if matches!(base, Node::BigOp { text, .. } if text.starts_with('∫') || text.starts_with('∮'))
        {
            0.1 * size
        } else {
            0.05 * size
        };
        out.width = bw;
        out.height = b.height;
        out.depth = b.depth;
        out.place(b, 0.0, 0.0);
        let x = bw + if sup_b.is_some() { italic_gap } else { 0.0 };
        match (sub_b, sup_b) {
            (None, Some(s)) => {
                let p = if st.display() { SUP1 } else { SUP2 } * size;
                u = u.max(p).max(s.depth + X_HEIGHT * size / 4.0);
                out.height = out.height.max(u + s.height);
                out.width = out.width.max(x + s.width + 0.05 * size);
                out.place(s, x, u);
            }
            (Some(s), None) => {
                v = v.max(SUB1 * size).max(s.height - 0.8 * X_HEIGHT * size);
                out.depth = out.depth.max(v + s.depth);
                out.width = out.width.max(bw + s.width + 0.05 * size);
                out.place(s, bw, -v);
            }
            (Some(a), Some(p)) => {
                let p0 = if st.display() {
                    SUP1
                } else if st.script() {
                    SUP3
                } else {
                    SUP2
                } * size;
                u = u.max(p0).max(p.depth + X_HEIGHT * size / 4.0);
                v = v.max(SUB2 * size);
                let gap = (u - p.depth) - (a.height - v);
                if gap < 4.0 * RULE * size {
                    v += 4.0 * RULE * size - gap;
                    let psi = 0.8 * X_HEIGHT * size - (u - p.depth);
                    if psi > 0.0 {
                        u += psi;
                        v -= psi;
                    }
                }
                out.height = out.height.max(u + p.height);
                out.depth = out.depth.max(v + a.depth);
                out.width = out
                    .width
                    .max(x + p.width + 0.05 * size)
                    .max(bw + a.width + 0.05 * size);
                out.place(p, x, u);
                out.place(a, bw, -v);
            }
            (None, None) => {}
        }
        out
    }

    fn accent(&self, a: Accent, body: &Node, st: St) -> MathBox {
        let size = self.em(st);
        let inner = self.node(body, st);
        let t = RULE * size;
        let mut b = MathBox::default();
        let (w, h, d) = (inner.width, inner.height, inner.depth);
        b.place(inner, 0.0, 0.0);
        b.width = w;
        b.height = h;
        b.depth = d;
        match a {
            Accent::Bar => {
                // A short bar over the letter (the fonts have no spacing macron).
                let bw = (w * 0.8).max(0.3 * size);
                let y = h.max(X_HEIGHT * size) + 2.0 * t;
                b.items.push(Item::Rule {
                    x: (w - bw) / 2.0,
                    y,
                    w: bw,
                    h: t,
                });
                b.height = b.height.max(y + 2.0 * t);
            }
            Accent::Overline => {
                let y = h + 3.0 * t;
                b.items.push(Item::Rule { x: 0.0, y, w, h: t });
                b.height = y + 2.0 * t;
            }
            Accent::Underline => {
                let y = -(d + 3.0 * t) - t;
                b.items.push(Item::Rule { x: 0.0, y, w, h: t });
                b.depth = -y + t;
            }
            _ => {
                let ch = match a {
                    Accent::Hat | Accent::WideHat => '\u{2C6}',
                    Accent::Tilde | Accent::WideTilde => '\u{2DC}',
                    Accent::Vec => '\u{2192}',
                    Accent::Acute => '\u{2CA}',
                    other => other.spacing().chars().next().unwrap_or('^'),
                };
                let gsize = if a == Accent::Vec { size * 0.7 } else { size };
                let mut g = self.char_box(ch, Variant::Upright, gsize);
                let wide = matches!(a, Accent::WideHat | Accent::WideTilde | Accent::Vec);
                let sx = if wide && g.width > 0.0 && w > g.width * 1.2 {
                    w / g.width
                } else {
                    1.0
                };
                if let Some(Item::Glyph { sx: s, .. }) = g.items.first_mut() {
                    *s = sx;
                }
                let gw = g.width * sx;
                // Accent glyphs are drawn for an x-height letter; raise them over taller ones.
                let dy = if a == Accent::Vec {
                    h + 0.1 * size - g.depth
                } else {
                    (h - X_HEIGHT * size).max(0.0)
                };
                let gh = g.height;
                b.place(g, (w - gw) / 2.0, dy);
                b.height = b.height.max(dy + gh);
            }
        }
        b
    }

    fn table(&self, rows: &[Vec<Node>], align: &[ColAlign], kind: TableKind, st: St) -> MathBox {
        let size = self.em(st);
        let cell_st = if kind == TableKind::Aligned && st.display() {
            St::D
        } else {
            St::T.max(st)
        };
        let cells: Vec<Vec<MathBox>> = rows
            .iter()
            .map(|r| r.iter().map(|c| self.node(c, cell_st)).collect())
            .collect();
        let cols = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0.0f64; cols];
        for r in &cells {
            for (k, c) in r.iter().enumerate() {
                widths[k] = widths[k].max(c.width);
            }
        }
        let gap_after = |k: usize| -> f64 {
            match kind {
                TableKind::Aligned => {
                    if k % 2 == 1 {
                        2.0 * size
                    } else {
                        0.0
                    }
                }
                _ => 1.0 * size,
            }
        };
        let row_gap = if kind == TableKind::Aligned {
            0.25 * size
        } else {
            0.2 * size
        };
        let heights: Vec<(f64, f64)> = cells
            .iter()
            .map(|r| {
                let h = r.iter().map(|c| c.height).fold(0.7 * size, f64::max);
                let d = r.iter().map(|c| c.depth).fold(0.3 * size, f64::max);
                (h, d)
            })
            .collect();
        let total: f64 = heights.iter().map(|(h, d)| h + d).sum::<f64>()
            + row_gap * heights.len().saturating_sub(1) as f64;
        let axis = AXIS * size;
        let top = total / 2.0 + axis;
        let mut b = MathBox {
            width: 0.0,
            height: top,
            depth: total - top,
            items: Vec::new(),
        };
        let pad = if kind == TableKind::Matrix {
            0.2 * size
        } else {
            0.0
        };
        let mut y = top;
        for (ri, r) in cells.into_iter().enumerate() {
            let (h, d) = heights[ri];
            y -= h;
            let mut x = pad;
            for (k, c) in r.into_iter().enumerate() {
                let cw = c.width;
                let dx = match align.get(k).copied().unwrap_or(ColAlign::Center) {
                    ColAlign::Left => 0.0,
                    ColAlign::Center => (widths[k] - cw) / 2.0,
                    ColAlign::Right => widths[k] - cw,
                };
                b.place(c, x + dx, y);
                x += widths[k] + if k + 1 < cols { gap_after(k) } else { 0.0 };
            }
            y -= d + row_gap;
        }
        b.width =
            pad * 2.0 + widths.iter().sum::<f64>() + (0..cols.saturating_sub(1)).map(gap_after).sum::<f64>();
        b
    }

    fn class_of(n: &Node) -> Option<Class> {
        match n {
            Node::Atom { class, .. } => Some(*class),
            Node::BigOp { .. } => Some(Class::Op),
            Node::Scripts { base, .. } => Self::class_of(base),
            Node::BigDelim { class, .. } => Some(*class),
            Node::Space(_) => None,
            _ => Some(Class::Ord),
        }
    }

    fn row(&self, items: &[Node], st: St) -> MathBox {
        // Classes, with binary operators that have nothing to operate on made ordinary.
        let mut classes: Vec<Option<Class>> = items.iter().map(Self::class_of).collect();
        let mut prev: Option<Class> = None;
        for c in classes.iter_mut().flatten() {
            if *c == Class::Bin
                && matches!(
                    prev,
                    None | Some(Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct)
                )
            {
                *c = Class::Ord;
            }
            if matches!(*c, Class::Rel | Class::Close | Class::Punct) && prev == Some(Class::Bin) {
                // handled below: a Bin before these becomes Ord
            }
            prev = Some(*c);
        }
        let idx: Vec<usize> = (0..items.len()).filter(|i| classes[*i].is_some()).collect();
        for w in idx.windows(2) {
            if classes[w[0]] == Some(Class::Bin)
                && matches!(classes[w[1]], Some(Class::Rel | Class::Close | Class::Punct))
            {
                classes[w[0]] = Some(Class::Ord);
            }
        }
        if let Some(&last) = idx.last() {
            if classes[last] == Some(Class::Bin) {
                classes[last] = Some(Class::Ord);
            }
        }
        let size = self.em(st);
        let mut b = MathBox::default();
        let mut prev: Option<Class> = None;
        for (i, n) in items.iter().enumerate() {
            let c = classes[i];
            if let (Some(p), Some(c)) = (prev, c) {
                let mu = spacing(p, c, st.script());
                b.width += mu / 18.0 * size;
            }
            let nb = self.node(n, st);
            hput(&mut b, nb, 0.0);
            if c.is_some() {
                prev = c;
            }
        }
        b
    }
}

/// TeX's spacing between classes, in mu (1/18 em). In script styles only the thin spaces stay.
fn spacing(l: Class, r: Class, script: bool) -> f64 {
    use Class::*;
    let (mu, always) = match (l, r) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) => (3.0, true),
        (Ord, Bin) | (Bin, Ord) | (Bin, Op) | (Bin, Open) | (Close, Bin) => (4.0, false),
        (Ord, Rel) | (Rel, Ord) | (Rel, Op) | (Rel, Open) | (Close, Rel) | (Op, Rel) => (5.0, false),
        (Punct, Ord) | (Punct, Op) | (Punct, Rel) | (Punct, Open) | (Punct, Close) | (Punct, Punct) => {
            (3.0, false)
        }
        _ => (0.0, true),
    };
    if script && !always {
        0.0
    } else {
        mu
    }
}

fn shift_box(b: &mut MathBox, dy: f64) {
    for it in &mut b.items {
        match it {
            Item::Glyph { y, .. } | Item::Rule { y, .. } => *y += dy,
        }
    }
    b.height += dy;
    b.depth -= dy;
}

/// Append `other` to the right of `b`, raised by `dy`.
fn hput(b: &mut MathBox, other: MathBox, dy: f64) {
    let x = b.width;
    b.height = b.height.max(other.height + dy);
    b.depth = b.depth.max(other.depth - dy);
    b.width += other.width;
    b.place(other, x, dy);
}

/// Lay out an equation at `size` points; `display` for a display equation.
pub fn layout(eq: &Equation, display: bool, size: f64, m: &dyn Metrics) -> MathBox {
    let ctx = Ctx { m, base: size };
    let mut b = ctx.node(&eq.root, if display { St::D } else { St::T });
    b.height = b.height.max(0.0);
    b.depth = b.depth.max(0.0);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// Every character is 0.5 em wide, 0.7 high and 0.2 deep; Size faces are taller.
    struct Fake;
    impl Metrics for Fake {
        fn glyph(&self, face: Face, c: char) -> Option<GlyphInfo> {
            if face == Face::Ams && !c.is_ascii_uppercase() {
                return None;
            }
            let k = match face {
                Face::Size1 => 1.2,
                Face::Size2 => 1.8,
                Face::Size3 => 2.4,
                Face::Size4 => 3.0,
                _ => 1.0,
            };
            Some(GlyphInfo {
                advance: 0.5,
                height: 0.7 * k,
                depth: 0.2 * k,
            })
        }
    }

    fn lay(s: &str, d: bool) -> MathBox {
        layout(&parse(s).expect("parses"), d, 10.0, &Fake)
    }

    #[test]
    fn glyphs_are_placed_in_reading_order_with_spacing() {
        let b = lay("a=b", false);
        assert_eq!(b.text(), "a=b");
        // Three 5 pt glyphs and two thick spaces (5 mu each).
        assert!(
            (b.width - (15.0 + 2.0 * 5.0 / 18.0 * 10.0)).abs() < 1e-9,
            "{}",
            b.width
        );
        // A leading minus is a sign, not an operator: no space after it.
        let b = lay("-a", false);
        assert!((b.width - 10.0).abs() < 1e-9);
    }

    #[test]
    fn fractions_stack_above_and_below_the_axis() {
        let b = lay(r"\frac{a}{b}", true);
        let ys: Vec<f64> = b
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Glyph { y, .. } => Some(*y),
                _ => None,
            })
            .collect();
        assert!(ys[0] > 2.5 && ys[1] < 0.0, "{ys:?}");
        assert!(b.items.iter().any(|i| matches!(i, Item::Rule { .. })));
    }

    #[test]
    fn superscripts_rise_and_shrink_and_limits_go_under_in_display() {
        let b = lay("x^2", false);
        match &b.items[1] {
            Item::Glyph { y, size, .. } => {
                assert!(*y > 3.0);
                assert!((*size - 7.0).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
        let b = lay(r"\sum_{i}^{n} i", true);
        let pos: Vec<(String, f64, f64)> = b
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Glyph { unicode, x, y, .. } => Some((unicode.clone(), *x, *y)),
                _ => None,
            })
            .collect();
        let n = pos.iter().find(|p| p.0 == "n").expect("n");
        let i = pos.iter().find(|p| p.0 == "i").expect("i");
        assert!(n.2 > 5.0 && i.2 < -5.0, "{pos:?}");
    }

    #[test]
    fn delimiters_grow_and_radicals_cover_their_body() {
        let small = lay(r"\left( x \right)", false);
        let tall = lay(r"\left( \frac{\frac{a}{b}}{\frac{c}{d}} \right)", true);
        let faces = |b: &MathBox| -> Vec<Face> {
            b.items
                .iter()
                .filter_map(|i| match i {
                    Item::Glyph { face, ch: '(', .. } => Some(*face),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(faces(&small), [Face::Main]);
        assert_ne!(faces(&tall)[0], Face::Main, "a taller size was chosen");
        let r = lay(r"\sqrt{x}", false);
        assert_eq!(r.text(), "√x");
        assert!(
            r.items.iter().any(|i| matches!(i, Item::Rule { .. })),
            "the vinculum"
        );
    }

    #[test]
    fn styled_letters_come_from_their_face_with_their_meaning() {
        let b = lay(r"\mathbb{R}", false);
        match &b.items[0] {
            Item::Glyph {
                face, ch, unicode, ..
            } => {
                assert_eq!(*face, Face::Ams);
                assert_eq!(*ch, 'R');
                assert_eq!(unicode, "ℝ");
            }
            other => panic!("{other:?}"),
        }
        let b = lay(r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}", true);
        assert_eq!(b.text(), "(1234)");
    }
}
