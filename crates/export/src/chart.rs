//! Charts made from a table of the paper (ADR-0075): a `chart` node names its table by passage id,
//! the kind (bar, line, scatter), which column gives the categories or x values and which
//! columns are the series. The numbers are read from the table as it is when the paper is
//! exported, so the chart always shows the table's current data. The editor draws the same chart
//! as SVG (`ui/src/app/paper/chart.ts`) from the same reading and the same layout; both are held
//! to `tests/fixtures/charts.json`.
//!
//! Here the chart is drawn into pixels (three times its layout size) for Word, the PDF and the
//! web page, with the paper's bundled Liberation Sans for its words — no picture library, no
//! system font.

use serde_json::Value;

use crate::font::{self, Face};
use crate::Picture;

/// The layout size in CSS pixels; drawn at [`SCALE`] times this.
pub const WIDTH: f64 = 600.0;
pub const HEIGHT: f64 = 360.0;
pub const SCALE: f64 = 3.0;

/// Series colours in a fixed order (validated for colour-vision deficiencies on white), with a
/// marker shape per series so identity never depends on colour alone.
pub const PALETTE: [&str; 8] = [
    "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647",
];
const INK: &str = "#2b2723";
const SOFT: &str = "#5d564e";
const GRID: &str = "#e4dfd6";
const AXIS: &str = "#8a8379";
const WHITE: &str = "#ffffff";
/// Text size of tick labels, legend and axis titles.
const TEXT: f64 = 11.0;
/// Width the layout assumes for one character (the editor and this file agree on it).
const CHAR_W: f64 = 6.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bar,
    Line,
    Scatter,
    /// One series as shares of a whole (ADR-0077).
    Pie,
    /// Word's "Stacked Column": the series stacked in one upright bar per category.
    StackedColumn,
    /// Word's "Stacked Bar": the same, lying down (categories down the left).
    StackedBar,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bar" => Some(Self::Bar),
            "line" => Some(Self::Line),
            "scatter" => Some(Self::Scatter),
            "pie" => Some(Self::Pie),
            "stackedColumn" => Some(Self::StackedColumn),
            "stackedBar" => Some(Self::StackedBar),
            _ => None,
        }
    }
}

