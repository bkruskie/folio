//! Text from Word, PowerPoint, Excel and EPUB files, read from their XML parts inside the ZIP
//! container (never by running anything). PowerPoint slides and Excel sheets become pages, so
//! a locator says "page 3" for the third slide or sheet; Word and EPUB text has no pages.

use crate::xml::Node;
use crate::zip::Zip;

pub const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
pub const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";
pub const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub const EPUB: &str = "application/epub+zip";
/// OpenDocument text (LibreOffice Writer, Google Docs' ODF download).
pub const ODT: &str = "application/vnd.oasis.opendocument.text";

/// Most slides, sheets or chapters read; most cells read from one workbook.
const MAX_PARTS: usize = 2_000;
const MAX_CELLS: usize = 2_000_000;

/// Containers whose text [`text`] reads.
pub fn is_container(media_type: &str) -> bool {
    is_ooxml(media_type) || matches!(media_type, EPUB | ODT)
}

pub fn is_ooxml(media_type: &str) -> bool {
    matches!(media_type, DOCX | PPTX | XLSX)
}

pub fn kind_word(media_type: &str) -> &'static str {
    match media_type {
        DOCX => "Word",
        PPTX => "PowerPoint",
        _ => "Excel",
    }
}

/// The text of a Word, PowerPoint, Excel or EPUB file: either one text (Word, EPUB) or one text
/// per page (slides, sheets).
pub enum OfficeText {
    Whole(String),
    Pages(Vec<String>),
}

pub fn text(media_type: &str, bytes: &[u8]) -> Result<OfficeText, String> {
    let z = Zip::open(bytes)?;
    match media_type {
        DOCX => docx(&z).map(OfficeText::Whole),
        PPTX => pptx(&z).map(OfficeText::Pages),
        XLSX => xlsx(&z).map(OfficeText::Pages),
        EPUB => epub(&z).map(OfficeText::Whole),
        ODT => odt(&z).map(OfficeText::Whole),
        _ => Err("This file type has no text extractor.".into()),
    }
}

fn part(z: &Zip<'_>, name: &str) -> Result<Node, String> {
    let t = z
        .text(name)?
        .ok_or_else(|| format!("This file has no {name}; it may not be what its name says."))?;
    crate::xml::parse(&t)
}

/// Paragraph text: runs (`t`), tabs and breaks, in order.
fn para_text(p: &Node, t: &str, tab: &str, br: &[&str]) -> String {
    let mut s = String::new();
    p.walk(&mut |n: &Node| {
        if n.name == t {
            s.push_str(&n.text);
        } else if n.name == tab {
            s.push('\t');
        } else if br.contains(&n.name.as_str()) {
            s.push('\n');
        }
    });
    s
}

/// The text of each outermost paragraph element (a text box inside a paragraph stays part of it).
fn paragraphs(n: &Node, name: &str, text: &mut impl FnMut(&Node) -> String, out: &mut Vec<String>) {
    if n.name == name {
        let t = text(n);
        if !t.trim().is_empty() {
            out.push(t.trim_end().to_string());
        }
        return;
    }
    for c in &n.children {
        paragraphs(c, name, text, out);
    }
}

fn docx(z: &Zip<'_>) -> Result<String, String> {
    let root = part(z, "word/document.xml")?;
    let mut paras = Vec::new();
    paragraphs(
        &root,
        "w:p",
        &mut |p| para_text(p, "w:t", "w:tab", &["w:br", "w:cr"]),
        &mut paras,
    );
    Ok(paras.join("\n\n"))
}

/// Elements of an OpenDocument body whose words are not the document's running text: deleted
/// text kept for tracked changes, comments, footnote bodies (read apart from the paragraph they
/// are anchored in), frames (pictures, text boxes) and the table of contents' cached copy.
const ODF_SKIP: &[&str] = &[
    "text:tracked-changes",
    "office:annotation",
    "office:annotation-end",
    "text:note",
    "draw:frame",
    "text:table-of-content-source",
];

