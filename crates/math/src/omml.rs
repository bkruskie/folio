//! Office Math Markup Language (OMML): the equation format Word itself uses, so an exported
//! equation can be edited in Word as an equation. Written from the same tree as MathML.
//!
//! A sum or integral in OMML is an `m:nary` that owns its operand: the operand is taken as the
//! atoms after the operator up to the next relation, `+`/`−` or punctuation at the same level
//! (`\sum_i x_i + 1` → the sum of `x_i`, then `+ 1`).

use crate::mathml::esc;
use crate::{Class, ColAlign, Equation, Node, TableKind, Variant};

const R_FONT: &str = "<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr>";

fn run(text: &str, sty: Option<&str>, scr: Option<&str>, normal_text: bool) -> String {
    // CT_RPR: `m:nor` or (`m:scr`, `m:sty`), not both.
    let mut props = String::new();
    if normal_text {
        props.push_str("<m:nor/>");
    } else if let Some(s) = scr {
        props.push_str(&format!("<m:scr m:val=\"{s}\"/>"));
    }
    if let (false, Some(s)) = (normal_text, sty) {
        props.push_str(&format!("<m:sty m:val=\"{s}\"/>"));
    }
    let props = if props.is_empty() {
        String::new()
    } else {
        format!("<m:rPr>{props}</m:rPr>")
    };
    format!(
        "<m:r>{props}{R_FONT}<m:t xml:space=\"preserve\">{}</m:t></m:r>",
        esc(text)
    )
}

fn atom(text: &str, class: Class, v: Variant) -> String {
    let letters = text.chars().all(char::is_alphabetic);
    let (sty, scr) = match v {
        Variant::Normal => (if letters { None } else { Some("p") }, None),
        Variant::Upright => (Some("p"), None),
        Variant::Italic => (Some("i"), None),
        Variant::Bold => (Some("b"), None),
        Variant::BoldItalic => (Some("bi"), None),
        Variant::DoubleStruck => (Some("p"), Some("double-struck")),
        Variant::Calligraphic => (Some("p"), Some("script")),
        Variant::Fraktur => (Some("p"), Some("fraktur")),
        Variant::SansSerif => (Some("p"), Some("sans-serif")),
        Variant::Monospace => (Some("p"), Some("monospace")),
    };
    let _ = class;
    run(text, sty, scr, false)
}

fn e(n: &Node, out: &mut String, tag: &str) {
    out.push_str(&format!("<m:{tag}>"));
    node(n, out);
    out.push_str(&format!("</m:{tag}>"));
}

fn is_nary(n: &Node) -> Option<(&str, bool, Option<&Node>, Option<&Node>)> {
    match n {
        Node::BigOp { text, limits } => Some((text, *limits, None, None)),
        Node::Scripts {
            base,
            sub,
            sup,
            limits,
        } => match base.as_ref() {
            Node::BigOp { text, .. } => Some((text, *limits, sub.as_deref(), sup.as_deref())),
            _ => None,
        },
        _ => None,
    }
}

fn ends_operand(n: &Node) -> bool {
    match n {
        Node::Atom { class, .. } => matches!(class, Class::Rel | Class::Punct | Class::Bin),
        _ => false,
    }
}

fn row(items: &[Node], out: &mut String) {
    let mut i = 0;
    while i < items.len() {
        if let Some((ch, limits, sub, sup)) = is_nary(&items[i]) {
            let mut j = i + 1;
            while j < items.len() && !ends_operand(&items[j]) {
                j += 1;
            }
            out.push_str("<m:nary><m:naryPr>");
            out.push_str(&format!("<m:chr m:val=\"{}\"/>", esc(ch)));
            out.push_str(&format!(
                "<m:limLoc m:val=\"{}\"/>",
                if limits { "undOvr" } else { "subSup" }
            ));
            if sub.is_none() {
                out.push_str("<m:subHide m:val=\"1\"/>");
            }
            if sup.is_none() {
                out.push_str("<m:supHide m:val=\"1\"/>");
            }
            out.push_str("</m:naryPr>");
            out.push_str("<m:sub>");
            if let Some(s) = sub {
                node(s, out);
            }
            out.push_str("</m:sub><m:sup>");
            if let Some(s) = sup {
                node(s, out);
            }
            out.push_str("</m:sup><m:e>");
            row(&items[i + 1..j], out);
            out.push_str("</m:e></m:nary>");
            i = j;
            continue;
        }
        node(&items[i], out);
        i += 1;
    }
}