/// What the chart shows, read from the table.
#[derive(Debug, Clone, PartialEq)]
pub struct Data {
    pub kind: Kind,
    /// Category labels (bar, line) or the x column's words (scatter).
    pub categories: Vec<String>,
    /// x values (scatter): `None` where the cell is not a number.
    pub xs: Vec<Option<f64>>,
    pub series: Vec<Series>,
    pub x_label: String,
    pub y_label: String,
    /// Textures on filled marks and dashes on lines, so the chart reads in black and white
    /// (attribute `patterns`, on unless set to false).
    pub patterns: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

/// A number as written in a table cell: `1,234.5`, `1 234,5`, `12%`, `$40`, `−3`. `None` for
/// anything else (an empty cell is a gap in the chart, never a zero).
pub fn number(cell: &str) -> Option<f64> {
    let mut t: String = cell
        .trim()
        .chars()
        .filter(|c| {
            !matches!(
                c,
                ' ' | '\u{A0}' | '\u{2009}' | '\u{202F}' | '%' | '$' | '€' | '£' | '¥'
            )
        })
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    if t.is_empty() {
        return None;
    }
    if t.contains(',') && t.contains('.') {
        // Whichever mark comes last is the decimal mark: 1,234.5 or 1.234,5.
        t = if t.rfind(',') > t.rfind('.') {
            t.replace('.', "").replace(',', ".")
        } else {
            t.replace(',', "")
        };
    } else if t.contains(',') {
        let thousands = {
            let parts: Vec<&str> = t.trim_start_matches('-').split(',').collect();
            parts.len() > 1
                && (1..=3).contains(&parts[0].len())
                && parts[1..].iter().all(|p| p.len() == 3)
                && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
        };
        t = if thousands {
            t.replace(',', "")
        } else {
            t.replace(',', ".")
        };
    }
    let ok = t
        .chars()
        .enumerate()
        .all(|(i, c)| c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+')))
        && t.chars().any(|c| c.is_ascii_digit())
        && t.matches('.').count() <= 1;
    if !ok {
        return None;
    }
    t.parse().ok().filter(|v: &f64| v.is_finite())
}

/// The plain words of a node.
fn words(n: &Value) -> String {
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

/// The table's cells as words, row by row, and whether its first row is header cells.
pub fn cells(table: &Value) -> (Vec<Vec<String>>, bool) {
    let mut rows = Vec::new();
    let mut header = false;
    for (i, r) in table
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let cs: Vec<&Value> = r
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect();
        if i == 0 {
            header = !cs.is_empty()
                && cs
                    .iter()
                    .all(|c| c.get("type").and_then(Value::as_str) == Some("tableHeader"));
        }
        rows.push(cs.iter().map(|c| words(c)).collect());
    }
    (rows, header)
}

fn attr_str(node: &Value, k: &str) -> String {
    node.pointer(&format!("/attrs/{k}"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Read a chart node against its table. `None` when the kind is unknown or the table has no
/// rows of data.
pub fn read(node: &Value, table: &Value) -> Option<Data> {
    let kind = Kind::parse(
        node.pointer("/attrs/kind")
            .and_then(Value::as_str)
            .unwrap_or("bar"),
    )?;
    let (rows, header_cells) = cells(table);
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.is_empty() || cols < 2 {
        return None;
    }
    let x_col = node
        .pointer("/attrs/xColumn")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let x_col = if x_col < cols { x_col } else { 0 };
    let cell = |r: usize, c: usize| {
        rows.get(r)
            .and_then(|row| row.get(c))
            .map(String::as_str)
            .unwrap_or("")
    };
    // The first row names the columns when it is header cells or any of its other cells is not a
    // number.
    let header = header_cells
        || (0..cols).any(|c| c != x_col && !cell(0, c).is_empty() && number(cell(0, c)).is_none());
    let first = usize::from(header);
    if rows.len() <= first {
        return None;
    }
    let chosen: Vec<usize> = match node.pointer("/attrs/series").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a
            .iter()
            .filter_map(Value::as_u64)
            .map(|c| c as usize)
            .filter(|c| *c < cols && *c != x_col)
            .collect(),
        _ => (0..cols)
            .filter(|c| *c != x_col && (first..rows.len()).any(|r| number(cell(r, *c)).is_some()))
            .collect(),
    };
    let series: Vec<Series> = chosen
        .into_iter()
        .take(PALETTE.len())
        .map(|c| Series {
            name: if header && !cell(0, c).is_empty() {
                cell(0, c).to_string()
            } else {
                format!("{}", c + 1)
            },
            values: (first..rows.len()).map(|r| number(cell(r, c))).collect(),
        })
        .collect();
    if series.is_empty() {
        return None;
    }
    Some(Data {
        kind,
        categories: (first..rows.len()).map(|r| cell(r, x_col).to_string()).collect(),
        xs: (first..rows.len()).map(|r| number(cell(r, x_col))).collect(),
        series,
        x_label: {
            let l = attr_str(node, "xLabel");
            if l.is_empty() && header {
                cell(0, x_col).to_string()
            } else {
                l
            }
        },
        y_label: attr_str(node, "yLabel"),
        patterns: node.pointer("/attrs/patterns").and_then(Value::as_bool) != Some(false),
    })
    // A pie needs at least one value above zero.
    .filter(|d| d.kind != Kind::Pie || !pie_slices(d).0.is_empty())
}

/// Round to 12 significant digits (ticks without floating-point dust).
fn tidy(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return 0.0;
    }
    let d = 11 - v.abs().log10().floor() as i32;
    let k = 10f64.powi(d.clamp(-300, 300));
    (v * k).round() / k
}

/// Evenly spaced round ticks (steps of 1, 2 or 5 × 10ⁿ) covering `lo`..`hi`, about five of them.
pub fn ticks(lo: f64, hi: f64) -> (Vec<f64>, f64) {
    let (mut lo, mut hi) = (lo.min(hi), lo.max(hi));
    if (hi - lo).abs() < 1e-12 {
        if lo == 0.0 {
            hi = 1.0;
        } else {
            lo -= lo.abs() / 2.0;
            hi += hi.abs() / 2.0;
        }
    }
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let r = raw / mag;
    let step = tidy(
        mag * if r <= 1.0 {
            1.0
        } else if r <= 2.0 {
            2.0
        } else if r <= 5.0 {
            5.0
        } else {
            10.0
        },
    );
    let start = (lo / step).floor() as i64;
    let end = (hi / step).ceil() as i64;
    ((start..=end).map(|k| tidy(k as f64 * step)).collect(), step)
}

/// A tick label: as many decimals as the step needs.
pub fn tick_label(v: f64, step: f64) -> String {
    let d = (-(step.log10().floor() as i32)).max(0) as usize;
    let s = format!("{v:.d$}");
    if s.starts_with('-') && s.trim_start_matches(['-', '0', '.']).is_empty() {
        s.trim_start_matches('-').to_string()
    } else {
        s
    }
}

/// Text the layout cuts to fit `w` pixels (estimated at [`CHAR_W`] a character).
pub fn fit(s: &str, w: f64) -> String {
    let max = (w / CHAR_W).floor().max(1.0) as usize;
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// One mark of the drawing, in layout pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// A filled box; `pattern` 0 plain, else the texture laid over it ([`PATTERNS`]).
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: &'static str,
        pattern: usize,
    },
    /// A filled polygon (a pie slice), with a texture like [`Prim::Rect`].
    Poly {
        pts: Vec<(f64, f64)>,
        color: &'static str,
        pattern: usize,
    },
    /// A polyline; `dash` 0 solid, else one of [`DASHES`].
    Line {
        pts: Vec<(f64, f64)>,
        width: f64,
        color: &'static str,
        dash: usize,
    },
    /// A series marker: 0 circle, 1 square, 2 triangle, 3 diamond (then again).
    Marker {
        x: f64,
        y: f64,
        shape: usize,
        color: &'static str,
    },
    /// Text at (x, y) on its baseline; `anchor` 0 start, 1 middle, 2 end; `up`: turned 90°
    /// counter-clockwise (the y axis title).
    Text {
        x: f64,
        y: f64,
        text: String,
        anchor: u8,
        up: bool,
        color: &'static str,
    },
}

/// Textures for filled marks so series stay apart in black and white (ADR-0077): none, lines at
/// 45°, lines at 135°, both. Inked a darker step of the fill's own colour.
pub const PATTERNS: usize = 4;
/// Period and half width of a texture's lines, in layout pixels.
pub const PATTERN_PERIOD: f64 = 6.0;
pub const PATTERN_HALF: f64 = 0.9;
/// Dash patterns for line series (layout pixels, on/off), so lines differ without colour.
pub const DASHES: [&[f64]; 4] = [&[], &[7.0, 3.0], &[2.0, 3.0], &[9.0, 3.0, 2.0, 3.0]];

/// The texture of series (or pie slice) `k`.
fn pattern_of(d: &Data, k: usize) -> usize {
    if d.patterns {
        k % PATTERNS
    } else {
        0
    }
}

/// Whether the kind fills areas (bars, slices) rather than drawing lines and markers.
pub fn fills(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Bar | Kind::StackedColumn | Kind::StackedBar | Kind::Pie
    )
}

/// The plot area: left, top, right, bottom.
pub fn plot_area(d: &Data) -> (f64, f64, f64, f64) {
    let top = if d.series.len() > 1 { 40.0 } else { 16.0 };
    if d.kind == Kind::StackedBar {
        // Categories down the left, values along the bottom.
        let left = if d.x_label.is_empty() { 16.0 } else { 34.0 } + category_width(d);
        let bottom = HEIGHT - if d.y_label.is_empty() { 30.0 } else { 50.0 };
        return (left, top, WIDTH - 16.0, bottom);
    }
    let left = if d.y_label.is_empty() { 52.0 } else { 70.0 };
    let bottom = HEIGHT - if d.x_label.is_empty() { 30.0 } else { 50.0 };
    (left, top, WIDTH - 16.0, bottom)
}

/// Room for the category names down the left of a horizontal bar chart.
fn category_width(d: &Data) -> f64 {
    let longest = d.categories.iter().map(|c| c.chars().count()).max().unwrap_or(0) as f64;
    (longest * CHAR_W).min(140.0) + 8.0
}

/// The range the value axis must cover: the values (and zero for bars); for stacked kinds the
/// largest sums above and below zero.
pub fn value_range(d: &Data) -> (f64, f64) {
    match d.kind {
        Kind::Pie => (0.0, 1.0),
        Kind::StackedColumn | Kind::StackedBar => {
            let (mut lo, mut hi) = (0.0f64, 0.0f64);
            for i in 0..d.categories.len() {
                let (mut up, mut down) = (0.0, 0.0);
                for s in &d.series {
                    if let Some(Some(v)) = s.values.get(i) {
                        if *v >= 0.0 {
                            up += v;
                        } else {
                            down += v;
                        }
                    }
                }
                hi = hi.max(up);
                lo = lo.min(down);
            }
            (lo, hi)
        }
        _ => {
            let values = d.series.iter().flat_map(|s| s.values.iter().flatten().copied());
            let (mut lo, mut hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), v| {
                (a.min(v), z.max(v))
            });
            if !lo.is_finite() {
                (lo, hi) = (0.0, 1.0);
            }
            if d.kind == Kind::Bar {
                lo = lo.min(0.0);
                hi = hi.max(0.0);
            }
            (lo, hi)
        }
    }
}

