//! Equations and code in every export (ADR-0049).
//!
//! * Display equations are numbered in order — (1), (2)… — unless the student turned numbering
//!   off for one or gave it a `\tag{…}`; a reference to a label prints its number, and a label
//!   that no numbered equation carries prints "(??)", as LaTeX does, never a guessed number.
//! * Code blocks with a caption are numbered "Listing 1", "Listing 2"…
//! * Word gets Office Math (an equation Word can edit), the web page MathML (with the LaTeX as an
//!   annotation), Markdown `$…$` / `$$…$$`, plain text the LaTeX. The PDF draws equations itself
//!   (see `pdf.rs`). LaTeX the exporter cannot read is printed as its source, marked, never
//!   dropped.

use std::collections::HashMap;

use serde_json::Value;

use crate::html::esc;
use crate::model::{Block, Code};

#[derive(Debug, Default, Clone)]
pub struct Numbers {
    /// Equation number by segment id.
    by_segment: HashMap<String, String>,
    /// Equation number by label.
    by_label: HashMap<String, String>,
    /// Listing label ("Listing 2", "Listing 1-2") by segment id.
    listings: HashMap<String, String>,
}

fn attr<'a>(n: &'a Value, k: &str) -> Option<&'a Value> {
    n.get("attrs").and_then(|a| a.get(k))
}

