//! Presentation MathML, as browsers and screen readers read it. The LaTeX source is kept as an
//! `application/x-tex` annotation, so a reader can copy what the student wrote.

use crate::{Class, ColAlign, Equation, Node, TableKind, Variant};

pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

fn variant_attr(v: Variant, single_letter: bool) -> &'static str {
    match v {
        Variant::Normal => "",
        Variant::Upright => {
            if single_letter {
                " mathvariant=\"normal\""
            } else {
                ""
            }
        }
        Variant::Italic => " mathvariant=\"italic\"",
        Variant::Bold => " mathvariant=\"bold\"",
        Variant::BoldItalic => " mathvariant=\"bold-italic\"",
        Variant::DoubleStruck => " mathvariant=\"double-struck\"",
        Variant::Calligraphic => " mathvariant=\"script\"",
        Variant::Fraktur => " mathvariant=\"fraktur\"",
        Variant::SansSerif => " mathvariant=\"sans-serif\"",
        Variant::Monospace => " mathvariant=\"monospace\"",
    }
}

fn node(n: &Node, display: bool, out: &mut String) {
    match n {
        Node::Atom { text, class, variant } => {
            let t = esc(text);
            let letters = text.chars().all(char::is_alphabetic);
            match class {
                Class::Ord if text.chars().all(|c| c.is_ascii_digit() || c == '.') => {
                    out.push_str(&format!("<mn{}>{t}</mn>", variant_attr(*variant, false)));
                }
                Class::Ord if letters => {
                    let single = text.chars().count() == 1;
                    out.push_str(&format!("<mi{}>{t}</mi>", variant_attr(*variant, single)));
                }
                Class::Op if letters => {
                    // A function name, then the invisible "function application".
                    out.push_str(&format!("<mi>{t}</mi><mo>&#x2061;</mo>"));
                }
                Class::Open | Class::Close => {
                    out.push_str(&format!("<mo stretchy=\"false\">{t}</mo>"));
                }
                _ => out.push_str(&format!("<mo>{t}</mo>")),
            }
        }
        Node::Row(items) => {
            out.push_str("<mrow>");
            for i in items {
                node(i, display, out);
            }
            out.push_str("</mrow>");
        }
        Node::Frac {
            num,
            den,
            rule,
            style,
        } => {
            let d = style.unwrap_or(display);
            if style.is_some() {
                out.push_str(&format!("<mstyle displaystyle=\"{d}\">"));
            }
            out.push_str(if *rule {
                "<mfrac>"
            } else {
                "<mfrac linethickness=\"0\">"
            });
            wrap(num, false, out);
            wrap(den, false, out);
            out.push_str("</mfrac>");
            if style.is_some() {
                out.push_str("</mstyle>");
            }
        }
        Node::Sqrt { index, body } => match index {
            Some(i) => {
                out.push_str("<mroot>");
                wrap(body, display, out);
                wrap(i, false, out);
                out.push_str("</mroot>");
            }
            None => {
                out.push_str("<msqrt>");
                wrap(body, display, out);
                out.push_str("</msqrt>");
            }
        },
        Node::Scripts {
            base,
            sub,
            sup,
            limits,
        } => {
            let under = *limits && display;
            let (tag, a, b) = match (sub, sup, under) {
                (Some(_), Some(_), true) => ("munderover", sub, sup),
                (Some(_), Some(_), false) => ("msubsup", sub, sup),
                (Some(_), None, true) => ("munder", sub, &None),
                (Some(_), None, false) => ("msub", sub, &None),
                (None, Some(_), true) => ("mover", sup, &None),
                (None, Some(_), false) => ("msup", sup, &None),
                (None, None, _) => {
                    node(base, display, out);
                    return;
                }
            };
            out.push_str(&format!("<{tag}>"));
            wrap(base, display, out);
            if let Some(x) = a {
                wrap(x, false, out);
            }
            if let Some(x) = b {
                wrap(x, false, out);
            }
            out.push_str(&format!("</{tag}>"));
        }
        Node::BigOp { text, limits } => {
            out.push_str(&format!(
                "<mo largeop=\"true\" movablelimits=\"{}\">{}</mo>",
                limits,
                esc(text)
            ));
        }
        Node::Delimited { open, close, body } => {
            out.push_str("<mrow>");
            if !open.is_empty() {
                out.push_str(&format!(
                    "<mo fence=\"true\" stretchy=\"true\">{}</mo>",
                    esc(open)
                ));
            }
            node(body, display, out);
            if !close.is_empty() {
                out.push_str(&format!(
                    "<mo fence=\"true\" stretchy=\"true\">{}</mo>",
                    esc(close)
                ));
            }
            out.push_str("</mrow>");
        }
        Node::BigDelim { text, size, .. } => {
            let em = [1.2, 1.8, 2.4, 3.0][(*size as usize).clamp(1, 4) - 1];
            out.push_str(&format!(
                "<mo minsize=\"{em}em\" maxsize=\"{em}em\">{}</mo>",
                esc(text)
            ));
        }
        Node::Accent { accent, body } => {
            use crate::Accent::*;
            let (tag, attr, ch) = match accent {
                Underline => ("munder", "accentunder", "\u{332}"),
                Overline => ("mover", "accent", "\u{203E}"),
                a => ("mover", "accent", a.spacing()),
            };
            let stretch = matches!(accent, WideHat | WideTilde | Overline | Underline | Vec);
            out.push_str(&format!("<{tag} {attr}=\"true\">"));
            wrap(body, display, out);
            out.push_str(&format!("<mo stretchy=\"{stretch}\">{}</mo></{tag}>", esc(ch)));
        }
        Node::Text(t) => out.push_str(&format!("<mtext>{}</mtext>", esc(t))),
        Node::Space(em) => out.push_str(&format!("<mspace width=\"{em:.4}em\"/>")),
        Node::Table {
            rows,
            align,
            open,
            close,
            kind,
        } => {
            out.push_str("<mrow>");
            if !open.is_empty() {
                out.push_str(&format!(
                    "<mo fence=\"true\" stretchy=\"true\">{}</mo>",
                    esc(open)
                ));
            }
            let aligns: Vec<&str> = align
                .iter()
                .map(|a| match a {
                    ColAlign::Left => "left",
                    ColAlign::Center => "center",
                    ColAlign::Right => "right",
                })
                .collect();
            let spacing = if *kind == TableKind::Aligned {
                " columnspacing=\"0em\""
            } else {
                ""
            };
            out.push_str(&format!("<mtable columnalign=\"{}\"{spacing}>", aligns.join(" ")));
            for r in rows {
                out.push_str("<mtr>");
                for c in r {
                    out.push_str("<mtd>");
                    node(c, *kind == TableKind::Aligned && display, out);
                    out.push_str("</mtd>");
                }
                out.push_str("</mtr>");
            }
            out.push_str("</mtable>");
            if !close.is_empty() {
                out.push_str(&format!(
                    "<mo fence=\"true\" stretchy=\"true\">{}</mo>",
                    esc(close)
                ));
            }
            out.push_str("</mrow>");
        }
    }
}