/// One OpenDocument paragraph's text: white space collapsed as ODF says (runs of spaces in the
/// XML are one space), with `text:s` (N spaces), tabs and line breaks kept, in document order.
fn odf_para(p: &Node) -> String {
    fn put(out: &mut String, text: &str) {
        for c in text.chars() {
            if c.is_whitespace() {
                if !out.ends_with([' ', '\n', '\t']) && !out.is_empty() {
                    out.push(' ');
                }
            } else {
                out.push(c);
            }
        }
    }
    fn walk(n: &Node, out: &mut String) {
        match n.name.as_str() {
            "text:s" => {
                let c = n
                    .attr("text:c")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .min(100);
                out.push_str(&" ".repeat(c));
                return;
            }
            "text:tab" => {
                out.push('\t');
                return;
            }
            "text:line-break" => {
                out.push('\n');
                return;
            }
            name if ODF_SKIP.contains(&name) => return,
            _ => {}
        }
        put(out, &n.lead);
        for c in &n.children {
            walk(c, out);
            put(out, &c.tail);
        }
    }
    let mut out = String::new();
    walk(p, &mut out);
    out.trim().to_string()
}

fn odf_paragraphs(n: &Node, out: &mut Vec<String>) {
    if ODF_SKIP.contains(&n.name.as_str()) {
        return;
    }
    if n.name == "text:p" || n.name == "text:h" {
        let t = odf_para(n);
        if !t.is_empty() {
            out.push(t);
        }
        return;
    }
    for c in &n.children {
        odf_paragraphs(c, out);
    }
}

/// OpenDocument text: `content.xml`'s body, paragraphs and headings in order (lists and table
/// cells included), each paragraph separated by a blank line.
fn odt(z: &Zip<'_>) -> Result<String, String> {
    let root = part(z, "content.xml")?;
    let body = root
        .first("office:body")
        .ok_or_else(|| "This OpenDocument file has no body.".to_string())?;
    let mut paras = Vec::new();
    odf_paragraphs(body, &mut paras);
    if paras.len() > 200_000 {
        return Err("This document has more paragraphs than Folio reads.".into());
    }
    Ok(paras.join("\n\n"))
}

/// Parts named `prefix<N>.xml`, in number order.
fn numbered(z: &Zip<'_>, prefix: &str) -> Vec<String> {
    let mut v: Vec<(u32, String)> = z
        .entries
        .iter()
        .filter_map(|e| {
            let n = e.name.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()?;
            Some((n, e.name.clone()))
        })
        .collect();
    v.sort();
    v.into_iter().take(MAX_PARTS).map(|(_, n)| n).collect()
}

fn pptx(z: &Zip<'_>) -> Result<Vec<String>, String> {
    let slides = numbered(z, "ppt/slides/slide");
    if slides.is_empty() {
        return Err("This presentation has no slides Folio can read.".into());
    }
    let mut pages = Vec::new();
    for s in slides {
        let root = part(z, &s)?;
        let mut paras = Vec::new();
        paragraphs(
            &root,
            "a:p",
            &mut |p| para_text(p, "a:t", "a:tab", &["a:br"]),
            &mut paras,
        );
        pages.push(paras.join("\n"));
    }
    Ok(pages)
}

