//! Plain text and Markdown.

use crate::model::{Block, Doc, PKind, Run};

fn plain_runs(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        if r.line_break {
            s.push('\n');
        } else if let Some(n) = r.note.or(r.endnote) {
            s.push_str(&format!("[{}]", r.label.clone().unwrap_or_else(|| n.to_string())));
        } else if let Some(latex) = &r.math {
            s.push_str(&crate::mathcode::md_inline(latex));
        } else {
            s.push_str(&r.text);
        }
    }
    s
}

/// Plain text: paragraphs separated by blank lines; page breaks as a form feed line.
pub fn plain(doc: &Doc) -> String {
    let mut out: Vec<String> = Vec::new();
    for b in &doc.blocks {
        match b {
            Block::P(p) => {
                let t = plain_runs(&p.runs);
                let pad = "    ".repeat(p.indent as usize);
                out.push(match &p.kind {
                    PKind::ListItem(m) => format!("{pad}{} {t}", m.marker),
                    _ => format!("{pad}{t}"),
                });
            }
            Block::Table(t) => {
                let rows: Vec<String> = t
                    .rows
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(|c| plain_runs(&c.runs).replace('\n', " "))
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect();
                out.push(rows.join("\n"));
            }
            // A text box: its paragraphs between rules, so the box can still be seen in plain text.
            Block::TextBox { paras, .. } => {
                let mut l = vec!["----".to_string()];
                l.extend(paras.iter().map(|p| plain_runs(p)));
                l.push("----".into());
                out.push(l.join("\n"));
            }
            Block::Image { alt, .. } => out.push(format!(
                "[Image: {}]",
                if alt.is_empty() { "no description" } else { alt }
            )),
            Block::PageBreak => out.push("\u{000C}".into()),
            Block::Rule => out.push("* * *".into()),
            Block::Equation { latex, number } => {
                out.push(crate::mathcode::plain_equation(latex, number.as_deref()))
            }
            Block::Code(c) => out.push(crate::mathcode::plain_code(c)),
            Block::SectionBreak(_) | Block::Endnotes | Block::SectionEndnotes(_) => {}
            Block::Index(x) => {
                let mut l: Vec<String> = x.title.iter().cloned().collect();
                l.push(index_lines(x, "", "    "));
                out.push(l.join("\n"));
            }
            Block::Toc(t) => {
                let mut l: Vec<String> = t.title.iter().cloned().collect();
                for e in &t.entries {
                    l.push(format!(
                        "{}{}  {}",
                        "    ".repeat(e.level.saturating_sub(1) as usize),
                        e.text,
                        e.page
                    ));
                }
                out.push(l.join("\n"));
            }
        }
    }
    if !doc.notes.is_empty() {
        out.push("Notes".into());
        for (i, n) in doc.notes.iter().enumerate() {
            out.push(format!("{}. {}", doc.footnote_label(i as u32 + 1), plain_runs(n)));
        }
    }
    let mut s = out.join("\n\n");
    s.push('\n');
    s
}