fn code_text(n: &Value) -> String {
    n.get("content")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(|t| t.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

impl Numbers {
    /// Number the body's display equations and captioned listings in document order.
    pub fn of(body: &Value) -> Self {
        let mut n = Numbers::default();
        let (mut eq, mut listing) = (0u32, 0u32);
        fn go(v: &Value, n: &mut Numbers, eq: &mut u32, listing: &mut u32) {
            let seg = attr(v, "segmentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            match v.get("type").and_then(Value::as_str) {
                Some("mathBlock") => {
                    let latex = attr(v, "latex").and_then(Value::as_str).unwrap_or("");
                    let parsed = math::parse(latex).ok();
                    let numbered = attr(v, "numbered").and_then(Value::as_bool).unwrap_or(true);
                    let tag = parsed.as_ref().and_then(|e| e.tag.clone());
                    let number = match (tag, numbered) {
                        (Some(t), _) => Some(format!("({t})")),
                        (None, true) => {
                            *eq += 1;
                            Some(format!("({eq})"))
                        }
                        (None, false) => None,
                    };
                    if let Some(num) = number {
                        n.by_segment.insert(seg, num.clone());
                        let label = attr(v, "label")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| parsed.and_then(|e| e.label));
                        if let Some(l) = label {
                            n.by_label.insert(l, num);
                        }
                    }
                }
                Some("codeBlock")
                    if attr(v, "caption")
                        .and_then(Value::as_str)
                        .is_some_and(|c| !c.trim().is_empty()) =>
                {
                    *listing += 1;
                    n.listings.insert(seg, format!("Listing {listing}"));
                }
                _ => {}
            }
            for k in v.get("content").and_then(Value::as_array).into_iter().flatten() {
                go(k, n, eq, listing);
            }
        }
        go(body, &mut n, &mut eq, &mut listing);
        n
    }

    /// A listing's label as numbered with the paper's caption numbering (chapters, wave 17).
    pub fn set_listing(&mut self, seg: &str, label: &str) {
        self.listings.insert(seg.to_string(), label.to_string());
    }

    /// The printed reference to an equation label: "(3)", or "(??)" when no numbered equation
    /// carries it.
    pub fn reference(&self, label: &str) -> String {
        self.by_label.get(label).cloned().unwrap_or_else(|| "(??)".into())
    }

    /// The layout block for a `mathBlock`, `codeBlock` or (expanded) `codeOutput` node.
    pub fn block(&self, n: &Value) -> Option<Block> {
        let seg = attr(n, "segmentId").and_then(Value::as_str).unwrap_or("");
        match n.get("type").and_then(Value::as_str)? {
            "mathBlock" => Some(Block::Equation {
                latex: attr(n, "latex").and_then(Value::as_str).unwrap_or("").to_string(),
                number: self.by_segment.get(seg).cloned(),
            }),
            "codeBlock" => {
                let caption = attr(n, "caption")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .map(str::to_string);
                Some(Block::Code(Code {
                    language: attr(n, "language")
                        .and_then(Value::as_str)
                        .unwrap_or("plain")
                        .to_string(),
                    code: code_text(n),
                    label: self.listings.get(seg).cloned(),
                    caption,
                    line_numbers: attr(n, "lineNumbers").and_then(Value::as_bool).unwrap_or(false),
                    output: false,
                }))
            }
            "codeOutput" => Some(Block::Code(Code {
                language: "output".into(),
                code: attr(n, "text").and_then(Value::as_str).unwrap_or("").to_string(),
                label: None,
                caption: None,
                line_numbers: false,
                output: true,
            })),
            _ => None,
        }
    }
}

/// The lines of a listing as printed: tabs as four spaces, no trailing empty line.
pub fn code_lines(code: &str) -> Vec<String> {
    let mut v: Vec<String> = code
        .replace('\t', "    ")
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    while v.len() > 1 && v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    v
}

const NOT_READ: &str = "[equation not converted: ";

// ---- Word -----------------------------------------------------------------------------------

const MONO: &str = "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>";

/// An inline equation in a Word paragraph.
pub fn docx_inline(latex: &str) -> String {
    match math::parse(latex) {
        Ok(eq) => math::omml(&eq),
        Err(_) => format!(
            "<w:r><w:rPr>{MONO}</w:rPr><w:t xml:space=\"preserve\">{}{}]</w:t></w:r>",
            NOT_READ,
            esc(latex)
        ),
    }
}

/// A display equation: centred on its own; numbered ones sit between a centre and a right tab
/// with the number at the right margin, as Word's own numbered equations do.
pub fn docx_equation(latex: &str, number: Option<&str>) -> String {
    let m = docx_inline(latex);
    match number {
        Some(n) => format!(
            "<w:p><w:pPr><w:tabs><w:tab w:val=\"center\" w:pos=\"4680\"/><w:tab w:val=\"right\" w:pos=\"9360\"/></w:tabs><w:ind w:firstLine=\"0\"/></w:pPr>\
             <w:r><w:tab/></w:r>{m}<w:r><w:tab/></w:r><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            esc(n)
        ),
        None if m.starts_with("<m:oMath>") => {
            format!("<w:p><m:oMathPara><m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr>{m}</m:oMathPara></w:p>")
        }
        None => format!("<w:p><w:pPr><w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/></w:pPr>{m}</w:p>"),
    }
}

/// A listing: "Listing N" in bold and the caption in italics above (as figures are labelled),
/// then one single-spaced Consolas paragraph per line, numbered when asked.
pub fn docx_code(c: &Code) -> String {
    let mut x = String::new();
    if let Some(l) = &c.label {
        x.push_str(&format!(
            "<w:p><w:pPr><w:keepNext/><w:ind w:firstLine=\"0\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            esc(l)
        ));
        if let Some(cap) = &c.caption {
            x.push_str(&format!(
                "<w:p><w:pPr><w:keepNext/><w:ind w:firstLine=\"0\"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                esc(cap)
            ));
        }
    }
    let lines = code_lines(&c.code);
    let width = lines.len().to_string().len();
    for (i, l) in lines.iter().enumerate() {
        let keep = if i + 1 < lines.len() { "<w:keepNext/>" } else { "" };
        let num = if c.line_numbers {
            format!("{:>width$}  ", i + 1)
        } else {
            String::new()
        };
        x.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"{}\"/>{keep}</w:pPr><w:r><w:t xml:space=\"preserve\">{}{}</w:t></w:r></w:p>",
            if c.output { "CodeOutput" } else { "Code" },
            esc(&num),
            esc(l)
        ));
    }
    x
}

/// Paragraph styles for code (added to `styles.xml`).
pub const DOCX_STYLES: &str = "<w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"360\" w:firstLine=\"0\"/></w:pPr><w:rPr>\
<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"CodeOutput\"><w:name w:val=\"Code Output\"/><w:basedOn w:val=\"Code\"/></w:style>";

// ---- Web page -------------------------------------------------------------------------------

pub fn html_inline(latex: &str) -> String {
    match math::parse(latex) {
        Ok(eq) => math::mathml(&eq, latex, false),
        Err(_) => format!("<code class=\"math-source\">${}$</code>", esc(latex)),
    }
}