fn xlsx(z: &Zip<'_>) -> Result<Vec<String>, String> {
    let shared: Vec<String> = match z.text("xl/sharedStrings.xml")? {
        Some(t) => {
            let root = crate::xml::parse(&t)?;
            root.children
                .iter()
                .filter(|n| n.local() == "si")
                .map(|si| {
                    let mut s = String::new();
                    si.walk(&mut |n: &Node| {
                        if n.local() == "t" && !n.name.ends_with("rPh") {
                            s.push_str(&n.text);
                        }
                    });
                    s
                })
                .collect()
        }
        None => Vec::new(),
    };
    let sheets = numbered(z, "xl/worksheets/sheet");
    if sheets.is_empty() {
        return Err("This workbook has no sheets Folio can read.".into());
    }
    let mut cells = 0usize;
    let mut pages = Vec::new();
    for s in sheets {
        let root = part(z, &s)?;
        let mut rows = Vec::new();
        let mut row_nodes = Vec::new();
        root.find_all("s:row", &mut row_nodes);
        for r in row_nodes {
            let mut vals = Vec::new();
            for c in r.children.iter().filter(|c| c.name == "s:c") {
                cells += 1;
                if cells > MAX_CELLS {
                    return Err("This workbook has more cells than Folio reads.".into());
                }
                let v = match c.attr("t") {
                    Some("s") => c
                        .first("s:v")
                        .and_then(|v| v.text.trim().parse::<usize>().ok())
                        .and_then(|i| shared.get(i).cloned())
                        .unwrap_or_default(),
                    Some("inlineStr") => c.first("s:is").map(Node::all_text).unwrap_or_default(),
                    _ => c
                        .first("s:v")
                        .map(|v| v.text.trim().to_string())
                        .unwrap_or_default(),
                };
                vals.push(v.replace(['\n', '\t'], " "));
            }
            while vals.last().is_some_and(String::is_empty) {
                vals.pop();
            }
            if !vals.is_empty() {
                rows.push(vals.join("\t"));
            }
        }
        pages.push(rows.join("\n"));
    }
    Ok(pages)
}

/// The EPUB's package document: its path and parsed root (`opf:package`).
pub fn epub_package(z: &Zip<'_>) -> Result<(String, Node), String> {
    let container = part(z, "META-INF/container.xml")?;
    let path = container
        .first("ctr:rootfile")
        .or_else(|| {
            let mut v = Vec::new();
            container.walk(&mut |n: &Node| {
                if n.local() == "rootfile" {
                    v.push(n);
                }
            });
            v.into_iter().next()
        })
        .and_then(|r| r.attr("full-path"))
        .ok_or("This EPUB names no package document.")?
        .to_string();
    let root = part(z, &path)?;
    Ok((path, root))
}

/// A path relative to the package document's folder, `..` resolved; never above the root.
fn join(base: &str, href: &str) -> Option<String> {
    let href = href.split('#').next()?;
    let mut parts: Vec<&str> = base
        .rsplit_once('/')
        .map(|(d, _)| d.split('/').collect())
        .unwrap_or_default();
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn epub(z: &Zip<'_>) -> Result<String, String> {
    let (opf, root) = epub_package(z)?;
    let manifest: Vec<(&str, &str)> = root
        .children
        .iter()
        .find(|c| c.local() == "manifest")
        .map(|m| {
            m.children
                .iter()
                .filter_map(|i| Some((i.attr("id")?, i.attr("href")?)))
                .collect()
        })
        .unwrap_or_default();
    let spine: Vec<&str> = root
        .children
        .iter()
        .find(|c| c.local() == "spine")
        .map(|s| s.children.iter().filter_map(|i| i.attr("idref")).collect())
        .unwrap_or_default();
    let mut chapters = Vec::new();
    for id in spine.into_iter().take(MAX_PARTS) {
        let Some((_, href)) = manifest.iter().find(|(i, _)| *i == id) else {
            continue;
        };
        let Some(path) = join(&opf, &crate::html::decode_entities(href).replace("%20", " ")) else {
            continue;
        };
        let Some(t) = z.text(&path)? else { continue };
        let toks = crate::html::tokens(&t)?;
        let body = crate::html::text(&toks);
        if !body.trim().is_empty() {
            chapters.push(body);
        }
    }
    if chapters.is_empty() {
        return Err("This EPUB has no chapters Folio can read.".into());
    }
    Ok(chapters.join("\n\n"))
}