fn md_escape(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        if matches!(c, '*' | '_' | '`' | '[' | ']' | '<' | '>' | '\\' | '#') {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

fn md_runs(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        if r.line_break {
            s.push_str("  \n");
            continue;
        }
        if let Some(n) = r.note {
            s.push_str(&format!("[^{n}]"));
            continue;
        }
        if let Some(n) = r.endnote {
            // Endnotes are printed where they are collected, under "Notes" (ADR-0072).
            s.push_str(&format!(
                "<sup>{}</sup>",
                r.label.clone().unwrap_or_else(|| n.to_string())
            ));
            continue;
        }
        if let Some(latex) = &r.math {
            s.push_str(&crate::mathcode::md_inline(latex));
            continue;
        }
        if r.text.is_empty() {
            continue;
        }
        if let Some(href) = &r.link {
            let core = if r.text == *href {
                format!("<{href}>")
            } else {
                format!("[{}]({href})", md_escape(&r.text))
            };
            s.push_str(&core);
            continue;
        }
        if let Some(a) = &r.anchor {
            s.push_str(&format!("[{}](#{a})", md_escape(&r.text)));
            continue;
        }
        // Keep surrounding spaces outside the markers.
        let t = md_escape(&r.text);
        let lead = t.len() - t.trim_start().len();
        let trail = t.len() - t.trim_end().len();
        let core = t.trim();
        let mut m = core.to_string();
        if !core.is_empty() {
            if r.italic {
                m = format!("*{m}*");
            }
            if r.bold {
                m = format!("**{m}**");
            }
            if r.underline {
                m = format!("<u>{m}</u>");
            }
            if r.strike {
                m = format!("~~{m}~~");
            }
            match r.vert {
                crate::model::Vert::Super => m = format!("<sup>{m}</sup>"),
                crate::model::Vert::Sub => m = format!("<sub>{m}</sub>"),
                crate::model::Vert::Base => {}
            }
        }
        s.push_str(&t[..lead]);
        s.push_str(&m);
        s.push_str(&t[t.len() - trail..]);
    }
    s
}

/// Markdown (CommonMark with footnotes and pipe tables).
pub fn markdown(doc: &Doc) -> String {
    let mut out: Vec<String> = Vec::new();
    for b in &doc.blocks {
        match b {
            Block::P(p) => {
                let t = md_runs(&p.runs);
                let pad = "    ".repeat(p.indent.saturating_sub(1) as usize);
                out.push(match &p.kind {
                    PKind::Heading(l) => {
                        format!(
                            "{} {}",
                            "#".repeat((*l as usize + 1).min(6)),
                            md_runs(&strip(&p.runs))
                        )
                    }
                    PKind::RefHeading => format!("## {}", md_runs(&strip(&p.runs))),
                    PKind::Front if p.style == "title" && out.iter().all(|s| s.trim().is_empty()) => {
                        format!("# {}", md_runs(&strip(&p.runs)))
                    }
                    PKind::ListItem(m) if !m.ordered => format!("{pad}- {t}"),
                    PKind::ListItem(m) if m.level == 0 => format!("{pad}{} {t}", m.marker),
                    // Markdown numbers nested lists itself; "a." is not list syntax.
                    PKind::ListItem(_) => format!("{pad}1. {t}"),
                    PKind::Quote if p.indent > 0 => format!("> {t}"),
                    // A caption's own marks (bold label, italic title) carry its look.
                    _ => t,
                });
            }
            Block::Table(t) => {
                let cols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
                // (Spanning cells are written once; Markdown tables have no spans.)
                let mut lines = Vec::new();
                for (i, r) in t.rows.iter().enumerate() {
                    let mut cells: Vec<String> = r
                        .iter()
                        .map(|c| md_runs(&c.runs).replace("  \n", " ").replace('|', "\\|"))
                        .collect();
                    cells.resize(cols, String::new());
                    lines.push(format!("| {} |", cells.join(" | ")));
                    if i == 0 {
                        lines.push(format!("|{}", " --- |".repeat(cols)));
                    }
                }
                out.push(lines.join("\n"));
            }
            Block::Image { asset_id, alt, .. } => {
                out.push(format!("![{}](assets/{asset_id})", md_escape(alt)))
            }
            // A text box as a quotation block: Markdown has no boxes, and this keeps it apart.
            Block::TextBox { paras, .. } => out.push(
                paras
                    .iter()
                    .map(|p| format!("> {}", md_runs(p)))
                    .collect::<Vec<_>>()
                    .join("\n>\n"),
            ),
            Block::PageBreak | Block::SectionBreak(_) | Block::Endnotes | Block::SectionEndnotes(_) => {}
            Block::Index(x) => {
                let mut l: Vec<String> = x
                    .title
                    .iter()
                    .map(|t| format!("**{}**\n", md_escape(t)))
                    .collect();
                l.push(index_lines(x, "- ", "  - "));
                out.push(l.join("\n"));
            }
            Block::Rule => out.push("---".into()),
            Block::Equation { latex, number } => {
                out.push(crate::mathcode::md_equation(latex, number.as_deref()))
            }
            Block::Code(c) => out.push(crate::mathcode::md_code(c)),
            Block::Toc(t) => {
                let mut l: Vec<String> = t
                    .title
                    .iter()
                    .map(|x| format!("**{}**\n", md_escape(x)))
                    .collect();
                for e in &t.entries {
                    l.push(format!(
                        "{}- [{}](#{})",
                        "  ".repeat(e.level.saturating_sub(1) as usize),
                        md_escape(&e.text),
                        e.target
                    ));
                }
                out.push(l.join("\n"));
            }
        }
    }
    // Drop empty paragraphs (title-page spacing).
    out.retain(|s| !s.trim().is_empty());
    for (i, n) in doc.notes.iter().enumerate() {
        out.push(format!("[^{}]: {}", i + 1, md_runs(n)));
    }
    let mut s = out.join("\n\n");
    s.push('\n');
    s
}

/// An index's lines: each term with its pages ("Photosynthesis, 3, 7"), subentries indented.
fn index_lines(x: &crate::model::Index, main: &str, sub: &str) -> String {
    if x.entries.is_empty() {
        return format!("{main}No index entries yet.");
    }
    x.grouped()
        .into_iter()
        .map(|(letter, e)| match (letter, e) {
            (Some(l), _) => format!("{main}{l}"),
            (None, Some(e)) => {
                let lead = if e.sub.is_some() { sub } else { main };
                let words: String = x.line_runs(e).iter().map(|r| r.text.as_str()).collect();
                format!("{lead}{words}")
            }
            (None, None) => String::new(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Headings and title lines are bold by layout; Markdown marks them by syntax instead.
fn strip(runs: &[Run]) -> Vec<Run> {
    runs.iter()
        .map(|r| Run {
            bold: false,
            ..r.clone()
        })
        .collect()
}