/// One slice of a pie: which data row, its words, its value and its share in tenths of a percent.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    pub row: usize,
    pub category: String,
    pub value: f64,
    pub tenths: i64,
}

/// The slices of a pie (the first series): rows with a number above zero, in table order, and
/// how many rows were left out (no number, zero or below) — shown, never dropped silently.
pub fn pie_slices(d: &Data) -> (Vec<Slice>, usize) {
    let Some(s) = d.series.first() else {
        return (Vec::new(), 0);
    };
    let mut out = Vec::new();
    let mut skipped = 0;
    for (i, v) in s.values.iter().enumerate() {
        match v {
            Some(v) if *v > 0.0 => out.push(Slice {
                row: i,
                category: d.categories.get(i).cloned().unwrap_or_default(),
                value: *v,
                tenths: 0,
            }),
            _ => skipped += 1,
        }
    }
    let total: f64 = out.iter().map(|s| s.value).sum();
    for s in &mut out {
        s.tenths = (s.value * 1000.0 / total + 0.5).floor() as i64;
    }
    (out, skipped)
}

/// A share in tenths of a percent as written: `42.5%`.
pub fn percent(tenths: i64) -> String {
    format!("{}.{}%", tenths / 10, tenths % 10)
}

/// A number as the data description writes it (shortest form that reads back the same).
fn num(v: f64) -> String {
    format!("{v}")
}

/// The chart's data as one line of words for screen readers (the optional "data table"
/// description, ADR-0077): the column names, then each row. Gaps are "—". Language-neutral, the
/// same in the editor and the exports.
pub fn data_description(d: &Data) -> String {
    let names: Vec<&str> = d.series.iter().map(|s| s.name.as_str()).collect();
    let mut out = if d.x_label.is_empty() {
        format!("{}.", names.join(", "))
    } else {
        format!("{}: {}.", d.x_label, names.join(", "))
    };
    for (i, c) in d.categories.iter().enumerate() {
        let vals: Vec<String> = d
            .series
            .iter()
            .map(|s| s.values.get(i).copied().flatten().map_or("—".to_string(), num))
            .collect();
        out.push_str(&format!(
            " {}: {}.",
            if c.is_empty() { "—" } else { c },
            vals.join(", ")
        ));
    }
    out
}

/// The legend over the plot (two or more series): a swatch with the series' texture for filled
/// kinds, its marker for lines and points.
fn legend(d: &Data, l: f64, out: &mut Vec<Prim>) {
    if d.series.len() < 2 {
        return;
    }
    let mut x = l;
    for (k, ser) in d.series.iter().enumerate() {
        let color = PALETTE[k % PALETTE.len()];
        let name = fit(&ser.name, 140.0);
        if fills(d.kind) {
            out.push(Prim::Rect {
                x,
                y: 15.0,
                w: 10.0,
                h: 10.0,
                color,
                pattern: pattern_of(d, k),
            });
        } else {
            out.push(Prim::Marker {
                x: x + 5.0,
                y: 20.0,
                shape: k,
                color,
            });
        }
        out.push(Prim::Text {
            x: x + 14.0,
            y: 24.0,
            text: name.clone(),
            anchor: 0,
            up: false,
            color: INK,
        });
        x += 14.0 + name.chars().count() as f64 * CHAR_W + 16.0;
    }
}

/// A stacked segment from `from` to `to` (screen units along the value axis), with a 2-pixel gap
/// on its inner end when it sits on another segment: (start, length).
fn segment(a: f64, b: f64, stacked_on: bool, keep_start: bool) -> (f64, f64) {
    let mut start = a.min(b);
    let mut len = (a - b).abs();
    if stacked_on {
        len -= 2.0;
        if !keep_start {
            start += 2.0;
        }
    }
    (start, len)
}

/// The chart as marks, in the order they are drawn.
pub fn layout(d: &Data) -> Vec<Prim> {
    match d.kind {
        Kind::Pie => layout_pie(d),
        Kind::StackedBar => layout_across(d),
        _ => layout_up(d),
    }
}