/// A child that must be one element.
fn wrap(n: &Node, display: bool, out: &mut String) {
    match n {
        Node::Row(_) => node(n, display, out),
        _ => {
            out.push_str("<mrow>");
            node(n, display, out);
            out.push_str("</mrow>");
        }
    }
}

/// The equation as a `<math>` element; `display` for a display (block) equation.
pub fn mathml(eq: &Equation, latex: &str, display: bool) -> String {
    let mut body = String::new();
    wrap(&eq.root, display, &mut body);
    format!(
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"{}\"><semantics>{body}<annotation encoding=\"application/x-tex\">{}</annotation></semantics></math>",
        if display { "block" } else { "inline" },
        esc(latex.trim())
    )
}

#[cfg(test)]
mod tests {
    use crate::{mathml, parse};

    fn m(s: &str, d: bool) -> String {
        mathml(&parse(s).expect("parses"), s, d)
    }

    #[test]
    fn mathml_has_the_structure_of_the_latex() {
        let x = m("E = mc^2", false);
        assert!(x.starts_with("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\">"));
        assert!(
            x.contains(
                "<mi>E</mi><mo>=</mo><mi>m</mi><msup><mrow><mi>c</mi></mrow><mrow><mn>2</mn></mrow></msup>"
            ),
            "{x}"
        );
        assert!(x.contains("<annotation encoding=\"application/x-tex\">E = mc^2</annotation>"));
        let x = m(r"\frac{1}{2} \sqrt[3]{x}", true);
        assert!(
            x.contains("<mfrac><mrow><mn>1</mn></mrow><mrow><mn>2</mn></mrow></mfrac>"),
            "{x}"
        );
        assert!(x.contains("<mroot>"));
        let x = m(r"\sum_{i=1}^n i", true);
        assert!(
            x.contains("<munderover><mrow><mo largeop=\"true\" movablelimits=\"true\">∑</mo></mrow>"),
            "{x}"
        );
        let x = m(r"\sum_{i=1}^n i", false);
        assert!(
            x.contains("<msubsup>"),
            "inline sums keep their scripts at the side: {x}"
        );
        let x = m(r"\mathbb{R} \sin x \text{ if } a<b", false);
        assert!(x.contains("<mi mathvariant=\"double-struck\">R</mi>"));
        assert!(x.contains("<mi>sin</mi><mo>&#x2061;</mo>"));
        assert!(x.contains("<mtext> if </mtext>"));
        assert!(x.contains("<mo>&lt;</mo>"), "escaped: {x}");
        let x = m(r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}", true);
        assert!(
            x.contains(
                "<mtable columnalign=\"center center\"><mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr>"
            ),
            "{x}"
        );
        let x = m(r"\left\{ x \right.", false);
        assert!(x.contains("<mo fence=\"true\" stretchy=\"true\">{</mo>"));
        let x = m(r"\hat{x} + \overline{ab}", false);
        assert!(
            x.contains("<mover accent=\"true\"><mrow><mi>x</mi></mrow><mo stretchy=\"false\">^</mo></mover>"),
            "{x}"
        );
    }
}