pub fn html_equation(latex: &str, number: Option<&str>) -> String {
    let m = match math::parse(latex) {
        Ok(eq) => math::mathml(&eq, latex, true),
        Err(_) => format!("<code class=\"math-source\">$${}$$</code>", esc(latex)),
    };
    let n = number
        .map(|n| format!("<span class=\"eqno\">{}</span>", esc(n)))
        .unwrap_or_default();
    format!("<div class=\"equation\">{m}{n}</div>\n")
}

pub fn html_code(c: &Code) -> String {
    let mut x = String::from("<figure class=\"listing\">");
    if let Some(l) = &c.label {
        x.push_str(&format!("<figcaption><strong>{}</strong>", esc(l)));
        if let Some(cap) = &c.caption {
            x.push_str(&format!("<br><em>{}</em>", esc(cap)));
        }
        x.push_str("</figcaption>");
    }
    let class = if c.output {
        "output".to_string()
    } else {
        format!("language-{}", esc(&c.language))
    };
    x.push_str(&format!("<pre><code class=\"{class}\">"));
    let lines = code_lines(&c.code);
    for (i, l) in lines.iter().enumerate() {
        if c.line_numbers {
            x.push_str(&format!(
                "<span class=\"ln\" aria-hidden=\"true\">{}</span>",
                i + 1
            ));
        }
        x.push_str(&esc(l));
        if i + 1 < lines.len() {
            x.push('\n');
        }
    }
    x.push_str("</code></pre></figure>\n");
    x
}

pub const HTML_CSS: &str = ".equation{display:flex;align-items:center;justify-content:center;position:relative;margin:.5em 0}
.equation math{font-size:1.1em}.eqno{position:absolute;right:0}
.listing{margin:1em 0}.listing figcaption{line-height:2}
pre{font-family:Consolas,'Courier New',monospace;font-size:10pt;line-height:1.35;margin:.5em 0 1em .25in;white-space:pre-wrap}
.ln{display:inline-block;width:2.5em;margin-left:-3em;padding-right:.5em;text-align:right;color:#6b655c;user-select:none}
pre code{padding-left:3em;display:block}";

// ---- Markdown and plain text ----------------------------------------------------------------

/// Markdown keeps the LaTeX, with chemistry and units written out (`\\ce`, `\\SI`… are
/// not read by most Markdown renderers' math).
fn md_tex(latex: &str) -> String {
    math::expand(latex.trim()).unwrap_or_else(|_| latex.trim().to_string())
}

pub fn md_inline(latex: &str) -> String {
    format!("${}$", md_tex(latex))
}

pub fn md_equation(latex: &str, number: Option<&str>) -> String {
    let tag = match number {
        // Numbers become \tag so renderers that read $$…$$ show the same number.
        Some(n) if !latex.contains("\\tag") => format!(" \\tag{{{}}}", n.trim_matches(['(', ')'])),
        _ => String::new(),
    };
    format!("$$\n{}{tag}\n$$", md_tex(latex))
}

pub fn md_code(c: &Code) -> String {
    let mut x = String::new();
    if let Some(l) = &c.label {
        x.push_str(&format!("**{l}**"));
        if let Some(cap) = &c.caption {
            x.push_str(&format!("  \n*{cap}*"));
        }
        x.push_str("\n\n");
    }
    let fence = if c.code.contains("```") { "~~~~" } else { "```" };
    let lang = if c.output || c.language == "plain" {
        ""
    } else {
        c.language.as_str()
    };
    x.push_str(&format!(
        "{fence}{lang}\n{}\n{fence}",
        code_lines(&c.code).join("\n")
    ));
    x
}

pub fn plain_equation(latex: &str, number: Option<&str>) -> String {
    match number {
        Some(n) => format!("    {}    {n}", math::linear(latex)),
        None => format!("    {}", math::linear(latex)),
    }
}

pub fn plain_code(c: &Code) -> String {
    let mut x = String::new();
    if let Some(l) = &c.label {
        x.push_str(l);
        if let Some(cap) = &c.caption {
            x.push_str(&format!(". {cap}"));
        }
        x.push('\n');
    }
    let lines = code_lines(&c.code);
    let w = lines.len().to_string().len();
    let body: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if c.line_numbers {
                format!("    {:>w$}  {l}", i + 1)
            } else {
                format!("    {l}")
            }
        })
        .collect();
    x.push_str(&body.join("\n"));
    x
}
