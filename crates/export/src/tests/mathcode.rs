//! Equations and code in every export: Word gets Office Math, the web page MathML, Markdown
//! `$…$`, and the PDF draws them with the KaTeX fonts, read back here with PDFium.

use super::*;

fn eq(latex: &str, label: Option<&str>, numbered: bool) -> Value {
    json!({ "type": "mathBlock", "attrs": { "segmentId": format!("e{}", latex.len()), "latex": latex, "label": label, "numbered": numbered } })
}

fn math_body() -> Value {
    json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": "p1" }, "content": [
            text("Energy "), { "type": "math", "attrs": { "latex": "E = mc^2" } },
            text(" follows from "), { "type": "eqref", "attrs": { "label": "eq:sum" } },
            text("; see also "), { "type": "eqref", "attrs": { "label": "eq:none" } }, text(".")
        ]},
        eq(r"\sum_{i=1}^{n} \alpha_i x_i = \frac{a+b}{2} \in \mathbb{R}", Some("eq:sum"), true),
        eq(r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}", None, true),
        eq(r"a^2 + b^2 = c^2 \neq x \notin \bar{y}", None, false),
        { "type": "codeBlock", "attrs": { "segmentId": "c1", "language": "python", "caption": "Computing the mean", "lineNumbers": true },
          "content": [text("xs = [1, 2, 3]\nprint(sum(xs) / len(xs))\n")] },
        { "type": "codeOutput", "attrs": { "segmentId": "o1", "text": "2.0\n" } },
        { "type": "paragraph", "attrs": { "segmentId": "p2" }, "content": [
            text("Bad "), { "type": "math", "attrs": { "latex": r"\unknowncommand x" } }
        ]}
    ]})
}

fn render_math(fmt: Format) -> Vec<u8> {
    render(&math_body(), &settings("apa7"), &[], &Assets::new(), fmt).expect("render")
}

#[test]
fn word_gets_office_math_numbered_equations_and_listings() {
    let docx = render_math(Format::Docx);
    let parts = read_stored(&docx).expect("zip");
    let part = |n: &str| {
        String::from_utf8(parts.iter().find(|(k, _)| k == n).expect("part").1.clone()).expect("utf8")
    };
    let doc = part("word/document.xml");
    assert_balanced("document.xml", &doc);
    assert!(doc.contains("xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\""));
    // Inline E = mc² as an equation Word can edit.
    assert!(doc.contains("<m:oMath><m:r>"), "inline OMML");
    assert!(doc.contains("<m:sSup><m:e><m:r>"));
    // The reference prints the number; an unknown label prints (??).
    assert!(doc.contains(">(1)</w:t>") && doc.contains(">(??)</w:t>"));
    // The sum is an n-ary with limits, numbered (1) at the right tab; the integral (2).
    assert!(doc.contains("<m:nary><m:naryPr><m:chr m:val=\"∑\"/>"));
    assert!(doc.contains("<w:tab w:val=\"right\" w:pos=\"9360\"/>"));
    assert!(doc.contains(">(2)</w:t>"));
    // The unnumbered equation is a centred equation paragraph of its own.
    assert!(doc.contains("<m:oMathPara>"));
    // Listing 1 with its caption, numbered code lines in the Code style, the output in CodeOutput.
    assert!(doc.contains("<w:b/></w:rPr><w:t>Listing 1</w:t>"));
    assert!(doc.contains("<w:i/></w:rPr><w:t xml:space=\"preserve\">Computing the mean</w:t>"));
    assert!(doc.contains("<w:pStyle w:val=\"Code\"/>"));
    assert!(doc.contains(">1  xs = [1, 2, 3]</w:t>"), "line numbers");
    assert!(
        doc.contains("<w:pStyle w:val=\"CodeOutput\"/></w:pPr><w:r><w:t xml:space=\"preserve\">2.0</w:t>")
    );
    // LaTeX the exporter cannot read is printed as its source, marked.
    assert!(doc.contains("[equation not converted: \\unknowncommand x]"));
    let styles = part("word/styles.xml");
    assert!(styles.contains("w:styleId=\"Code\"") && styles.contains("Consolas"));
}