/// Bar, stacked column, line and scatter charts: values up the left.
fn layout_up(d: &Data) -> Vec<Prim> {
    let mut out = Vec::new();
    let (l, t, r, b) = plot_area(d);
    let (lo, hi) = value_range(d);
    let (yt, ystep) = ticks(lo, hi);
    let (y0, y1) = (yt[0], *yt.last().unwrap_or(&1.0));
    let sy = |v: f64| b - (v - y0) / (y1 - y0) * (b - t);
    // Grid and y tick labels.
    for v in &yt {
        let y = sy(*v);
        out.push(Prim::Line {
            pts: vec![(l, y), (r, y)],
            width: 1.0,
            color: GRID,
            dash: 0,
        });
        out.push(Prim::Text {
            x: l - 6.0,
            y: y + 4.0,
            text: tick_label(*v, ystep),
            anchor: 2,
            up: false,
            color: SOFT,
        });
    }
    let n = d.categories.len().max(1);
    let band = (r - l) / n as f64;
    // The x axis: categories, or numbers for a scatter chart.
    let sx: Box<dyn Fn(usize) -> Option<f64>> = if d.kind == Kind::Scatter {
        let xs: Vec<f64> = d.xs.iter().flatten().copied().collect();
        let (xlo, xhi) = xs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), v| {
            (a.min(*v), z.max(*v))
        });
        let (xlo, xhi) = if xlo.is_finite() { (xlo, xhi) } else { (0.0, 1.0) };
        let (xt, xstep) = ticks(xlo, xhi);
        let (x0, x1) = (xt[0], *xt.last().unwrap_or(&1.0));
        let px = move |v: f64| l + (v - x0) / (x1 - x0) * (r - l);
        for v in &xt {
            let x = px(*v);
            out.push(Prim::Line {
                pts: vec![(x, b), (x, b + 4.0)],
                width: 1.0,
                color: AXIS,
                dash: 0,
            });
            out.push(Prim::Text {
                x,
                y: b + 17.0,
                text: tick_label(*v, xstep),
                anchor: 1,
                up: false,
                color: SOFT,
            });
        }
        let xsv = d.xs.clone();
        Box::new(move |i| xsv.get(i).copied().flatten().map(px))
    } else {
        for (i, c) in d.categories.iter().enumerate() {
            let x = l + band * (i as f64 + 0.5);
            out.push(Prim::Text {
                x,
                y: b + 17.0,
                text: fit(c, band - 4.0),
                anchor: 1,
                up: false,
                color: SOFT,
            });
        }
        Box::new(move |i| Some(l + band * (i as f64 + 0.5)))
    };
    // The baseline (zero for bars, inside the range).
    let base = sy(0f64.clamp(y0, y1));
    let s = d.series.len();
    let mut up = vec![0.0f64; d.categories.len()];
    let mut down = vec![0.0f64; d.categories.len()];
    for (k, ser) in d.series.iter().enumerate() {
        let color = PALETTE[k % PALETTE.len()];
        let pattern = pattern_of(d, k);
        match d.kind {
            Kind::Bar => {
                let group = band * 0.72;
                let w = ((group - (s as f64 - 1.0) * 2.0) / s as f64).max(1.0);
                for (i, v) in ser.values.iter().enumerate() {
                    let Some(v) = v else { continue };
                    let x = l + band * i as f64 + (band - group) / 2.0 + k as f64 * (w + 2.0);
                    let y = sy(*v);
                    out.push(Prim::Rect {
                        x,
                        y: y.min(base),
                        w,
                        h: (y - base).abs(),
                        color,
                        pattern,
                    });
                }
            }
            Kind::StackedColumn => {
                let w = band * 0.6;
                for (i, v) in ser.values.iter().enumerate() {
                    let Some(v) = v else { continue };
                    if *v == 0.0 {
                        continue;
                    }
                    let from = if *v >= 0.0 { up[i] } else { down[i] };
                    let to = from + v;
                    if *v >= 0.0 {
                        up[i] = to;
                    } else {
                        down[i] = to;
                    }
                    // Upward segments keep their top and lose 2 px at the bottom.
                    let (y, h) = segment(sy(from), sy(to), from != 0.0, *v >= 0.0);
                    if h <= 0.0 {
                        continue;
                    }
                    out.push(Prim::Rect {
                        x: l + band * i as f64 + (band - w) / 2.0,
                        y,
                        w,
                        h,
                        color,
                        pattern,
                    });
                }
            }
            Kind::Line => {
                let dash = if d.patterns { k % DASHES.len() } else { 0 };
                let mut run: Vec<(f64, f64)> = Vec::new();
                for (i, v) in ser.values.iter().enumerate() {
                    match (v, sx(i)) {
                        (Some(v), Some(x)) => run.push((x, sy(*v))),
                        _ => {
                            if run.len() > 1 {
                                out.push(Prim::Line {
                                    pts: std::mem::take(&mut run),
                                    width: 2.0,
                                    color,
                                    dash,
                                });
                            }
                            run.clear();
                        }
                    }
                }
                if run.len() > 1 {
                    out.push(Prim::Line {
                        pts: run,
                        width: 2.0,
                        color,
                        dash,
                    });
                }
                for (i, v) in ser.values.iter().enumerate() {
                    if let (Some(v), Some(x)) = (v, sx(i)) {
                        out.push(Prim::Marker {
                            x,
                            y: sy(*v),
                            shape: k,
                            color,
                        });
                    }
                }
            }
            _ => {
                for (i, v) in ser.values.iter().enumerate() {
                    if let (Some(v), Some(x)) = (v, sx(i)) {
                        out.push(Prim::Marker {
                            x,
                            y: sy(*v),
                            shape: k,
                            color,
                        });
                    }
                }
            }
        }
    }
    out.push(Prim::Line {
        pts: vec![(l, base), (r, base)],
        width: 1.0,
        color: AXIS,
        dash: 0,
    });
    legend(d, l, &mut out);
    if !d.x_label.is_empty() {
        out.push(Prim::Text {
            x: (l + r) / 2.0,
            y: HEIGHT - 12.0,
            text: fit(&d.x_label, r - l),
            anchor: 1,
            up: false,
            color: INK,
        });
    }
    if !d.y_label.is_empty() {
        out.push(Prim::Text {
            x: 16.0,
            y: (t + b) / 2.0,
            text: fit(&d.y_label, b - t),
            anchor: 1,
            up: true,
            color: INK,
        });
    }
    out
}

/// A stacked bar chart (Word's "Stacked Bar"): categories down the left, values along the bottom.
fn layout_across(d: &Data) -> Vec<Prim> {
    let mut out = Vec::new();
    let (l, t, r, b) = plot_area(d);
    let (lo, hi) = value_range(d);
    let (xt, xstep) = ticks(lo, hi);
    let (x0, x1) = (xt[0], *xt.last().unwrap_or(&1.0));
    let px = |v: f64| l + (v - x0) / (x1 - x0) * (r - l);
    for v in &xt {
        let x = px(*v);
        out.push(Prim::Line {
            pts: vec![(x, t), (x, b)],
            width: 1.0,
            color: GRID,
            dash: 0,
        });
        out.push(Prim::Text {
            x,
            y: b + 17.0,
            text: tick_label(*v, xstep),
            anchor: 1,
            up: false,
            color: SOFT,
        });
    }
    let n = d.categories.len().max(1);
    let band = (b - t) / n as f64;
    let cw = category_width(d);
    for (i, c) in d.categories.iter().enumerate() {
        out.push(Prim::Text {
            x: l - 6.0,
            y: t + band * (i as f64 + 0.5) + 4.0,
            text: fit(c, cw - 7.5),
            anchor: 2,
            up: false,
            color: SOFT,
        });
    }
    let mut up = vec![0.0f64; d.categories.len()];
    let mut down = vec![0.0f64; d.categories.len()];
    let h = band * 0.6;
    for (k, ser) in d.series.iter().enumerate() {
        let color = PALETTE[k % PALETTE.len()];
        let pattern = pattern_of(d, k);
        for (i, v) in ser.values.iter().enumerate() {
            let Some(v) = v else { continue };
            if *v == 0.0 {
                continue;
            }
            let from = if *v >= 0.0 { up[i] } else { down[i] };
            let to = from + v;
            if *v >= 0.0 {
                up[i] = to;
            } else {
                down[i] = to;
            }
            // Rightward segments keep their end and lose 2 px at the start.
            let (x, w) = segment(px(from), px(to), from != 0.0, *v < 0.0);
            if w <= 0.0 {
                continue;
            }
            out.push(Prim::Rect {
                x,
                y: t + band * i as f64 + (band - h) / 2.0,
                w,
                h,
                color,
                pattern,
            });
        }
    }
    let base = px(0f64.clamp(x0, x1));
    out.push(Prim::Line {
        pts: vec![(base, t), (base, b)],
        width: 1.0,
        color: AXIS,
        dash: 0,
    });
    legend(d, l, &mut out);
    if !d.y_label.is_empty() {
        out.push(Prim::Text {
            x: (l + r) / 2.0,
            y: HEIGHT - 12.0,
            text: fit(&d.y_label, r - l),
            anchor: 1,
            up: false,
            color: INK,
        });
    }
    if !d.x_label.is_empty() {
        out.push(Prim::Text {
            x: 16.0,
            y: (t + b) / 2.0,
            text: fit(&d.x_label, b - t),
            anchor: 1,
            up: true,
            color: INK,
        });
    }
    out
}

