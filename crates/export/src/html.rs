//! A standalone HTML page: the paper's layout in CSS (Times 12 pt, double spacing, half-inch
//! indents, hanging references), images inline as data URIs.

use crate::img;
use crate::model::{Align, Block, Doc, PKind, Run};
use crate::Assets;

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

pub fn runs(rs: &[Run]) -> String {
    let mut s = String::new();
    for r in rs {
        if r.line_break {
            s.push_str("<br>");
            continue;
        }
        if let Some(n) = r.note {
            s.push_str(&format!(
                "<sup><a href=\"#note-{n}\" id=\"ref-{n}\">{n}</a></sup>"
            ));
            continue;
        }
        if let Some(latex) = &r.math {
            s.push_str(&crate::mathcode::html_inline(latex));
            continue;
        }
        let mut t = esc(&r.text);
        if r.italic {
            t = format!("<em>{t}</em>");
        }
        if r.bold {
            t = format!("<strong>{t}</strong>");
        }
        if r.underline {
            t = format!("<u>{t}</u>");
        }
        if let Some(href) = &r.link {
            t = format!("<a href=\"{}\">{t}</a>", esc(href));
        }
        s.push_str(&t);
    }
    s
}

const CSS: &str = "body{background:#f6f1e7;margin:0;padding:2rem 0;color:#1f1d1a}
.page{background:#fffdf8;max-width:6.5in;margin:0 auto 2rem;padding:1in;box-shadow:0 1px 3px rgba(0,0,0,.12);
font-family:'Times New Roman',Times,serif;font-size:12pt;line-height:2}
p{margin:0}
.body{text-indent:.5in}
.center{text-align:center}
.ref{padding-left:.5in;text-indent:-.5in}
.quote{padding-left:.5in}
.caption{margin:.25em 0}
h1,h2,h3{font-size:12pt;margin:0;font-weight:bold}
h1{text-align:center}
h3{font-style:italic}
table{border-collapse:collapse;margin:1em 0;line-height:1.4}
td,th{border-top:1px solid #6b655c;border-bottom:1px solid #6b655c;padding:.25em .5em;text-align:left;vertical-align:top}
img{max-width:100%;height:auto;display:block;margin:1em auto}
.notes{border-top:1px solid #c9bfae;margin-top:2em;padding-top:1em}
.header{display:flex;justify-content:flex-end;gap:.5em;font-size:12pt;margin:-.5in 0 .5in}
@media print{body{background:none;padding:0}.page{box-shadow:none;margin:0;padding:0;max-width:none}.page+.page{break-before:page}}";

pub fn write(doc: &Doc, assets: &Assets) -> String {
    let mut pages: Vec<String> = vec![String::new()];
    let mut list_open: Option<bool> = None;
    let close_list = |cur: &mut String, open: &mut Option<bool>| {
        if let Some(o) = open.take() {
            cur.push_str(if o { "</ol>\n" } else { "</ul>\n" });
        }
    };
    for b in &doc.blocks {
        let cur = pages.last_mut().expect("a page");
        if !matches!(b, Block::P(p) if matches!(p.kind, PKind::ListItem(_))) {
            close_list(cur, &mut list_open);
        }
        match b {
            Block::P(p) => {
                let inner = runs(&p.runs);
                let center = if p.align == Align::Center { " center" } else { "" };
                let indent = if p.indent > 1 {
                    format!(" style=\"margin-left:{}in\"", (p.indent - 1) as f32 * 0.5)
                } else {
                    String::new()
                };
                match &p.kind {
                    PKind::Heading(l) => {
                        cur.push_str(&format!("<h{l}{indent}>{}</h{l}>\n", runs(&unbold(&p.runs))))
                    }
                    PKind::RefHeading => cur.push_str(&format!("<h1>{}</h1>\n", runs(&unbold(&p.runs)))),
                    PKind::ListItem(m) => {
                        let ordered = m.ordered;
                        if list_open != Some(ordered) {
                            close_list(cur, &mut list_open);
                            cur.push_str(if ordered { "<ol>\n" } else { "<ul>\n" });
                            list_open = Some(ordered);
                        }
                        cur.push_str(&format!("<li>{inner}</li>\n"));
                    }
                    PKind::Front if p.runs.is_empty() => cur.push_str("<p>&nbsp;</p>\n"),
                    PKind::Front => cur.push_str(&format!("<p class=\"front{center}\">{inner}</p>\n")),
                    PKind::Reference => cur.push_str(&format!("<p class=\"ref\">{inner}</p>\n")),
                    PKind::Quote => cur.push_str(&format!("<p class=\"quote\"{indent}>{inner}</p>\n")),
                    PKind::Caption => cur.push_str(&format!("<p class=\"caption\">{inner}</p>\n")),
                    PKind::Body => cur.push_str(&format!("<p class=\"body{center}\"{indent}>{inner}</p>\n")),
                }
            }
            Block::Table(t) => {
                cur.push_str("<table>\n");
                for (i, row) in t.rows.iter().enumerate() {
                    let tag = if t.header.get(i).copied().unwrap_or(false) {
                        "th"
                    } else {
                        "td"
                    };
                    cur.push_str("<tr>");
                    for c in row {
                        cur.push_str(&format!("<{tag}>{}</{tag}>", runs(c)));
                    }
                    cur.push_str("</tr>\n");
                }
                cur.push_str("</table>\n");
            }
            Block::Image { asset_id, alt } => match assets.get(asset_id) {
                Some(a) => cur.push_str(&format!(
                    "<img src=\"data:{};base64,{}\" alt=\"{}\">\n",
                    esc(&a.media_type),
                    img::base64(&a.bytes),
                    esc(alt)
                )),
                None => cur.push_str(&format!(
                    "<p class=\"center\">[Image not available: {}]</p>\n",
                    esc(alt)
                )),
            },
            Block::PageBreak => pages.push(String::new()),
            Block::Equation { latex, number } => {
                cur.push_str(&crate::mathcode::html_equation(latex, number.as_deref()))
            }
            Block::Code(c) => cur.push_str(&crate::mathcode::html_code(c)),
        }
    }
    if let Some(cur) = pages.last_mut() {
        close_list(cur, &mut list_open);
    }
    if !doc.notes.is_empty() {
        let cur = pages.last_mut().expect("a page");
        cur.push_str("<section class=\"notes\"><h2>Notes</h2>\n<ol>\n");
        for (i, n) in doc.notes.iter().enumerate() {
            let k = i + 1;
            cur.push_str(&format!(
                "<li id=\"note-{k}\">{} <a href=\"#ref-{k}\">\u{21A9}</a></li>\n",
                runs(n)
            ));
        }
        cur.push_str("</ol></section>\n");
    }
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"generator\" content=\"Folio\">\n<title>{}</title>\n<style>\n{CSS}\n{}\n</style>\n</head>\n<body>\n",
        esc(&doc.title),
        crate::mathcode::HTML_CSS
    );
    for (i, p) in pages.iter().enumerate() {
        let head = doc
            .header
            .as_deref()
            .map(|h| format!("{} ", esc(h)))
            .unwrap_or_default();
        out.push_str(&format!(
            "<div class=\"page\">\n<div class=\"header\">{head}{}</div>\n{p}</div>\n",
            i + 1
        ));
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn unbold(rs: &[Run]) -> Vec<Run> {
    rs.iter()
        .map(|r| Run {
            bold: false,
            ..r.clone()
        })
        .collect()
}