fn node(n: &Node, out: &mut String) {
    match n {
        Node::Atom { text, class, variant } => out.push_str(&atom(text, *class, *variant)),
        Node::Row(items) => row(items, out),
        Node::Frac { num, den, rule, .. } => {
            out.push_str("<m:f>");
            if !rule {
                out.push_str("<m:fPr><m:type m:val=\"noBar\"/></m:fPr>");
            }
            e(num, out, "num");
            e(den, out, "den");
            out.push_str("</m:f>");
        }
        Node::Sqrt { index, body } => {
            out.push_str("<m:rad>");
            match index {
                Some(i) => {
                    out.push_str("<m:deg>");
                    node(i, out);
                    out.push_str("</m:deg>");
                }
                None => out.push_str("<m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/>"),
            }
            e(body, out, "e");
            out.push_str("</m:rad>");
        }
        Node::Scripts {
            base,
            sub,
            sup,
            limits,
        } => {
            if is_nary(n).is_some() {
                row(std::slice::from_ref(n), out);
                return;
            }
            match (sub, sup, limits) {
                (Some(s), None, true) => {
                    out.push_str("<m:limLow>");
                    e(base, out, "e");
                    e(s, out, "lim");
                    out.push_str("</m:limLow>");
                }
                (None, Some(s), true) => {
                    out.push_str("<m:limUpp>");
                    e(base, out, "e");
                    e(s, out, "lim");
                    out.push_str("</m:limUpp>");
                }
                (Some(a), Some(b), true) => {
                    out.push_str("<m:limUpp><m:e><m:limLow>");
                    e(base, out, "e");
                    e(a, out, "lim");
                    out.push_str("</m:limLow></m:e>");
                    e(b, out, "lim");
                    out.push_str("</m:limUpp>");
                }
                (Some(a), Some(b), false) => {
                    out.push_str("<m:sSubSup>");
                    e(base, out, "e");
                    e(a, out, "sub");
                    e(b, out, "sup");
                    out.push_str("</m:sSubSup>");
                }
                (Some(a), None, false) => {
                    out.push_str("<m:sSub>");
                    e(base, out, "e");
                    e(a, out, "sub");
                    out.push_str("</m:sSub>");
                }
                (None, Some(b), false) => {
                    out.push_str("<m:sSup>");
                    e(base, out, "e");
                    e(b, out, "sup");
                    out.push_str("</m:sSup>");
                }
                (None, None, _) => node(base, out),
            }
        }
        Node::BigOp { .. } => row(std::slice::from_ref(n), out),
        Node::Delimited { open, close, body } => {
            out.push_str(&format!(
                "<m:d><m:dPr><m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/></m:dPr>",
                esc(open),
                esc(close)
            ));
            e(body, out, "e");
            out.push_str("</m:d>");
        }
        Node::BigDelim { text, .. } => out.push_str(&run(text, Some("p"), None, false)),
        Node::Accent { accent, body } => {
            use crate::Accent::*;
            match accent {
                Overline | Underline => {
                    out.push_str(&format!(
                        "<m:bar><m:barPr><m:pos m:val=\"{}\"/></m:barPr>",
                        if *accent == Overline { "top" } else { "bot" }
                    ));
                    e(body, out, "e");
                    out.push_str("</m:bar>");
                }
                a => {
                    out.push_str(&format!(
                        "<m:acc><m:accPr><m:chr m:val=\"{}\"/></m:accPr>",
                        a.combining()
                    ));
                    e(body, out, "e");
                    out.push_str("</m:acc>");
                }
            }
        }
        Node::Text(t) => out.push_str(&run(t, Some("p"), None, true)),
        Node::Space(em) => {
            // Spaces as Unicode space characters of about the right width.
            let s = if *em <= 0.0 {
                ""
            } else if *em < 0.2 {
                "\u{2009}"
            } else if *em < 0.3 {
                "\u{2005}"
            } else if *em < 0.75 {
                "\u{2002}"
            } else if *em < 1.5 {
                "\u{2003}"
            } else {
                "\u{2003}\u{2003}"
            };
            if !s.is_empty() {
                out.push_str(&run(s, Some("p"), None, false));
            }
        }
        Node::Table {
            rows,
            align,
            open,
            close,
            kind,
        } => {
            let delimited = !open.is_empty() || !close.is_empty();
            if delimited {
                out.push_str(&format!(
                    "<m:d><m:dPr><m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/></m:dPr><m:e>",
                    esc(open),
                    esc(close)
                ));
            }
            out.push_str("<m:m><m:mPr>");
            if *kind == TableKind::Aligned {
                out.push_str("<m:cGp m:val=\"0\"/>");
            }
            out.push_str("<m:mcs>");
            for a in align {
                out.push_str(&format!(
                    "<m:mc><m:mcPr><m:count m:val=\"1\"/><m:mcJc m:val=\"{}\"/></m:mcPr></m:mc>",
                    match a {
                        ColAlign::Left => "left",
                        ColAlign::Center => "center",
                        ColAlign::Right => "right",
                    }
                ));
            }
            out.push_str("</m:mcs></m:mPr>");
            let cols = align.len().max(1);
            for r in rows {
                out.push_str("<m:mr>");
                for k in 0..cols {
                    out.push_str("<m:e>");
                    if let Some(c) = r.get(k) {
                        node(c, out);
                    }
                    out.push_str("</m:e>");
                }
                out.push_str("</m:mr>");
            }
            out.push_str("</m:m>");
            if delimited {
                out.push_str("</m:e></m:d>");
            }
        }
    }
}