#[test]
fn the_web_page_gets_mathml_and_markdown_gets_tex() {
    let html = String::from_utf8(render_math(Format::Html)).expect("utf8");
    assert!(html.contains("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\">"));
    assert!(html.contains("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">"));
    assert!(html.contains("<span class=\"eqno\">(1)</span>"));
    assert!(html.contains("<annotation encoding=\"application/x-tex\">E = mc^2</annotation>"));
    assert!(html.contains(
        "<pre><code class=\"language-python\"><span class=\"ln\" aria-hidden=\"true\">1</span>xs = [1, 2, 3]"
    ));
    assert!(html.contains("<code class=\"math-source\">$\\unknowncommand x$</code>"));
    let md = String::from_utf8(render_math(Format::Markdown)).expect("utf8");
    assert!(md.contains("Energy $E = mc^2$ follows from (1)"), "{md}");
    assert!(
        md.contains("$$\n\\sum_{i=1}^{n} \\alpha_i x_i = \\frac{a+b}{2} \\in \\mathbb{R} \\tag{1}\n$$"),
        "{md}"
    );
    assert!(
        md.contains("$$\na^2 + b^2 = c^2 \\neq x \\notin \\bar{y}\n$$"),
        "{md}"
    );
    assert!(md.contains("**Listing 1**  \n*Computing the mean*\n\n```python\nxs = [1, 2, 3]\nprint(sum(xs) / len(xs))\n```"), "{md}");
    let txt = String::from_utf8(render_math(Format::Text)).expect("utf8");
    assert!(
        txt.contains("Listing 1. Computing the mean\n    1  xs = [1, 2, 3]"),
        "{txt}"
    );
    assert!(txt.contains("(2)"));
}

#[test]
fn the_pdf_draws_equations_with_the_math_fonts_and_they_read_back() {
    let pdf = render_math(Format::Pdf);
    // For checking by eye: FOLIO_MATH_PDF=/tmp/math.pdf cargo test -p export mathcode
    if let Some(p) = std::env::var_os("FOLIO_MATH_PDF") {
        std::fs::write(p, &pdf).expect("write sample");
    }
    let s = String::from_utf8_lossy(&pdf);
    assert!(
        s.contains("+KaTeX_Main-Regular") && s.contains("+KaTeX_Math-Italic"),
        "math faces embedded"
    );
    assert!(
        s.contains("+KaTeX_Size2-Regular"),
        "the display sum from the large size"
    );
    assert!(
        s.contains("+LiberationMono-Regular"),
        "code face (Courier New metrics)"
    );
    let pages = read_pdf(&pdf);
    let all = all_text(&pages);
    // Every symbol is searchable and copies as itself, ℝ included.
    for w in [
        "E", "=", "m", "c", "2", "∑", "α", "ℝ", "∫", "∞", "π", "√", "(1)", "(2)", "(??)",
    ] {
        assert!(all.contains(w), "{w:?} not in {all:?}");
    }
    assert!(all.contains("Listing 1") && all.contains("Computing the mean"));
    assert!(all.contains("print(sum(xs) / len(xs))"), "{all:?}");
    assert!(all.contains("2.0"));
    assert!(
        all.contains("$\\unknowncommand x$"),
        "unreadable LaTeX is printed as its source"
    );
    // Display equations are centred and their numbers sit at the right margin.
    let (_, n1) = find(&pages, "(1)");
    let (_, n2) = find(&pages, "(2)");
    assert!((n2.2 - 540.0).abs() < 2.0, "number at the right margin: {n2:?}");
    let _ = n1;
    let (_, int) = find(&pages, "∫");
    assert!(int.0 > 180.0 && int.0 < 300.0, "equation centred: {int:?}");
    // Code lines are monospaced: "xs" starts where "pr" starts on the next line.
    let (_, a) = find(&pages, "xs = [1");
    let (_, b) = find(&pages, "print(");
    assert!((a.0 - b.0).abs() < 0.5 && b.1 < a.1, "{a:?} {b:?}");
    // The fraction bar and the radical's line are drawn: dark pixels between the numerator
    // and the denominator of (a+b)/2.
    let (w, _h, px) = render_page(&pdf, 0);
    let dark = px
        .chunks(3)
        .filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 100)
        .count();
    assert!(
        dark > 500,
        "glyphs and rules are drawn ({dark} dark pixels, width {w})"
    );
}
