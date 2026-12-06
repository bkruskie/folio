//! A standalone HTML page: the paper's named styles as CSS classes and each paragraph's own
//! formatting inline; sections as pages of their size with their columns, headers and footers;
//! character formatting, tables with spans, shading and borders, rules, contents lists with
//! links, internal links; images inline as data URIs.

use std::collections::BTreeMap;

use crate::img;
use crate::model::{
    fill_fields, format_number, Block, Borders, Doc, FontFamily, HAlign, PKind, Para, Run, Section, Start,
    Style, Table, TextAlign, VAlign, Vert, Wrap,
};
use crate::{placeholder, Asset, Assets};

/// A picture's place and size as CSS (ADR-0074): square wrap floats it so the words flow
/// beside it; in line and top-and-bottom put it on its own lines at its side.
fn picture_style(l: &crate::model::PictureLayout) -> String {
    let width = l
        .width_pct
        .map_or("max-width:100%".to_string(), |p| format!("width:{p}%"));
    let place = match (l.wrap, l.align) {
        (Wrap::Square, HAlign::Left) => "float:left;margin:0 1em 0.5em 0",
        (Wrap::Square, HAlign::Right) => "float:right;margin:0 0 0.5em 1em",
        (_, HAlign::Left) => "display:block;margin:0.5em auto 0.5em 0",
        (_, HAlign::Right) => "display:block;margin:0.5em 0 0.5em auto",
        (_, HAlign::Center) => "display:block;margin:0.5em auto",
    };
    format!("{width};{place}")
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

fn family_css(f: FontFamily) -> &'static str {
    match f {
        FontFamily::Times => "'Times New Roman','Liberation Serif',Tinos,Times,serif",
        FontFamily::SourceSerif => "'Source Serif 4','Source Serif Pro',Georgia,serif",
        FontFamily::Arial => "Arial,'Liberation Sans',Arimo,Helvetica,sans-serif",
        FontFamily::Courier => "'Courier New','Liberation Mono',Cousine,monospace",
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn pt(tw: i32) -> f64 {
    tw as f64 / 20.0
}

pub fn runs(rs: &[Run]) -> String {
    let mut s = String::new();
    for (i, r) in rs.iter().enumerate() {
        let before = s.len();
        run_html(r, &mut s);
        // Commented words (ADR-0066): marked, and numbered where the comment's words end.
        if !r.comments.is_empty() && s.len() > before {
            let inner = s.split_off(before);
            s.push_str(&format!(
                "<mark class=\"fo-c\" data-comments=\"{}\">{inner}</mark>",
                r.comments
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        for n in &r.comments {
            let continues = rs.get(i + 1).is_some_and(|x| x.comments.contains(n));
            if !continues {
                s.push_str(&format!(
                    "<sup class=\"fo-cref\"><a href=\"#comment-{n}\" id=\"cref-{n}\" aria-label=\"Comment {n}\">[{n}]</a></sup>"
                ));
            }
        }
    }
    s
}

fn run_html(r: &Run, s: &mut String) {
    {
        if r.line_break {
            s.push_str("<br>");
            return;
        }
        if let Some(n) = r.note {
            let l = esc(r.label.as_deref().unwrap_or(&n.to_string()));
            s.push_str(&format!(
                "<sup><a href=\"#note-{n}\" id=\"ref-{n}\">{l}</a></sup>"
            ));
            return;
        }
        if let Some(n) = r.endnote {
            let l = esc(r.label.as_deref().unwrap_or(&n.to_string()));
            s.push_str(&format!(
                "<sup><a href=\"#endnote-{n}\" id=\"endref-{n}\" class=\"fo-endref\">{l}</a></sup>"
            ));
            return;
        }
        if let Some(d) = &r.dest {
            // An index entry: the place the index's page numbers link to.
            s.push_str(&format!("<a id=\"{}\"></a>", esc(d)));
            return;
        }
        if let Some(latex) = &r.math {
            s.push_str(&crate::mathcode::html_inline(latex));
            return;
        }
        let mut t = esc(&r.text).replace('\t', "<span class=\"tab\"></span>");
        if r.italic {
            t = format!("<em>{t}</em>");
        }
        if r.bold {
            t = format!("<strong>{t}</strong>");
        }
        if r.underline {
            t = format!("<u>{t}</u>");
        }
        if r.strike {
            t = format!("<s>{t}</s>");
        }
        match r.vert {
            Vert::Super => t = format!("<sup>{t}</sup>"),
            Vert::Sub => t = format!("<sub>{t}</sub>"),
            Vert::Base => {}
        }
        let mut css = Vec::new();
        if let Some(f) = r.font {
            css.push(format!("font-family:{}", family_css(f)));
        }
        if let Some(z) = r.size {
            css.push(format!("font-size:{}pt", z as f64 / 2.0));
        }
        if let Some(c) = r.color {
            css.push(format!("color:{}", hex(c)));
        }
        if let Some(h) = r.highlight {
            css.push(format!("background:{}", hex(h)));
        }
        if r.small_caps {
            css.push("font-variant:small-caps".into());
        }
        if !css.is_empty() {
            t = format!("<span style=\"{}\">{t}</span>", css.join(";"));
        }
        if let Some(href) = &r.link {
            t = format!("<a href=\"{}\">{t}</a>", esc(href));
        } else if let Some(a) = &r.anchor {
            t = format!("<a href=\"#{}\">{t}</a>", esc(a));
        }
        s.push_str(&t);
    }
}

/// A comment as a margin note beside the paragraph its words are in.
fn margin_note(c: &crate::model::CommentNote) -> String {
    let kind = c
        .kind
        .as_ref()
        .map(|k| format!(" \u{b7} {}", esc(k)))
        .unwrap_or_default();
    let mut out = format!(
        "<aside class=\"fo-note\" id=\"comment-{n}\" role=\"note\" aria-label=\"Comment {n} by {a}\" style=\"border-color:{c};background:{bg}\">\
         <p class=\"fo-note-head\"><a href=\"#cref-{n}\">Comment [{n}]</a> {a}{kind} <span class=\"fo-note-date\">{d}</span></p><p>{t}</p>",
        n = c.number,
        a = esc(&c.author),
        c = hex(c.color),
        bg = hex(mix(c.color, 0.12)),
        d = crate::model::date_label(c.at_ms),
        t = esc(&c.text).replace('\n', "<br>"),
    );
    for r in &c.replies {
        out.push_str(&format!(
            "<p class=\"fo-note-reply\"><strong>{}</strong> <span class=\"fo-note-date\">{}</span><br>{}</p>",
            esc(&r.author),
            crate::model::date_label(r.at_ms),
            esc(&r.text).replace('\n', "<br>")
        ));
    }
    out.push_str("</aside>\n");
    out
}

/// A colour mixed with white (`k` of the colour).
fn mix(c: [u8; 3], k: f64) -> [u8; 3] {
    let m = |v: u8| (255.0 - (255.0 - v as f64) * k).round().clamp(0.0, 255.0) as u8;
    [m(c[0]), m(c[1]), m(c[2])]
}

/// The margin-note layout, only in an export with comments.
const NOTES_CSS: &str = "body.fo-commented{padding-right:17em}
mark.fo-c{background:#fbf0c9;color:inherit;padding:0 .05em}
.fo-cref{font-size:.7em;font-family:Arial,sans-serif}.fo-cref a{color:#5a4a1a}
aside.fo-note{float:right;clear:right;width:14em;margin:0 -16.5em .6em 0;padding:.4em .6em;border:1px solid;border-radius:4px;
font:9pt/1.35 Arial,sans-serif;color:#222;text-indent:0;text-align:left;box-sizing:border-box}
aside.fo-note p{margin:0 0 .3em;text-indent:0}.fo-note-head a{color:#222;font-weight:bold}
.fo-note-date{color:#555}.fo-note-reply{padding-left:.8em;border-left:2px solid rgba(0,0,0,.15)}
@media print{body.fo-commented{padding-right:0}aside.fo-note{margin-right:0}}";

fn align_css(a: TextAlign) -> &'static str {
    match a {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
        TextAlign::Justify => "justify",
    }
}

fn style_css(s: &Style) -> String {
    format!(
        "font-family:{};font-size:{}pt;font-weight:{};font-style:{};{}{}color:{};text-align:{};line-height:{};margin:{}pt {}pt {}pt {}pt;text-indent:{}pt;{}",
        family_css(s.font),
        s.size as f64 / 2.0,
        if s.bold { "bold" } else { "normal" },
        if s.italic { "italic" } else { "normal" },
        if s.underline { "text-decoration:underline;" } else { "" },
        if s.small_caps { "font-variant:small-caps;" } else { "" },
        hex(s.color),
        align_css(s.align),
        // Word's single line for these faces is 1.15 times the size.
        (s.line as f64 / 240.0 * 1.15 * 1000.0).round() / 1000.0,
        pt(s.before),
        pt(s.right),
        pt(s.after),
        pt(s.left),
        pt(s.first),
        if s.keep_next { "break-after:avoid;" } else { "" },
    )
}

/// The paragraph's own formatting as inline CSS.
fn own_css(p: &Para) -> String {
    let f = &p.fmt;
    let mut c = Vec::new();
    if let Some(a) = f.align {
        c.push(format!("text-align:{}", align_css(a)));
    }
    if let Some(l) = f.line {
        c.push(format!(
            "line-height:{}",
            (l as f64 / 240.0 * 1.15 * 1000.0).round() / 1000.0
        ));
    }
    if let Some(b) = f.before {
        c.push(format!("margin-top:{}pt", pt(b)));
    }
    if let Some(a) = f.after {
        c.push(format!("margin-bottom:{}pt", pt(a)));
    }
    if let Some(l) = f.left {
        c.push(format!("margin-left:{}pt", pt(l)));
    }
    if let Some(r) = f.right {
        c.push(format!("margin-right:{}pt", pt(r)));
    }
    if let Some(x) = f.first {
        c.push(format!("text-indent:{}pt", pt(x)));
    }
    if f.page_break_before == Some(true) {
        c.push("break-before:page".into());
    }
    if f.keep_next == Some(true) {
        c.push("break-after:avoid".into());
    }
    if f.no_hyphen == Some(true) {
        c.push("hyphens:manual;-webkit-hyphens:manual".into());
    }
    if c.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", c.join(";"))
    }
}

const CSS: &str = "body{background:#f6f1e7;margin:0;padding:2rem 0;color:#1f1d1a}
.page{background:#fffdf8;margin:0 auto 2rem;box-shadow:0 1px 3px rgba(0,0,0,.12);box-sizing:border-box;display:flex;flex-direction:column}
.page .body{flex:1}
p,h1,h2,h3,h4,h5,h6{margin:0}
.tab{display:inline-block;width:.5in}
table{border-collapse:collapse;margin:1em 0;line-height:1.4;width:100%}
td,th{padding:.25em .5em;text-align:left;vertical-align:top}
table.academic{border-top:1px solid #000;border-bottom:1px solid #000}
table.academic th{border-bottom:1px solid #000}
table.academic td{border-top:.5px solid #6b655c}
table.all td,table.all th{border:.5px solid #000}
table.outer{border:1px solid #000}
table.horizontal{border-top:.5px solid #000;border-bottom:.5px solid #000}
table.horizontal td,table.horizontal th{border-bottom:.5px solid #000}
hr{border:0;border-top:1px solid #555;margin:.5em 0}
nav.toc ul{list-style:none;padding-left:0;margin:0}
nav.toc li{line-height:2}
nav.toc a{color:inherit;text-decoration:none}
img{max-width:100%;height:auto;display:block;margin:1em auto}
.notes{border-top:1px solid #c9bfae;margin-top:2em;padding-top:1em}
.hf{display:grid;grid-template-columns:1fr auto 1fr;gap:.5em;font-size:12pt}
.hf .c{text-align:center}.hf .r{text-align:right}
@media print{body{background:none;padding:0}.page{box-shadow:none;margin:0}.page+.page{break-before:page}}";

fn table_html(t: &Table) -> String {
    let class = match t.borders {
        Borders::Academic => "academic",
        Borders::All => "all",
        Borders::Outer => "outer",
        Borders::Horizontal => "horizontal",
        Borders::None => "none",
    };
    let id = t
        .seg
        .as_ref()
        .map(|s| format!(" id=\"{}\"", esc(s)))
        .unwrap_or_default();
    let mut x = format!("<table class=\"{class}\"{id}>\n");
    let total: u32 = t.widths.iter().sum();
    if total > 0 && t.widths.len() == t.columns() {
        x.push_str("<colgroup>");
        for w in &t.widths {
            x.push_str(&format!(
                "<col style=\"width:{:.1}%\">",
                *w as f64 * 100.0 / total as f64
            ));
        }
        x.push_str("</colgroup>\n");
    }
    for (i, row) in t.rows.iter().enumerate() {
        let head = t.header.get(i).copied().unwrap_or(false);
        x.push_str("<tr>");
        for c in row {
            let tag = if head || c.header { "th" } else { "td" };
            let mut attrs = String::new();
            if c.colspan > 1 {
                attrs.push_str(&format!(" colspan=\"{}\"", c.colspan));
            }
            if c.rowspan > 1 {
                attrs.push_str(&format!(" rowspan=\"{}\"", c.rowspan));
            }
            let mut css = Vec::new();
            if c.align != TextAlign::Left {
                css.push(format!("text-align:{}", align_css(c.align)));
            }
            match c.valign {
                VAlign::Top => {}
                VAlign::Middle => css.push("vertical-align:middle".into()),
                VAlign::Bottom => css.push("vertical-align:bottom".into()),
            }
            if let Some(s) = c.shade {
                css.push(format!("background:{}", hex(s)));
            }
            if t.borders != Borders::Academic && t.borders != Borders::None && t.border_color != [0, 0, 0] {
                css.push(format!("border-color:{}", hex(t.border_color)));
            }
            if !css.is_empty() {
                attrs.push_str(&format!(" style=\"{}\"", css.join(";")));
            }
            x.push_str(&format!("<{tag}{attrs}>{}</{tag}>", runs(&c.runs)));
        }
        x.push_str("</tr>\n");
    }
    x.push_str("</table>\n");
    x
}

fn list_type(style: &str) -> &'static str {
    match style {
        "circle" => "circle",
        "square" => "square",
        "dash" => "'\u{2013}  '",
        "lowerAlpha" | "lowerAlphaParen" => "lower-alpha",
        "upperAlpha" => "upper-alpha",
        "lowerRoman" | "lowerRomanParen" => "lower-roman",
        "upperRoman" => "upper-roman",
        "decimal" | "decimalParen" | "outline" => "decimal",
        _ => "disc",
    }
}

/// A page being written: its section, its body and its page number.
struct PageHtml {
    sec: usize,
    first_of_section: bool,
    number: u64,
    /// Bands of content, each in its section's columns.
    bands: Vec<(usize, String)>,
}

pub fn write(doc: &Doc, assets: &Assets) -> String {
    let mut pages: Vec<PageHtml> = vec![PageHtml {
        sec: 0,
        first_of_section: true,
        number: doc.sections.first().and_then(|s| s.number_start).unwrap_or(1) as u64,
        bands: vec![(0, String::new())],
    }];
    let mut list_open: Option<(bool, String)> = None;
    let close_list = |cur: &mut String, open: &mut Option<(bool, String)>| {
        if let Some((o, _)) = open.take() {
            cur.push_str(if o { "</ol>\n" } else { "</ul>\n" });
        }
    };
    let mut sec = 0usize;
    for b in &doc.blocks {
        let is_item = matches!(b, Block::P(p) if matches!(p.kind, PKind::ListItem(_)));
        {
            let cur = &mut pages.last_mut().expect("page").bands.last_mut().expect("band").1;
            if !is_item {
                close_list(cur, &mut list_open);
            }
        }
        match b {
            Block::PageBreak => {
                let n = pages.last().map(|p| p.number + 1).unwrap_or(1);
                pages.push(PageHtml {
                    sec,
                    first_of_section: false,
                    number: n,
                    bands: vec![(sec, String::new())],
                });
            }
            Block::SectionBreak(k) => {
                sec = *k;
                let s = &doc.sections[sec];
                if s.start == Start::Continuous {
                    pages.last_mut().expect("page").bands.push((sec, String::new()));
                } else {
                    let n = s
                        .number_start
                        .map(u64::from)
                        .unwrap_or_else(|| pages.last().map(|p| p.number + 1).unwrap_or(1));
                    pages.push(PageHtml {
                        sec,
                        first_of_section: true,
                        number: n,
                        bands: vec![(sec, String::new())],
                    });
                }
            }
            _ => {}
        }
        let cur = &mut pages.last_mut().expect("page").bands.last_mut().expect("band").1;
        match b {
            Block::P(p) => {
                // Margin notes for the comments whose words begin in this paragraph (ADR-0066).
                let mut seen: Vec<u32> = Vec::new();
                for r in &p.runs {
                    for n in &r.comments {
                        if !seen.contains(n) {
                            seen.push(*n);
                        }
                    }
                }
                for n in seen {
                    if let Some(c) = doc.comments.iter().find(|c| c.number == n && !c.resolved) {
                        cur.push_str(&margin_note(c));
                    }
                }
                let inner = runs(&p.runs);
                let class = format!("s-{}", p.style);
                let own = own_css(p);
                let id = p
                    .bookmark
                    .iter()
                    .chain(p.seg.iter())
                    .next()
                    .map(|s| format!(" id=\"{}\"", esc(s)))
                    .unwrap_or_default();
                // A second name (the segment id when a bookmark is named) is an empty anchor.
                let extra_anchor = match (&p.bookmark, &p.seg) {
                    (Some(_), Some(s)) => format!("<a id=\"{}\"></a>", esc(s)),
                    _ => String::new(),
                };
                match &p.kind {
                    PKind::Heading(l) => cur.push_str(&format!(
                        "<h{l} class=\"{class}\"{id}{own}>{extra_anchor}{inner}</h{l}>\n"
                    )),
                    PKind::ListItem(m) => {
                        let ordered = m.ordered;
                        if list_open.as_ref() != Some(&(ordered, m.style.clone())) {
                            close_list(cur, &mut list_open);
                            let start = if ordered && m.start != 1 {
                                format!(" start=\"{}\"", m.start)
                            } else {
                                String::new()
                            };
                            cur.push_str(&format!(
                                "<{}{start} style=\"list-style-type:{}\">\n",
                                if ordered { "ol" } else { "ul" },
                                list_type(&m.style)
                            ));
                            list_open = Some((ordered, m.style.clone()));
                        }
                        cur.push_str(&format!("<li class=\"{class}\"{id}>{extra_anchor}{inner}</li>\n"));
                    }
                    PKind::Front if p.runs.is_empty() => {
                        cur.push_str(&format!("<p class=\"{class}\"{own}>&nbsp;</p>\n"))
                    }
                    _ => cur.push_str(&format!(
                        "<p class=\"{class}\"{id}{own}>{extra_anchor}{inner}</p>\n"
                    )),
                }
            }
            Block::Table(t) => cur.push_str(&table_html(t)),
            Block::Rule => cur.push_str("<hr>\n"),
            Block::Index(x) => {
                cur.push_str("<nav class=\"fo-index\" aria-label=\"Index\">\n");
                for p in x.paras() {
                    let tag = if p.style == "title" { "s-title" } else { "s-toc" };
                    cur.push_str(&format!(
                        "<p class=\"{tag}\"{}>{}</p>\n",
                        own_css(&p),
                        runs(&p.runs)
                    ));
                }
                cur.push_str("</nav>\n");
            }
            // Expanded into "Notes" before the page is written (`Doc::expand_endnotes`).
            Block::Endnotes | Block::SectionEndnotes(_) => {}
            Block::Toc(t) => {
                cur.push_str("<nav class=\"toc\">\n");
                if let Some(title) = &t.title {
                    cur.push_str(&format!("<p class=\"s-title\">{}</p>\n", esc(title)));
                }
                cur.push_str("<ul>\n");
                for e in &t.entries {
                    cur.push_str(&format!(
                        "<li style=\"padding-left:{}em\"><a href=\"#{}\">{}</a></li>\n",
                        (e.level.saturating_sub(1)) as f64 * 1.5,
                        esc(&e.target),
                        esc(&e.text)
                    ));
                }
                if t.entries.is_empty() {
                    cur.push_str("<li>None yet.</li>\n");
                }
                cur.push_str("</ul></nav>\n");
            }
            Block::TextBox { paras, .. } => {
                cur.push_str("<div class=\"textbox\" style=\"border:1px solid #000;padding:0.5em 0.75em;margin:0.5em 0\">\n");
                for p in paras {
                    cur.push_str(&format!("<p style=\"text-indent:0;margin:0\">{}</p>\n", runs(p)));
                }
                cur.push_str("</div>\n");
            }
            Block::Image {
                asset_id,
                alt,
                layout,
            } => match assets.get(asset_id).and_then(Asset::picture) {
                Some(a) => cur.push_str(&format!(
                    "<img src=\"data:image/png;base64,{}\" alt=\"{}\" style=\"{}\">\n",
                    img::base64(&img::shown(a, layout).to_png()),
                    esc(alt),
                    picture_style(layout)
                )),
                None => cur.push_str(&format!(
                    "<p class=\"s-normal\" style=\"text-align:center;text-indent:0\">{}</p>\n",
                    esc(&placeholder(assets, asset_id, alt))
                )),
            },
            Block::PageBreak | Block::SectionBreak(_) => {}
            Block::Equation { latex, number } => {
                cur.push_str(&crate::mathcode::html_equation(latex, number.as_deref()))
            }
            Block::Code(c) => cur.push_str(&crate::mathcode::html_code(c)),
        }
    }
    if let Some(cur) = pages.last_mut().and_then(|p| p.bands.last_mut()) {
        close_list(&mut cur.1, &mut list_open);
    }
    if !doc.notes.is_empty() {
        let cur = &mut pages.last_mut().expect("page").bands.last_mut().expect("band").1;
        cur.push_str(&format!(
            "<section class=\"notes\"><h2>Notes</h2>\n<ol style=\"list-style-type:{}\">\n",
            match doc.footnote_format {
                crate::model::NumberFormat::Decimal => "decimal",
                crate::model::NumberFormat::LowerRoman => "lower-roman",
                crate::model::NumberFormat::UpperRoman => "upper-roman",
                crate::model::NumberFormat::LowerLetter => "lower-alpha",
                crate::model::NumberFormat::UpperLetter => "upper-alpha",
            }
        ));
        for (i, n) in doc.notes.iter().enumerate() {
            let k = i + 1;
            cur.push_str(&format!(
                "<li id=\"note-{k}\">{} <a href=\"#ref-{k}\">\u{21A9}</a></li>\n",
                runs(n)
            ));
        }
        cur.push_str("</ol></section>\n");
    }
    let mut styles = String::new();
    let mut by_id: BTreeMap<&String, &Style> = BTreeMap::new();
    for (k, s) in &doc.styles {
        by_id.insert(k, s);
    }
    for (k, s) in by_id {
        styles.push_str(&format!(".s-{k}{{{}}}\n", style_css(s)));
    }
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"generator\" content=\"Folio\">\n<title>{}</title>\n<style>\n{CSS}\n{styles}{}{}\n</style>\n</head>\n<body{}>\n",
        esc(doc.language.as_deref().unwrap_or("en")),
        esc(&doc.title),
        crate::mathcode::HTML_CSS,
        if doc.comments.is_empty() { "" } else { NOTES_CSS },
        if doc.comments.is_empty() { "" } else { " class=\"fo-commented\"" }
    );
    if doc.hyphenate {
        // Automatic hyphenation (the browser breaks words in the page's language).
        out = out.replacen("</style>", "body{hyphens:auto;-webkit-hyphens:auto}\n</style>", 1);
    }
    let total = pages.len().to_string();
    let normal_size = doc
        .styles
        .get("normal")
        .map(|s| s.size as f64 / 2.0)
        .unwrap_or(12.0);
    for p in &pages {
        let s: &Section = &doc.sections[p.sec];
        let (ml, mr) = s.margins(p.number as usize);
        let (hdr, ftr) = s.header_footer(p.first_of_section, p.number.is_multiple_of(2));
        let num = format_number(p.number, s.number_format);
        let hf = |h: &crate::model::HeaderFooterText| {
            if h.is_empty() {
                return String::new();
            }
            format!(
                "<div class=\"hf\" style=\"font-size:{normal_size}pt\"><span>{}</span><span class=\"c\">{}</span><span class=\"r\">{}</span></div>\n",
                esc(&fill_fields(&h.left, doc, &num, &total)),
                esc(&fill_fields(&h.center, doc, &num, &total)),
                esc(&fill_fields(&h.right, doc, &num, &total)),
            )
        };
        out.push_str(&format!(
            "<div class=\"page\" style=\"width:{}pt;min-height:{}pt;padding:0 {}pt 0 {}pt\">\n<div style=\"min-height:{}pt;display:flex;flex-direction:column;justify-content:center\">{}</div>\n<div class=\"body\">\n",
            s.width as f64 / 20.0,
            s.height as f64 / 20.0,
            mr as f64 / 20.0,
            ml as f64 / 20.0,
            s.top as f64 / 20.0,
            hf(hdr)
        ));
        for (bs, html) in &p.bands {
            let bsec = &doc.sections[*bs];
            if bsec.columns > 1 {
                out.push_str(&format!(
                    "<div style=\"column-count:{};column-gap:{}pt\">\n{html}</div>\n",
                    bsec.columns,
                    bsec.gap as f64 / 20.0
                ));
            } else {
                out.push_str(html);
            }
        }
        out.push_str(&format!(
            "</div>\n<div style=\"min-height:{}pt;display:flex;flex-direction:column;justify-content:center\">{}</div>\n</div>\n",
            s.bottom as f64 / 20.0,
            hf(ftr)
        ));
    }
    out.push_str("</body>\n</html>\n");
    out
}