/// The equation as an `m:oMath` element (inline in a paragraph). For a display equation on
/// its own, wrap it in `m:oMathPara`; for a numbered one, Folio places it between tabs with
/// the number after it, as Word does.
pub fn omml(eq: &Equation) -> String {
    let mut s = String::from("<m:oMath>");
    node(&eq.root, &mut s);
    s.push_str("</m:oMath>");
    s
}

#[cfg(test)]
mod tests {
    use crate::{omml, parse};

    fn o(s: &str) -> String {
        omml(&parse(s).expect("parses"))
    }

    fn balanced(x: &str) -> bool {
        // Every m: element opened is closed, in order.
        let mut stack: Vec<String> = Vec::new();
        let mut rest = x;
        while let Some(i) = rest.find('<') {
            rest = &rest[i + 1..];
            let end = rest.find('>').unwrap_or(rest.len());
            let tag = &rest[..end];
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
                .collect();
            if tag.starts_with('/') {
                if stack.pop().as_deref() != Some(name.as_str()) {
                    return false;
                }
            } else if !tag.ends_with('/') {
                stack.push(name);
            }
            rest = &rest[end..];
        }
        stack.is_empty()
    }

    #[test]
    fn omml_is_word_equation_structure() {
        let x = o("E = mc^2");
        assert!(balanced(&x), "{x}");
        assert!(x.starts_with("<m:oMath><m:r>"));
        assert!(x.contains("<m:sSup><m:e><m:r>"));
        assert!(x.contains(">c</m:t>") && x.contains(">2</m:t>"));
        let x = o(r"\frac{a+b}{2}");
        assert!(x.contains("<m:f><m:num>") && x.contains("</m:num><m:den>"), "{x}");
        let x = o(r"\sum_{i=1}^{n} x_i + 1");
        assert!(balanced(&x), "{x}");
        assert!(
            x.contains(
                "<m:nary><m:naryPr><m:chr m:val=\"∑\"/><m:limLoc m:val=\"undOvr\"/></m:naryPr><m:sub>"
            ),
            "{x}"
        );
        // The operand is x_i; "+ 1" follows the sum.
        let after = &x[x.find("</m:nary>").expect("closed")..];
        assert!(after.contains(">+</m:t>") && after.contains(">1</m:t>"), "{x}");
        let x = o(r"\int_0^1 f(x)\,dx");
        assert!(x.contains("<m:limLoc m:val=\"subSup\"/>"));
        let x = o(r"\sqrt{x} + \sqrt[3]{y}");
        assert!(x.contains("<m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/>"));
        assert!(x.contains("<m:deg><m:r>"));
        let x = o(r"\lim_{n \to \infty} a_n");
        assert!(
            x.contains("<m:limLow><m:e><m:r><m:rPr><m:sty m:val=\"p\"/></m:rPr>"),
            "{x}"
        );
        let x = o(r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}");
        assert!(balanced(&x), "{x}");
        assert!(x.contains("<m:d><m:dPr><m:begChr m:val=\"(\"/><m:endChr m:val=\")\"/></m:dPr><m:e><m:m>"));
        assert_eq!(x.matches("<m:mr>").count(), 2);
        let x = o(r"\vec{v} \cdot \overline{z} = \mathbb{R} \text{ and } a<b");
        assert!(balanced(&x), "{x}");
        assert!(x.contains("<m:acc><m:accPr><m:chr m:val=\"\u{20D7}\"/>"));
        assert!(x.contains("<m:bar><m:barPr><m:pos m:val=\"top\"/>"));
        assert!(x.contains("<m:scr m:val=\"double-struck\"/>"));
        assert!(x.contains("<m:nor/>"));
        assert!(x.contains("&lt;"));
        let x = o(r"\binom{n}{k}");
        assert!(x.contains("<m:type m:val=\"noBar\"/>"));
    }
}