/// Pie geometry: centre and radius, and where the legend starts.
pub const PIE_CX: f64 = 180.0;
pub const PIE_CY: f64 = HEIGHT / 2.0;
pub const PIE_R: f64 = (HEIGHT - 40.0) / 2.0;
const PIE_LEGEND_X: f64 = PIE_CX + PIE_R + 40.0;
const PIE_ROW: f64 = 18.0;

/// A pie chart of the first series: slices clockwise from twelve o'clock, white gaps between
/// them, and a legend naming each slice with its share.
fn layout_pie(d: &Data) -> Vec<Prim> {
    let mut out = Vec::new();
    let (slices, _) = pie_slices(d);
    let total: f64 = slices.iter().map(|s| s.value).sum();
    let tau = std::f64::consts::TAU;
    let at = |a: f64| (PIE_CX + PIE_R * a.cos(), PIE_CY + PIE_R * a.sin());
    let mut cum = 0.0;
    let mut edges = Vec::new();
    for s in &slices {
        let a0 = -tau / 4.0 + tau * cum / total;
        cum += s.value;
        let a1 = -tau / 4.0 + tau * cum / total;
        let steps = ((a1 - a0) / tau * 96.0).ceil().max(2.0) as usize;
        let mut pts = vec![(PIE_CX, PIE_CY)];
        for j in 0..=steps {
            pts.push(at(a0 + (a1 - a0) * j as f64 / steps as f64));
        }
        out.push(Prim::Poly {
            pts,
            color: PALETTE[s.row % PALETTE.len()],
            pattern: pattern_of(d, s.row),
        });
        edges.push(a0);
    }
    if slices.len() > 1 {
        for a in edges {
            out.push(Prim::Line {
                pts: vec![(PIE_CX, PIE_CY), at(a)],
                width: 2.0,
                color: WHITE,
                dash: 0,
            });
        }
    }
    let max_rows = ((HEIGHT - 32.0) / PIE_ROW).floor() as usize;
    let shown = if slices.len() > max_rows {
        max_rows - 1
    } else {
        slices.len()
    };
    let rows = shown + usize::from(slices.len() > shown);
    let mut y = PIE_CY - rows as f64 * PIE_ROW / 2.0 + PIE_ROW / 2.0;
    for s in &slices[..shown] {
        out.push(Prim::Rect {
            x: PIE_LEGEND_X,
            y: y - 5.0,
            w: 10.0,
            h: 10.0,
            color: PALETTE[s.row % PALETTE.len()],
            pattern: pattern_of(d, s.row),
        });
        out.push(Prim::Text {
            x: PIE_LEGEND_X + 16.0,
            y: y + 4.0,
            text: fit(&s.category, WIDTH - 16.0 - PIE_LEGEND_X - 16.0 - 52.0),
            anchor: 0,
            up: false,
            color: INK,
        });
        out.push(Prim::Text {
            x: WIDTH - 16.0,
            y: y + 4.0,
            text: percent(s.tenths),
            anchor: 2,
            up: false,
            color: SOFT,
        });
        y += PIE_ROW;
    }
    if slices.len() > shown {
        out.push(Prim::Text {
            x: PIE_LEGEND_X + 16.0,
            y: y + 4.0,
            text: format!("+{}", slices.len() - shown),
            anchor: 0,
            up: false,
            color: SOFT,
        });
    }
    out
}

/// A short description of the chart (English), for tests and logs; alt text is the student's.
pub fn describe(d: &Data) -> String {
    let kind = match d.kind {
        Kind::Bar => "Bar chart",
        Kind::Line => "Line chart",
        Kind::Scatter => "Scatter chart",
        Kind::Pie => "Pie chart",
        Kind::StackedColumn => "Stacked column chart",
        Kind::StackedBar => "Stacked bar chart",
    };
    let names: Vec<&str> = d.series.iter().map(|s| s.name.as_str()).collect();
    format!("{kind} of {} ({} rows)", names.join(", "), d.categories.len())
}

// ---------------------------------------------------------------------------------------------
// Drawing into pixels

fn rgb(hex: &str) -> [f32; 3] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [
        ((v >> 16) & 255) as f32,
        ((v >> 8) & 255) as f32,
        (v & 255) as f32,
    ]
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    /// Fill polygons (non-zero winding by signed area, anti-aliased) with a colour. Points are in
    /// pixels.
    fn fill(&mut self, polys: &[Vec<(f64, f64)>], color: &str) {
        self.fill_textured(polys, color, 0);
    }

    /// Fill polygons with a colour and one of the [`PATTERNS`] laid over it, inked a darker step
    /// of the same colour.
    fn fill_textured(&mut self, polys: &[Vec<(f64, f64)>], color: &str, pattern: usize) {
        let pts = polys.iter().flatten();
        let (mut x0, mut y0, mut x1, mut y1) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (x, y) in pts {
            x0 = x0.min(*x);
            y0 = y0.min(*y);
            x1 = x1.max(*x);
            y1 = y1.max(*y);
        }
        if !x0.is_finite() {
            return;
        }
        let bx = (x0.floor().max(0.0)) as usize;
        let by = (y0.floor().max(0.0)) as usize;
        let ex = (x1.ceil() as usize + 2).min(self.w);
        let ey = (y1.ceil() as usize + 1).min(self.h);
        if bx >= ex || by >= ey {
            return;
        }
        let (w, h) = (ex - bx, ey - by);
        let mut acc = vec![0f32; (w + 2) * h];
        let stride = w + 2;
        for poly in polys {
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                let cl = |p: (f64, f64)| ((p.0 - bx as f64).clamp(0.0, w as f64), p.1 - by as f64);
                line(&mut acc, stride, h, cl(a), cl(b));
            }
        }
        let c = rgb(color);
        let ink = c.map(|v| v * TEXTURE_INK);
        for y in 0..h {
            let mut sum = 0f32;
            for x in 0..w {
                sum += acc[y * stride + x];
                let a = sum.abs().min(1.0);
                if a > 0.0 {
                    let m = texture(pattern, (bx + x) as f64 + 0.5, (by + y) as f64 + 0.5);
                    let p = &mut self.px[(by + y) * self.w + bx + x];
                    for k in 0..3 {
                        let col = c[k] * (1.0 - m) + ink[k] * m;
                        p[k] = p[k] * (1.0 - a) + col * a;
                    }
                }
            }
        }
    }
}

/// How dark a texture's lines are: this share of the fill's own colour (the SVG uses the same).
pub const TEXTURE_INK: f32 = 0.55;

/// How much of a texture line covers the device pixel centred at (x, y): 0..1, anti-aliased.
fn texture(pattern: usize, x: f64, y: f64) -> f32 {
    if pattern == 0 {
        return 0.0;
    }
    let (u, v) = (x / SCALE, y / SCALE);
    let stripe = |s: f64| {
        let m = s.rem_euclid(PATTERN_PERIOD);
        let dist = (m - PATTERN_PERIOD / 2.0).abs();
        ((PATTERN_HALF - dist) * SCALE + 0.5).clamp(0.0, 1.0) as f32
    };
    let r = std::f64::consts::FRAC_1_SQRT_2;
    match pattern % PATTERNS {
        1 => stripe((u + v) * r),
        2 => stripe((u - v) * r),
        _ => stripe((u + v) * r).max(stripe((u - v) * r)),
    }
}

/// A polyline cut into its dashes (layout pixels).
fn dashes(pts: &[(f64, f64)], dash: usize) -> Vec<Vec<(f64, f64)>> {
    let pat = DASHES[dash % DASHES.len()];
    if pat.is_empty() || pts.len() < 2 {
        return vec![pts.to_vec()];
    }
    let mut out = Vec::new();
    let (mut idx, mut left, mut on) = (0usize, pat[0], true);
    let mut cur = vec![pts[0]];
    for s in pts.windows(2) {
        let (a, b) = (s[0], s[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut done = 0.0;
        while len - done > left {
            done += left;
            let p = (a.0 + (b.0 - a.0) * done / len, a.1 + (b.1 - a.1) * done / len);
            if on {
                cur.push(p);
                out.push(std::mem::take(&mut cur));
            } else {
                cur = vec![p];
            }
            on = !on;
            idx = (idx + 1) % pat.len();
            left = pat[idx];
        }
        left -= len - done;
        if on {
            cur.push(b);
        }
    }
    if on && cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// Add one edge's signed coverage to the accumulation buffer (the classic area-accumulation
/// scan converter): each row gets the area to the right of the edge.
fn line(acc: &mut [f32], stride: usize, h: usize, p0: (f64, f64), p1: (f64, f64)) {
    if (p0.1 - p1.1).abs() < 1e-9 {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 {
        (1.0f32, p0, p1)
    } else {
        (-1.0f32, p1, p0)
    };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let ystart = p0.1.max(0.0) as usize;
    let yend = (p1.1.ceil().max(0.0) as usize).min(h);
    for y in ystart..yend {
        let ls = y * stride;
        let dy = ((y + 1) as f64).min(p1.1) - (y as f64).max(p0.1);
        let xnext = x + dxdy * dy;
        let d = dy as f32 * dir;
        let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let xaf = xa.floor();
        let xai = xaf as usize;
        let xbc = xb.ceil();
        let xbi = xbc as usize;
        let at = |i: usize| ls + i.min(stride - 1);
        if xbi <= xai + 1 {
            let xmf = (0.5 * (x + xnext) - xaf) as f32;
            acc[at(xai)] += d - d * xmf;
            acc[at(xai + 1)] += d * xmf;
        } else {
            let s = (1.0 / (xb - xa)) as f32;
            let x0f = (xa - xaf) as f32;
            let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
            let x1f = (xb - xbc + 1.0) as f32;
            let am = 0.5 * s * x1f * x1f;
            acc[at(xai)] += d * a0;
            if xbi == xai + 2 {
                acc[at(xai + 1)] += d * (1.0 - a0 - am);
            } else {
                let a1 = s * (1.5 - x0f);
                acc[at(xai + 1)] += d * (a1 - a0);
                for xi in xai + 2..xbi - 1 {
                    acc[at(xi)] += d * s;
                }
                let a2 = a1 + (xbi - xai - 3) as f32 * s;
                acc[at(xbi - 1)] += d * (1.0 - a2 - am);
            }
            acc[at(xbi)] += d * am;
        }
        x = xnext;
    }
}

/// A polygon wound counter-clockwise on screen (so overlapping pieces of one mark add up).
fn ccw(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let area: f64 = (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area > 0.0 {
        p.reverse();
    }
    p
}

fn circle(cx: f64, cy: f64, r: f64) -> Vec<(f64, f64)> {
    ccw((0..24)
        .map(|i| {
            let a = i as f64 / 24.0 * std::f64::consts::TAU;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect())
}

/// A marker's outline (layout pixels): circle, square, triangle, diamond.
pub fn marker(x: f64, y: f64, shape: usize) -> Vec<(f64, f64)> {
    match shape % 4 {
        0 => circle(x, y, 4.0),
        1 => ccw(vec![
            (x - 4.0, y - 4.0),
            (x + 4.0, y - 4.0),
            (x + 4.0, y + 4.0),
            (x - 4.0, y + 4.0),
        ]),
        2 => ccw(vec![(x, y - 5.0), (x + 5.0, y + 4.0), (x - 5.0, y + 4.0)]),
        _ => ccw(vec![(x, y - 5.0), (x + 5.0, y), (x, y + 5.0), (x - 5.0, y)]),
    }
}

fn sans() -> &'static Face {
    font::face(csm::layout::FontFamily::Arial, false, false)
}

/// The width of a text in layout pixels at the chart's text size.
fn text_width(f: &Face, s: &str) -> f64 {
    s.chars().map(|c| f.advance(f.glyph(c))).sum::<f64>() / 1000.0 * TEXT
}

/// The chart drawn into pixels on white.
pub fn draw(prims: &[Prim]) -> Picture {
    let (w, h) = ((WIDTH * SCALE) as usize, (HEIGHT * SCALE) as usize);
    let mut c = Canvas {
        w,
        h,
        px: vec![[255.0; 3]; w * h],
    };
    let k = SCALE;
    let sc = |pts: &[(f64, f64)]| pts.iter().map(|(x, y)| (x * k, y * k)).collect::<Vec<_>>();
    for p in prims {
        match p {
            Prim::Rect {
                x,
                y,
                w,
                h,
                color,
                pattern,
            } => {
                c.fill_textured(
                    &[sc(&[(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)])],
                    color,
                    *pattern,
                );
            }
            Prim::Poly { pts, color, pattern } => {
                c.fill_textured(&[ccw(sc(pts))], color, *pattern);
            }
            Prim::Line {
                pts,
                width,
                color,
                dash,
            } => {
                let mut polys = Vec::new();
                let hw = width / 2.0;
                let pieces = dashes(pts, *dash);
                for pts in &pieces {
                    for s in pts.windows(2) {
                        let ((ax, ay), (bx, by)) = (s[0], s[1]);
                        let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt().max(1e-9);
                        let (nx, ny) = (-(by - ay) / len * hw, (bx - ax) / len * hw);
                        polys.push(ccw(sc(&[
                            (ax + nx, ay + ny),
                            (bx + nx, by + ny),
                            (bx - nx, by - ny),
                            (ax - nx, ay - ny),
                        ])));
                    }
                    if pts.len() > 2 {
                        for (x, y) in &pts[1..pts.len() - 1] {
                            polys.push(circle(x * k, y * k, hw * k));
                        }
                    }
                }
                c.fill(&polys, color);
            }
            Prim::Marker { x, y, shape, color } => {
                // A white ring first, so overlapping markers stay apart.
                c.fill(&[circle(x * k, y * k, 6.0 * k)], "#ffffff");
                c.fill(&[sc(&marker(*x, *y, *shape))], color);
            }
            Prim::Text {
                x,
                y,
                text,
                anchor,
                up,
                color,
            } => {
                let f = sans();
                let tw = text_width(f, text);
                let start = match anchor {
                    1 => -tw / 2.0,
                    2 => -tw,
                    _ => 0.0,
                };
                let em = TEXT / f.units_per_em as f64;
                let mut pen = start;
                let mut polys = Vec::new();
                for ch in text.chars() {
                    let g = f.glyph(ch);
                    for contour in f.outline(g) {
                        polys.push(
                            contour
                                .iter()
                                .map(|(gx, gy)| {
                                    // Along the baseline (u) and up from it (v), then turned.
                                    let (u, v) = (pen + gx * em, gy * em);
                                    let (px, py) = if *up { (x - v, y - u) } else { (x + u, y - v) };
                                    (px * k, py * k)
                                })
                                .collect(),
                        );
                    }
                    pen += f.advance(g) / 1000.0 * TEXT;
                }
                c.fill(&polys, color);
            }
        }
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in &c.px {
        rgba.extend_from_slice(&[p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, 255]);
    }
    Picture::new(w as u32, h as u32, rgba).unwrap_or_else(|| Picture::new(1, 1, vec![255; 4]).expect("1×1"))
}

/// Find a node by its passage id.
pub fn find_segment<'a>(body: &'a Value, seg: &str) -> Option<&'a Value> {
    if body.pointer("/attrs/segmentId").and_then(Value::as_str) == Some(seg) {
        return Some(body);
    }
    body.get("content")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|c| find_segment(c, seg))
}

/// Every chart node in the body.
pub fn charts(body: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    fn go<'a>(n: &'a Value, out: &mut Vec<&'a Value>) {
        if n.get("type").and_then(Value::as_str) == Some("chart") {
            out.push(n);
        }
        for c in n.get("content").and_then(Value::as_array).into_iter().flatten() {
            go(c, out);
        }
    }
    go(body, &mut out);
    out
}

/// The asset id a chart's picture is supplied under.
pub fn asset_id(node: &Value) -> String {
    format!(
        "chart:{}",
        node.pointer("/attrs/segmentId")
            .and_then(Value::as_str)
            .unwrap_or("")
    )
}

/// The chart's picture, or why there is none (its table was removed, or holds no numbers).
pub fn picture(body: &Value, node: &Value) -> Result<Picture, String> {
    let seg = node.pointer("/attrs/table").and_then(Value::as_str).unwrap_or("");
    let table = find_segment(body, seg)
        .filter(|t| t.get("type").and_then(Value::as_str) == Some("table"))
        .ok_or_else(|| "Its table is no longer in the paper".to_string())?;
    let d = read(node, table).ok_or_else(|| "Its table has no numbers to chart".to_string())?;
    Ok(draw(&layout(&d)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIXTURE: &str = include_str!("../tests/fixtures/charts.json");

    pub(crate) fn table_of(cells: &[Vec<String>], header: bool) -> Value {
        let rows: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let ty = if header && i == 0 { "tableHeader" } else { "tableCell" };
                json!({ "type": "tableRow", "content": r.iter().map(|c| json!({ "type": ty, "content": [
                    { "type": "paragraph", "content": if c.is_empty() { json!([]) } else { json!([{ "type": "text", "text": c }]) } }] })).collect::<Vec<_>>() })
            })
            .collect();
        json!({ "type": "table", "attrs": { "segmentId": "seg_t" }, "content": rows })
    }

    fn reading(case: &Value) -> Value {
        let cells: Vec<Vec<String>> = serde_json::from_value(case["cells"].clone()).expect("cells");
        let table = table_of(&cells, case["header"].as_bool().unwrap_or(false));
        let node = json!({ "type": "chart", "attrs": case["attrs"] });
        let Some(d) = read(&node, &table) else {
            return Value::Null;
        };
        let values = |v: &[Option<f64>]| {
            v.iter()
                .map(|x| x.map_or(Value::Null, |f| json!(f)))
                .collect::<Vec<_>>()
        };
        let (lo, hi) = value_range(&d);
        let (t, step) = ticks(lo, hi);
        let y_ticks: Vec<String> = if d.kind == Kind::Pie {
            Vec::new()
        } else {
            t.iter().map(|v| tick_label(*v, step)).collect()
        };
        let pie = (d.kind == Kind::Pie).then(|| {
            let (slices, skipped) = pie_slices(&d);
            json!({
                "slices": slices.iter().map(|s| json!({ "row": s.row, "category": s.category, "value": s.value, "percent": percent(s.tenths) })).collect::<Vec<_>>(),
                "skipped": skipped,
            })
        });
        json!({
            "categories": d.categories,
            "xs": values(&d.xs),
            "series": d.series.iter().map(|s| json!({ "name": s.name, "values": values(&s.values) })).collect::<Vec<_>>(),
            "x_label": d.x_label,
            "y_label": d.y_label,
            "y_ticks": y_ticks,
            "pie": pie,
            "description": data_description(&d),
            "marks": marks(&layout(&d)),
        })
    }

    /// The marks as short lines (positions in tenths of a layout pixel), which the editor's
    /// layout must reproduce exactly.
    fn marks(prims: &[Prim]) -> Vec<String> {
        let q = |v: f64| format!("{}", (v * 10.0 + 0.5).floor() as i64);
        let pts = |p: &[(f64, f64)]| {
            let (a, z) = (p[0], p[p.len() - 1]);
            format!("{} {},{} {},{}", p.len(), q(a.0), q(a.1), q(z.0), q(z.1))
        };
        prims
            .iter()
            .map(|p| match p {
                Prim::Rect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    pattern,
                } => {
                    format!("rect {} {} {} {} {color} {pattern}", q(*x), q(*y), q(*w), q(*h))
                }
                Prim::Poly {
                    pts: p,
                    color,
                    pattern,
                } => format!("poly {} {color} {pattern}", pts(p)),
                Prim::Line {
                    pts: p,
                    width,
                    color,
                    dash,
                } => {
                    format!("line {} {} {color} {dash}", pts(p), q(*width))
                }
                Prim::Marker { x, y, shape, color } => {
                    format!("marker {} {} {shape} {color}", q(*x), q(*y))
                }
                Prim::Text {
                    x,
                    y,
                    text,
                    anchor,
                    up,
                    color,
                } => {
                    format!(
                        "text {} {} {anchor} {} {color} {text}",
                        q(*x),
                        q(*y),
                        u8::from(*up)
                    )
                }
            })
            .collect()
    }

    #[test]
    fn readings_match_the_shared_examples() {
        let mut v: Value = serde_json::from_str(FIXTURE).expect("fixture");
        if std::env::var_os("FOLIO_WRITE_FIXTURE").is_some() {
            for c in v["cases"].as_array_mut().expect("cases") {
                c["want"] = reading(c);
            }
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/charts.json");
            std::fs::write(path, serde_json::to_string_pretty(&v).expect("json") + "\n").expect("write");
            return;
        }
        for c in v["cases"].as_array().expect("cases") {
            assert_eq!(reading(c), c["want"], "{}", c["name"]);
        }
    }

    /// The chart colours are the Folio tokens' (`documentPalette.chart`), as the editor uses them.
    #[test]
    fn colours_are_the_folio_tokens() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/tokens/tokens.json");
        let t: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("tokens")).expect("json");
        let c = &t["documentPalette"]["chart"];
        let series: Vec<&str> = c["series"]
            .as_array()
            .expect("series")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(series, PALETTE.to_vec());
        for (k, v) in [
            ("ink", INK),
            ("soft", SOFT),
            ("grid", GRID),
            ("axis", AXIS),
            ("surface", WHITE),
        ] {
            assert_eq!(c[k].as_str(), Some(v), "{k}");
        }
    }

    #[test]
    fn dashes_cut_a_line_into_pieces_along_its_length() {
        let pieces = dashes(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0)], 1);
        // 7 on, 3 off along 30 px: on 0–7, 10–17, 20(corner)–27.
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[0], vec![(0.0, 0.0), (7.0, 0.0)]);
        assert_eq!(pieces[2], vec![(20.0, 0.0), (20.0, 7.0)]);
        assert_eq!(dashes(&[(0.0, 0.0), (5.0, 0.0)], 0).len(), 1);
    }

    #[test]
    fn numbers_are_read_as_written_and_gaps_stay_gaps() {
        assert_eq!(number("1,234"), Some(1234.0));
        assert_eq!(number("3,5"), Some(3.5));
        assert_eq!(number("1.234,5"), Some(1234.5));
        assert_eq!(number("1,234.5"), Some(1234.5));
        assert_eq!(number("−2"), Some(-2.0));
        assert_eq!(number(""), None);
        assert_eq!(number("n/a"), None);
        assert_eq!(number("1.2.3"), None);
    }

    #[test]
    fn ticks_are_round_and_cover_the_data() {
        let (t, s) = ticks(0.0, 14.0);
        assert_eq!(s, 5.0);
        assert_eq!(t, vec![0.0, 5.0, 10.0, 15.0]);
        let (t, s) = ticks(-1.5, 2.25);
        assert_eq!(s, 1.0);
        assert_eq!(t.first(), Some(&-2.0));
        assert_eq!(tick_label(0.30000000000000004, 0.1), "0.3");
    }

    #[test]
    fn a_chart_draws_bars_text_and_a_legend_into_pixels() {
        let cells: Vec<Vec<String>> = [
            ["Year", "Wins", "Losses"],
            ["2021", "12", "4"],
            ["2022", "9", "7"],
        ]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
        let table = table_of(&cells, true);
        let node =
            json!({ "type": "chart", "attrs": { "kind": "bar", "table": "seg_t", "segmentId": "seg_c" } });
        let d = read(&node, &table).expect("data");
        let prims = layout(&d);
        // Two series: a legend with both names; bars for every value.
        assert!(prims
            .iter()
            .any(|p| matches!(p, Prim::Text { text, .. } if text == "Wins")));
        assert!(prims
            .iter()
            .any(|p| matches!(p, Prim::Text { text, .. } if text == "Losses")));
        // Four bars and two legend swatches; the second series wears a texture.
        assert_eq!(prims.iter().filter(|p| matches!(p, Prim::Rect { .. })).count(), 6);
        assert!(prims
            .iter()
            .any(|p| matches!(p, Prim::Rect { pattern: 1, h, .. } if *h > 10.0)));
        let pic = draw(&prims);
        assert_eq!((pic.width(), pic.height()), (1800, 1080));
        // FOLIO_CHART_PNG=<folder> keeps pictures of each kind to look at.
        if let Some(dir) = std::env::var_os("FOLIO_CHART_PNG") {
            let dir = std::path::PathBuf::from(dir);
            for (k, kind) in ["bar", "line", "scatter", "pie", "stackedColumn", "stackedBar"]
                .iter()
                .enumerate()
            {
                let n = json!({ "type": "chart", "attrs": { "kind": kind, "yLabel": "Games", "table": "seg_t" } });
                let p = draw(&layout(&read(&n, &table).expect("data")));
                std::fs::write(dir.join(format!("chart-{k}-{kind}.png")), p.to_png()).expect("png");
            }
        }
        let px = |x: usize, y: usize| {
            let i = (y * 1800 + x) * 4;
            [pic.rgba()[i], pic.rgba()[i + 1], pic.rgba()[i + 2]]
        };
        // The first bar (2021 Wins, series 1 blue) is filled in its colour at its middle.
        let Some(Prim::Rect { x, y, w, h, .. }) = prims.iter().find(|p| matches!(p, Prim::Rect { .. }))
        else {
            panic!()
        };
        assert_eq!(
            px(((x + w / 2.0) * SCALE) as usize, ((y + h / 2.0) * SCALE) as usize),
            [0x25, 0x7d, 0xe0]
        );
        // Words are drawn: dark pixels where the legend's first name is.
        let dark = (16 * 3..24 * 3)
            .flat_map(|yy| (66 * 3..100 * 3).map(move |xx| (xx, yy)))
            .filter(|(xx, yy)| px(*xx, *yy)[0] < 120)
            .count();
        assert!(dark > 20, "legend text drawn ({dark} dark pixels)");
        // Missing table: a reason, never a guessed chart.
        let body = json!({ "type": "doc", "content": [node] });
        assert!(picture(&body, &body["content"][0])
            .expect_err("no table")
            .contains("no longer"));
    }
}
