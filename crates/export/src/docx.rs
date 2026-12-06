//! DOCX (WordprocessingML) written by hand: the paper's named styles as Word styles (Normal,
//! Title, Heading 1–6, Quote, Caption, Abstract, Bibliography, TOC 1–6) and each paragraph's
//! own formatting on top; character formatting (typeface, size, colour, highlight, strike,
//! superscript and subscript, small capitals); sections with their page size, orientation,
//! margins (mirrored, gutter), columns, line numbers, page-number format and restart, and their
//! headers and footers (first page, odd and even pages) with PAGE and NUMPAGES fields; Word
//! numbering for lists in their marker styles; tables with widths, spans, shading, borders and
//! repeated header rows; a contents field and lists of figures and tables with PAGEREF fields;
//! bookmarks, internal links and cross-references; real Word footnotes; inline images; real Word
//! comments when the export carries them (ADR-0066): `comments.xml` with each comment's author,
//! initials and date, anchored with comment ranges on the words it is on, replies as Word's
//! threaded replies (`commentsExtended.xml`, `paraIdParent`) and resolved comments marked done.

use std::collections::HashSet;

use crate::html::esc;
use crate::model::{
    Block, Borders, Cell, Doc, FontFamily, HAlign, LineNumberRestart, NumberFormat, PKind, Para, ParaFmt,
    Run, Section, Start, Style, Table, TextAlign, Toc, VAlign, Vert, Wrap,
};
use crate::zip::Zip;
use crate::{placeholder, Asset, Assets};

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" \
xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" \
xmlns:v=\"urn:schemas-microsoft-com:vml\" \
xmlns:o=\"urn:schemas-microsoft-com:office:office\" \
xmlns:w10=\"urn:schemas-microsoft-com:office:word\"";

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// External hyperlink relationships of one part (document or footnotes), one per address.
#[derive(Default)]
struct Links {
    rels: String,
    ids: Vec<String>,
    /// Comment number → the Word comment ids anchored on its words (the comment, then each
    /// reply). Empty outside the document part and in a clean export.
    comments: std::collections::BTreeMap<u32, Vec<u32>>,
}

impl Links {
    fn id(&mut self, href: &str) -> String {
        if let Some(i) = self.ids.iter().position(|h| h == href) {
            return format!("rIdLink{}", i + 1);
        }
        self.ids.push(href.to_string());
        let id = format!("rIdLink{}", self.ids.len());
        self.rels.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            esc(href)
        ));
        id
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn fonts_xml(f: FontFamily) -> String {
    let n = f.name();
    format!("<w:rFonts w:ascii=\"{n}\" w:hAnsi=\"{n}\" w:eastAsia=\"{n}\" w:cs=\"{n}\"/>")
}

/// A field: `instr` with `cached` as its last result.
fn field(instr: &str, cached: &str, rpr: &str) -> String {
    format!(
        "<w:r>{rpr}<w:fldChar w:fldCharType=\"begin\"/></w:r><w:r>{rpr}<w:instrText xml:space=\"preserve\"> {instr} </w:instrText></w:r>\
         <w:r>{rpr}<w:fldChar w:fldCharType=\"separate\"/></w:r><w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r><w:r>{rpr}<w:fldChar w:fldCharType=\"end\"/></w:r>",
        esc(cached)
    )
}

fn rpr_xml(r: &Run) -> String {
    let mut pr = String::new();
    if r.link.is_some() || r.anchor.is_some() {
        pr.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
    }
    if let Some(f) = r.font {
        pr.push_str(&fonts_xml(f));
    }
    if r.bold {
        pr.push_str("<w:b/>");
    }
    if r.italic {
        pr.push_str("<w:i/>");
    }
    if r.small_caps {
        pr.push_str("<w:smallCaps/>");
    }
    if r.strike {
        pr.push_str("<w:strike/>");
    }
    if let Some(c) = r.color {
        pr.push_str(&format!("<w:color w:val=\"{}\"/>", hex(c)));
    }
    if let Some(s) = r.size {
        pr.push_str(&format!("<w:sz w:val=\"{s}\"/><w:szCs w:val=\"{s}\"/>"));
    }
    if r.underline {
        pr.push_str("<w:u w:val=\"single\"/>");
    }
    if let Some(h) = r.highlight {
        pr.push_str(&format!(
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
            hex(h)
        ));
    }
    match r.vert {
        Vert::Super => pr.push_str("<w:vertAlign w:val=\"superscript\"/>"),
        Vert::Sub => pr.push_str("<w:vertAlign w:val=\"subscript\"/>"),
        Vert::Base => {}
    }
    if pr.is_empty() {
        pr
    } else {
        format!("<w:rPr>{pr}</w:rPr>")
    }
}

fn text_xml(t: &str, rpr: &str) -> String {
    // Tabs are Word tab characters.
    let mut out = String::new();
    for (i, part) in t.split('\t').enumerate() {
        if i > 0 {
            out.push_str(&format!("<w:r>{rpr}<w:tab/></w:r>"));
        }
        if !part.is_empty() {
            out.push_str(&format!(
                "<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                esc(part)
            ));
        }
    }
    out
}

fn run_xml(r: &Run, links: &mut Links) -> String {
    if r.line_break {
        return "<w:r><w:br/></w:r>".into();
    }
    if let Some(n) = r.note {
        return format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{n}\"/></w:r>");
    }
    if let Some(n) = r.endnote {
        return format!("<w:r><w:rPr><w:rStyle w:val=\"EndnoteReference\"/></w:rPr><w:endnoteReference w:id=\"{n}\"/></w:r>");
    }
    if let Some(xe) = &r.xe {
        // An index entry: Word's XE field (hidden text), which its INDEX field collects.
        // A "See" cross-reference is the field's \t text, printed instead of the page.
        let see = r
            .xe_see
            .as_ref()
            .map(|s| format!("\\t \"{}\" ", esc(s)))
            .unwrap_or_default();
        return format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> XE \"{}\" {see}</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
            esc(xe)
        );
    }
    if let Some(latex) = &r.math {
        return crate::mathcode::docx_inline(latex);
    }
    if r.text.is_empty() {
        return String::new();
    }
    let rpr = rpr_xml(r);
    let run = match &r.page_of {
        Some(t) => field(&format!("PAGEREF {t} \\h"), &r.text, &rpr),
        None => text_xml(&r.text, &rpr),
    };
    match (&r.link, &r.anchor) {
        (Some(href), _) => format!(
            "<w:hyperlink r:id=\"{}\" w:history=\"1\">{run}</w:hyperlink>",
            links.id(href)
        ),
        (None, Some(a)) => format!(
            "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">{run}</w:hyperlink>",
            esc(a)
        ),
        _ => run,
    }
}

fn runs_xml(rs: &[Run], links: &mut Links) -> String {
    if links.comments.is_empty() {
        return rs.iter().map(|r| run_xml(r, links)).collect();
    }
    // Comment ranges open where a comment's words start and close (with the reference Word
    // shows in the margin) where they end, within the paragraph.
    let ids_of = |links: &Links, n: u32| links.comments.get(&n).cloned().unwrap_or_default();
    let close = |links: &Links, n: u32| -> String {
        ids_of(links, n)
            .iter()
            .map(|i| {
                format!("<w:commentRangeEnd w:id=\"{i}\"/><w:r><w:commentReference w:id=\"{i}\"/></w:r>")
            })
            .collect()
    };
    let mut out = String::new();
    let mut open: Vec<u32> = Vec::new();
    for r in rs {
        let want: Vec<u32> = r
            .comments
            .iter()
            .copied()
            .filter(|n| links.comments.contains_key(n))
            .collect();
        for n in open.clone() {
            if !want.contains(&n) {
                out.push_str(&close(links, n));
                open.retain(|x| *x != n);
            }
        }
        for n in want {
            if !open.contains(&n) {
                for i in ids_of(links, n) {
                    out.push_str(&format!("<w:commentRangeStart w:id=\"{i}\"/>"));
                }
                open.push(n);
            }
        }
        out.push_str(&run_xml(r, links));
    }
    for n in open {
        out.push_str(&close(links, n));
    }
    out
}

/// A Word comment's paragraph id (`w14:paraId`, below 0x80000000), by its Word id.
fn para_id(id: u32) -> String {
    format!("{:08X}", 0x1000_0000 + id)
}

/// One `w:comment`: the kind in bold first, then the words (line breaks kept).
fn comment_xml(id: u32, author: &str, initials: &str, at_ms: i64, kind: Option<&str>, text: &str) -> String {
    let mut runs = String::from("<w:r><w:annotationRef/></w:r>");
    if let Some(k) = kind {
        runs.push_str(&format!(
            "<w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}: </w:t></w:r>",
            esc(k)
        ));
    }
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            runs.push_str("<w:r><w:br/></w:r>");
        }
        runs.push_str(&format!(
            "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            esc(line)
        ));
    }
    format!(
        "<w:comment w:id=\"{id}\" w:author=\"{}\" w:date=\"{}\" w:initials=\"{}\"><w:p w14:paraId=\"{}\" w14:textId=\"77777777\">{runs}</w:p></w:comment>",
        esc(author),
        crate::model::iso_utc(at_ms),
        esc(initials),
        para_id(id)
    )
}

/// `word/comments.xml` and `word/commentsExtended.xml` for the export's comments, and the Word
/// ids anchored on each comment's words.
fn comments_parts(doc: &Doc) -> (String, String, std::collections::BTreeMap<u32, Vec<u32>>) {
    const MC: &str = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"";
    const W14: &str = "xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"";
    const W15: &str = "xmlns:w15=\"http://schemas.microsoft.com/office/word/2012/wordml\"";
    let mut ids = std::collections::BTreeMap::new();
    let mut comments = format!(
        "{XML}<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" {MC} {W14} mc:Ignorable=\"w14\">"
    );
    let mut ext = format!("{XML}<w15:commentsEx {MC} {W15} mc:Ignorable=\"w15\">");
    let mut next = 0u32;
    for c in &doc.comments {
        let main = next;
        next += 1;
        let done = if c.resolved { 1 } else { 0 };
        comments.push_str(&comment_xml(
            main,
            &c.author,
            &c.initials,
            c.at_ms,
            c.kind.as_deref(),
            &c.text,
        ));
        ext.push_str(&format!(
            "<w15:commentEx w15:paraId=\"{}\" w15:done=\"{done}\"/>",
            para_id(main)
        ));
        let mut all = vec![main];
        for r in &c.replies {
            let id = next;
            next += 1;
            comments.push_str(&comment_xml(id, &r.author, &r.initials, r.at_ms, None, &r.text));
            ext.push_str(&format!(
                "<w15:commentEx w15:paraId=\"{}\" w15:paraIdParent=\"{}\" w15:done=\"{done}\"/>",
                para_id(id),
                para_id(main)
            ));
            all.push(id);
        }
        ids.insert(c.number, all);
    }
    comments.push_str("</w:comments>");
    ext.push_str("</w15:commentsEx>");
    (comments, ext, ids)
}

fn jc(a: TextAlign) -> &'static str {
    match a {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
        TextAlign::Justify => "both",
    }
}

fn ind_xml(left: Option<i32>, right: Option<i32>, first: Option<i32>) -> String {
    if left.is_none() && right.is_none() && first.is_none() {
        return String::new();
    }
    let mut s = String::from("<w:ind");
    if let Some(l) = left {
        s.push_str(&format!(" w:left=\"{l}\""));
    }
    if let Some(r) = right {
        s.push_str(&format!(" w:right=\"{r}\""));
    }
    match first {
        Some(f) if f < 0 => s.push_str(&format!(" w:hanging=\"{}\"", -f)),
        Some(f) => s.push_str(&format!(" w:firstLine=\"{f}\"")),
        None => {}
    }
    s.push_str("/>");
    s
}

fn spacing_xml(line: Option<u32>, before: Option<i32>, after: Option<i32>) -> String {
    if line.is_none() && before.is_none() && after.is_none() {
        return String::new();
    }
    let mut s = String::from("<w:spacing");
    if let Some(b) = before {
        s.push_str(&format!(" w:before=\"{b}\""));
    }
    if let Some(a) = after {
        s.push_str(&format!(" w:after=\"{a}\""));
    }
    if let Some(l) = line {
        s.push_str(&format!(" w:line=\"{l}\" w:lineRule=\"auto\""));
    }
    s.push_str("/>");
    s
}

/// Paragraph properties in the schema's order. `extra` sits where numbering and borders go.
fn ppr_xml(style: Option<&str>, f: &ParaFmt, page_break_before: bool, extra: &str, tabs: &str) -> String {
    let mut pr = String::new();
    if let Some(s) = style {
        pr.push_str(&format!("<w:pStyle w:val=\"{s}\"/>"));
    }
    if let Some(k) = f.keep_next {
        pr.push_str(if k {
            "<w:keepNext/>"
        } else {
            "<w:keepNext w:val=\"0\"/>"
        });
    }
    if let Some(k) = f.keep_lines {
        pr.push_str(if k {
            "<w:keepLines/>"
        } else {
            "<w:keepLines w:val=\"0\"/>"
        });
    }
    if page_break_before || f.page_break_before == Some(true) {
        pr.push_str("<w:pageBreakBefore/>");
    }
    if let Some(w) = f.widow {
        pr.push_str(if w {
            "<w:widowControl/>"
        } else {
            "<w:widowControl w:val=\"0\"/>"
        });
    }
    pr.push_str(extra);
    let mut t = tabs.to_string();
    if let Some(stops) = &f.tabs {
        if !stops.is_empty() && t.is_empty() {
            t = format!(
                "<w:tabs>{}</w:tabs>",
                stops
                    .iter()
                    .map(|p| format!("<w:tab w:val=\"left\" w:pos=\"{p}\"/>"))
                    .collect::<String>()
            );
        }
    }
    pr.push_str(&t);
    if f.no_hyphen == Some(true) {
        pr.push_str("<w:suppressAutoHyphens/>");
    }
    pr.push_str(&spacing_xml(f.line, f.before, f.after));
    pr.push_str(&ind_xml(f.left, f.right, f.first));
    if let Some(a) = f.align {
        pr.push_str(&format!("<w:jc w:val=\"{}\"/>", jc(a)));
    }
    pr
}

/// Word's style id for one of the paper's styles.
fn word_style(id: &str) -> Option<String> {
    Some(match id {
        "normal" => return None,
        "title" => "Title".into(),
        "quote" => "Quote".into(),
        "caption" => "Caption".into(),
        "abstract" => "Abstract".into(),
        "references" => "Bibliography".into(),
        "toc" => "TOC1".into(),
        h if h.starts_with("heading") => format!("Heading{}", &h[7..]),
        other => other.to_string(),
    })
}

struct Bookmarks {
    /// Places something links to (segment ids) and the bookmark names the student gave.
    wanted: HashSet<String>,
    next: u32,
}

impl Bookmarks {
    fn wrap(&mut self, names: &[&str], inner: String) -> String {
        let mut start = String::new();
        let mut end = String::new();
        for n in names {
            if !self.wanted.contains(*n) {
                continue;
            }
            self.next += 1;
            start.push_str(&format!(
                "<w:bookmarkStart w:id=\"{}\" w:name=\"{}\"/>",
                self.next,
                esc(n)
            ));
            end.push_str(&format!("<w:bookmarkEnd w:id=\"{}\"/>", self.next));
        }
        format!("{start}{inner}{end}")
    }
}

fn para_xml(p: &Para, page_break_before: bool, links: &mut Links, marks: &mut Bookmarks) -> String {
    let mut extra = String::new();
    if let PKind::ListItem(m) = &p.kind {
        extra.push_str(&format!(
            "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>",
            m.level.min(8),
            m.list
        ));
    }
    let style = match &p.kind {
        PKind::ListItem(_) if p.style == "normal" => Some("ListParagraph".to_string()),
        _ => word_style(&p.style),
    };
    let pr = ppr_xml(style.as_deref(), &p.fmt, page_break_before, &extra, "");
    let names: Vec<&str> = p
        .seg
        .iter()
        .chain(p.bookmark.iter())
        .map(String::as_str)
        .collect();
    let body = marks.wrap(&names, runs_xml(&p.runs, links));
    format!("<w:p><w:pPr>{pr}</w:pPr>{body}</w:p>")
}

/// A text box as Word's own (wave 17): a DrawingML text box shape (`wps:wsp` with `txbx`),
/// anchored to its paragraph across the column with words above and below, so Word users can
/// move and resize it; a VML text box (`v:shape` with `v:textbox`) as the fallback for older
/// readers. The box grows to fit its words (`spAutoFit`); the height written is an estimate
/// that Word and LibreOffice correct when they lay the page out. `None` when a paragraph holds a
/// footnote or endnote, which Word does not allow in a text box.
fn text_box_xml(
    paras: &[Vec<Run>],
    seg: &Option<String>,
    id: u32,
    col_w: u32,
    links: &mut Links,
    marks: &mut Bookmarks,
) -> Option<String> {
    if paras
        .iter()
        .flatten()
        .any(|r| r.note.is_some() || r.endnote.is_some())
    {
        return None;
    }
    let ppr = "<w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr>";
    let content = |links: &mut Links, plain: bool| -> String {
        let mut x = String::from("<w:txbxContent>");
        for p in paras {
            let runs: Vec<Run> = if plain {
                // The fallback repeats the words without comments or index entries (a reader
                // that understands the shape never reads it; one that reads it must not count
                // them twice).
                p.iter()
                    .filter(|r| r.xe.is_none())
                    .map(|r| Run {
                        comments: Vec::new(),
                        ..r.clone()
                    })
                    .collect()
            } else {
                p.clone()
            };
            x.push_str(&format!("<w:p>{ppr}{}</w:p>", runs_xml(&runs, links)));
        }
        if paras.is_empty() {
            x.push_str(&format!("<w:p>{ppr}</w:p>"));
        }
        x.push_str("</w:txbxContent>");
        x
    };
    let main = content(links, false);
    let fallback = content(links, true);
    // The column's width; the height from the lines the words take (12 pt type, single spaced,
    // about two characters to the em), plus the box's insets.
    let w_pt = f64::from(col_w) / 20.0;
    let inner = (w_pt - 18.0).max(36.0);
    let per_line = (inner / 6.0).max(1.0);
    let lines: f64 = paras
        .iter()
        .map(|p| {
            let n: usize = p.iter().map(|r| r.text.chars().count()).sum();
            (n as f64 / per_line).ceil().max(1.0)
        })
        .sum::<f64>()
        .max(1.0);
    let h_pt = lines * 13.8 + 12.0;
    let (cx, cy) = ((w_pt * 12700.0) as u64, (h_pt * 12700.0) as u64);
    let anchor = format!(
        "<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing>\
         <wp:anchor distT=\"45720\" distB=\"45720\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"{rel}\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"0\">\
         <wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"column\"><wp:align>center</wp:align></wp:positionH>\
         <wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV>\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><wp:wrapTopAndBottom/>\
         <wp:docPr id=\"{id}\" name=\"Text Box {id}\"/><wp:cNvGraphicFramePr/>\
         <a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wps:wsp>\
         <wps:cNvSpPr txBox=\"1\"/>\
         <wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
         <a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill><a:miter lim=\"800000\"/></a:ln></wps:spPr>\
         <wps:txbx>{main}</wps:txbx>\
         <wps:bodyPr rot=\"0\" vert=\"horz\" wrap=\"square\" lIns=\"114300\" tIns=\"76200\" rIns=\"114300\" bIns=\"76200\" anchor=\"t\" anchorCtr=\"0\"><a:spAutoFit/></wps:bodyPr>\
         </wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>\
         <mc:Fallback><w:pict>\
         <v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>\
         <v:shape id=\"Text Box {id}\" o:spid=\"_x0000_s{spid}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:0;margin-top:0;width:{w_pt:.1}pt;height:{h_pt:.1}pt;z-index:{rel};mso-position-horizontal:center;mso-position-horizontal-relative:text;mso-position-vertical-relative:text;mso-wrap-style:square;v-text-anchor:top\" fillcolor=\"white\" strokeweight=\".75pt\">\
         <v:textbox style=\"mso-fit-shape-to-text:t\">{fallback}</v:textbox><w10:wrap type=\"topAndBottom\"/></v:shape>\
         </w:pict></mc:Fallback></mc:AlternateContent></w:r>",
        rel = 251_659_264 + id,
        spid = 2048 + id,
    );
    let names: Vec<&str> = seg.iter().map(String::as_str).collect();
    Some(format!(
        "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr>{}</w:p>",
        marks.wrap(&names, anchor)
    ))
}

/// One list's numbering: its own marker style at its level, Word's defaults at the others.
fn abstract_num(id: u32, ordered: bool, level: u8, style: &str) -> String {
    let lvls: String = (0..9u8)
        .map(|l| {
            let own = l == level;
            let (fmt, text) = if ordered {
                let st = if own { style } else { ["decimal", "lowerAlpha", "lowerRoman"][l as usize % 3] };
                let n = format!("%{}", l + 1);
                match st {
                    "decimalParen" => ("decimal", format!("{n})")),
                    "lowerAlpha" => ("lowerLetter", format!("{n}.")),
                    "lowerAlphaParen" => ("lowerLetter", format!("{n})")),
                    "upperAlpha" => ("upperLetter", format!("{n}.")),
                    "lowerRoman" => ("lowerRoman", format!("{n}.")),
                    "lowerRomanParen" => ("lowerRoman", format!("{n})")),
                    "upperRoman" => ("upperRoman", format!("{n}.")),
                    "outline" => (
                        "decimal",
                        format!("{}.", (1..=l + 1).map(|k| format!("%{k}")).collect::<Vec<_>>().join(".")),
                    ),
                    _ => ("decimal", format!("{n}.")),
                }
            } else {
                let st = if own { style } else if l % 2 == 0 { "disc" } else { "dash" };
                (
                    "bullet",
                    match st {
                        "circle" => "\u{25E6}",
                        "square" => "\u{25AA}",
                        "dash" => "\u{2013}",
                        _ => "\u{2022}",
                    }
                    .to_string(),
                )
            };
            let left = 720 * (l as u32 + 1);
            format!(
                "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/>\
                 <w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{left}\" w:hanging=\"360\"/></w:pPr></w:lvl>"
            )
        })
        .collect();
    format!("<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{lvls}</w:abstractNum>")
}

/// Word numbering for the paper's lists: one definition and one instance per list, so each
/// numbered list starts at its own first number (a list that continues another shares it).
fn numbering_xml(lists: &[(u32, bool, u8, u64, String)]) -> String {
    let mut x = format!("{XML}<w:numbering {NS}>");
    for (id, ordered, level, _, style) in lists {
        x.push_str(&abstract_num(*id, *ordered, *level, style));
    }
    for (id, _, level, start, _) in lists {
        x.push_str(&format!(
            "<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{id}\"/>\
             <w:lvlOverride w:ilvl=\"{level}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>"
        ));
    }
    x.push_str("</w:numbering>");
    x
}

fn border(side: &str, sz: u32, color: &str) -> String {
    format!("<w:{side} w:val=\"single\" w:sz=\"{sz}\" w:space=\"0\" w:color=\"{color}\"/>")
}

fn table_xml(t: &Table, text_w: u32, links: &mut Links, marks: &mut Bookmarks) -> String {
    let cols = t.columns();
    let total: u64 = t.widths.iter().map(|w| *w as u64).sum();
    let widths: Vec<u32> = if t.widths.len() == cols && total > 0 {
        t.widths
            .iter()
            .map(|w| (text_w as u64 * *w as u64 / total) as u32)
            .collect()
    } else {
        vec![text_w / cols as u32; cols]
    };
    let c = hex(t.border_color);
    let nil = |s: &str| format!("<w:{s} w:val=\"nil\"/>");
    let borders = match t.borders {
        Borders::Academic => format!(
            "{}{}{}{}{}{}",
            border("top", 8, &c),
            nil("left"),
            border("bottom", 8, &c),
            nil("right"),
            border("insideH", 4, &c),
            nil("insideV")
        ),
        Borders::All => ["top", "left", "bottom", "right", "insideH", "insideV"]
            .iter()
            .map(|s| border(s, 4, &c))
            .collect(),
        Borders::Outer => format!(
            "{}{}{}{}{}{}",
            border("top", 6, &c),
            border("left", 6, &c),
            border("bottom", 6, &c),
            border("right", 6, &c),
            nil("insideH"),
            nil("insideV")
        ),
        Borders::Horizontal => format!(
            "{}{}{}{}{}{}",
            border("top", 4, &c),
            nil("left"),
            border("bottom", 4, &c),
            nil("right"),
            border("insideH", 4, &c),
            nil("insideV")
        ),
        Borders::None => ["top", "left", "bottom", "right", "insideH", "insideV"]
            .iter()
            .map(|s| nil(s))
            .collect(),
    };
    let mut x = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{borders}</w:tblBorders>\
         <w:tblLayout w:type=\"fixed\"/><w:tblLook w:val=\"04A0\"/></w:tblPr><w:tblGrid>"
    );
    for w in &widths {
        x.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
    }
    x.push_str("</w:tblGrid>");
    let grid = t.grid();
    // Cells covered from above, by grid position: (the covering cell's column span).
    let mut covered: Vec<Vec<Option<u32>>> = vec![vec![None; cols]; t.rows.len()];
    for (ri, row) in t.rows.iter().enumerate() {
        for (ci, cell) in row.iter().enumerate() {
            let (_, gc) = grid[ri][ci];
            let end = (ri + cell.rowspan.max(1) as usize).min(t.rows.len());
            for row in covered.iter_mut().take(end).skip(ri + 1) {
                row[gc] = Some(cell.colspan.max(1));
            }
        }
    }
    for (ri, row) in t.rows.iter().enumerate() {
        let head = t.header.get(ri).copied().unwrap_or(false);
        x.push_str(if head && t.repeat_header {
            "<w:tr><w:trPr><w:tblHeader/></w:trPr>"
        } else {
            "<w:tr>"
        });
        let starts: Vec<(usize, &Cell)> = row
            .iter()
            .enumerate()
            .map(|(ci, c)| (grid[ri][ci].1, c))
            .collect();
        let mut g = 0;
        while g < cols {
            if let Some((_, cell)) = starts.iter().find(|(gc, _)| *gc == g) {
                let span = cell.colspan.max(1) as usize;
                let w: u32 = widths[g..(g + span).min(cols)].iter().sum();
                let mut pr = format!("<w:tcW w:w=\"{w}\" w:type=\"dxa\"/>");
                if span > 1 {
                    pr.push_str(&format!("<w:gridSpan w:val=\"{span}\"/>"));
                }
                if cell.rowspan > 1 {
                    pr.push_str("<w:vMerge w:val=\"restart\"/>");
                }
                if head && t.borders == Borders::Academic {
                    pr.push_str(&format!("<w:tcBorders>{}</w:tcBorders>", border("bottom", 8, &c)));
                }
                if let Some(s) = cell.shade {
                    pr.push_str(&format!(
                        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                        hex(s)
                    ));
                }
                pr.push_str(match cell.valign {
                    VAlign::Top => "",
                    VAlign::Middle => "<w:vAlign w:val=\"center\"/>",
                    VAlign::Bottom => "<w:vAlign w:val=\"bottom\"/>",
                });
                let runs: Vec<Run> = cell
                    .runs
                    .iter()
                    .cloned()
                    .map(|r| Run {
                        bold: r.bold || head || cell.header,
                        ..r
                    })
                    .collect();
                let mut body = runs_xml(&runs, links);
                if ri == 0 && g == 0 {
                    if let Some(s) = &t.seg {
                        body = marks.wrap(&[s.as_str()], body);
                    }
                }
                x.push_str(&format!(
                    "<w:tc><w:tcPr>{pr}</w:tcPr><w:p><w:pPr><w:spacing w:line=\"276\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/><w:jc w:val=\"{}\"/></w:pPr>{body}</w:p></w:tc>",
                    jc(cell.align)
                ));
                g += span;
            } else if let Some(span) = covered[ri][g] {
                let span = span as usize;
                let w: u32 = widths[g..(g + span).min(cols)].iter().sum();
                let gs = if span > 1 {
                    format!("<w:gridSpan w:val=\"{span}\"/>")
                } else {
                    String::new()
                };
                x.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{gs}<w:vMerge/></w:tcPr><w:p/></w:tc>"
                ));
                g += span;
            } else {
                // A short row: an empty cell keeps the grid.
                x.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p/></w:tc>",
                    widths[g]
                ));
                g += 1;
            }
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
    x
}

fn toc_xml(
    t: &Toc,
    text_w: u32,
    links: &mut Links,
    marks: &mut Bookmarks,
    page_break_before: bool,
) -> String {
    let mut x = String::new();
    let mut brk = page_break_before;
    if let Some(title) = &t.title {
        let mut p = Para::new(PKind::Front, "title", vec![Run::plain(title)]);
        p.fmt.keep_next = Some(true);
        x.push_str(&para_xml(&p, brk, links, marks));
        brk = false;
    }
    let levels = t.entries.iter().map(|e| e.level).max().unwrap_or(3).max(1);
    let tabs = format!("<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{text_w}\"/></w:tabs>");
    let entry = |e: &crate::model::TocEntry, k: usize| {
        let link = format!(
            "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">{}<w:r><w:tab/></w:r>{}</w:hyperlink>",
            esc(&e.target),
            text_xml(&e.text, ""),
            field(&format!("PAGEREF {} \\h", e.target), &e.page, "")
        );
        let style = if t.kind == "contents" {
            format!("TOC{}", e.level.clamp(1, 6))
        } else {
            "TableofFigures".into()
        };
        let pb = if k == 0 && brk { "<w:pageBreakBefore/>" } else { "" };
        (style, pb, link)
    };
    if t.entries.is_empty() {
        let what = match t.kind.as_str() {
            "figures" => "No figures yet.",
            "tables" => "No tables yet.",
            "listings" => "No listings yet.",
            _ => "No headings yet.",
        };
        x.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"TOC1\"/></w:pPr>{}</w:p>",
            text_xml(what, "")
        ));
        return x;
    }
    let n = t.entries.len();
    for (k, e) in t.entries.iter().enumerate() {
        let (style, pb, link) = entry(e, k);
        // Contents are a Word TOC field (refreshed with F9); lists of figures and tables are
        // entries whose page numbers are fields.
        let begin = if t.kind == "contents" && k == 0 {
            format!(
                "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-{levels}\" \\h \\z \\u </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>"
            )
        } else {
            String::new()
        };
        let end = if t.kind == "contents" && k + 1 == n {
            "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>"
        } else {
            ""
        };
        x.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{pb}{tabs}</w:pPr>{begin}{link}{end}</w:p>"
        ));
    }
    x
}

/// A header or footer: left, centred and right text on one line, with fields for the page
/// number and the number of pages.
fn hf_xml(tag: &str, hf: &crate::model::HeaderFooterText, doc: &Doc, s: &Section) -> String {
    let w = s.text_width();
    let part = |t: &str| -> String {
        let mut out = String::new();
        let mut rest = t.to_string();
        // Fields other than page numbers are filled in now.
        rest = crate::model::fill_fields(&rest, doc, "{page}", "{pages}");
        while !rest.is_empty() {
            let next = [("{page}", "PAGE"), ("{pages}", "NUMPAGES")]
                .iter()
                .filter_map(|(k, f)| rest.find(k).map(|i| (i, *k, *f)))
                .min_by_key(|x| x.0);
            match next {
                Some((i, k, f)) => {
                    out.push_str(&text_xml(&rest[..i], ""));
                    out.push_str(&field(f, "1", ""));
                    rest = rest[i + k.len()..].to_string();
                }
                None => {
                    out.push_str(&text_xml(&rest, ""));
                    rest.clear();
                }
            }
        }
        out
    };
    let body = if hf.is_empty() {
        "<w:p/>".to_string()
    } else {
        format!(
            "<w:p><w:pPr><w:tabs><w:tab w:val=\"center\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:pos=\"{w}\"/></w:tabs>\
             <w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr>{}<w:r><w:tab/></w:r>{}<w:r><w:tab/></w:r>{}</w:p>",
            w / 2,
            part(&hf.left),
            part(&hf.center),
            part(&hf.right)
        )
    };
    format!("{XML}<w:{tag} {NS}>{body}</w:{tag}>")
}

#[derive(Default)]
struct Parts {
    /// (part name, content) of headers and footers.
    files: Vec<(String, String)>,
    rels: String,
    types: String,
}

/// Word's name for a number format.
fn num_fmt(f: NumberFormat) -> &'static str {
    match f {
        NumberFormat::Decimal => "decimal",
        NumberFormat::LowerRoman => "lowerRoman",
        NumberFormat::UpperRoman => "upperRoman",
        NumberFormat::LowerLetter => "lowerLetter",
        NumberFormat::UpperLetter => "upperLetter",
    }
}

/// The index as Word's INDEX field, its result the entries as Folio laid them out (Word's
/// Update Field rebuilds it from the XE fields in the paper).
fn index_xml(
    x: &crate::model::Index,
    links: &mut Links,
    marks: &mut Bookmarks,
    page_break_before: bool,
) -> String {
    let mut out = String::new();
    let mut brk = page_break_before;
    if let Some(title) = &x.title {
        let mut p = Para::new(PKind::Front, "title", vec![Run::plain(title)]);
        p.fmt.keep_next = Some(true);
        out.push_str(&para_xml(&p, brk, links, marks));
        brk = false;
    }
    // Word's switches: \e the separator before pages, \c the columns, \h a letter heading.
    let begin = format!(
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> INDEX \\e \", \" \\c \"{}\" {}</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
        x.columns.max(1),
        if x.letters { "\\h \"A\" " } else { "" }
    );
    let end = "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";
    // (style, runs): letter headings in Word's "Index Heading", entries in Index 1 / Index 2.
    let lines: Vec<(&str, String)> = if x.entries.is_empty() {
        vec![("Index1", text_xml("No index entries yet.", ""))]
    } else {
        x.grouped()
            .into_iter()
            .map(|(letter, e)| match (letter, e) {
                (Some(l), _) => ("IndexHeading", text_xml(&l, "")),
                (None, Some(e)) => {
                    let runs: String = x
                        .line_runs(e)
                        .iter()
                        .map(|r| text_xml(&r.text, if r.italic { "<w:rPr><w:i/></w:rPr>" } else { "" }))
                        .collect();
                    (if e.sub.is_some() { "Index2" } else { "Index1" }, runs)
                }
                (None, None) => ("Index1", String::new()),
            })
            .collect()
    };
    let n = lines.len();
    for (k, (style, runs)) in lines.iter().enumerate() {
        let pb = if k == 0 && brk { "<w:pageBreakBefore/>" } else { "" };
        out.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{pb}</w:pPr>{}{}{}</w:p>",
            if k == 0 { begin.as_str() } else { "" },
            runs,
            if k + 1 == n { end } else { "" }
        ));
    }
    out
}

fn sect_xml(s: &Section, doc: &Doc, parts: &mut Parts) -> String {
    sect_xml_notes(s, doc, parts, false)
}

/// A section's properties; `no_endnotes`: its endnotes wait for a later section (they are
/// collected before the references, ADR-0072).
fn sect_xml_notes(s: &Section, doc: &Doc, parts: &mut Parts, no_endnotes: bool) -> String {
    let mut refs = String::new();
    let mut add = |kind: &str, tag: &str, hf: &crate::model::HeaderFooterText| {
        let n = parts.files.len() + 1;
        let name = format!("{tag}{n}.xml");
        let rid = format!("rIdHF{n}");
        parts.files.push((
            format!("word/{name}"),
            hf_xml(if tag == "header" { "hdr" } else { "ftr" }, hf, doc, s),
        ));
        parts.rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{tag}\" Target=\"{name}\"/>"
        ));
        parts.types.push_str(&format!(
            "<Override PartName=\"/word/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{tag}+xml\"/>"
        ));
        refs.push_str(&format!("<w:{tag}Reference w:type=\"{kind}\" r:id=\"{rid}\"/>"));
    };
    add("default", "header", &s.header);
    if s.different_first {
        add("first", "header", &s.first_header);
    }
    if s.odd_even {
        add("even", "header", &s.even_header);
    }
    add("default", "footer", &s.footer);
    if s.different_first {
        add("first", "footer", &s.first_footer);
    }
    if s.odd_even {
        add("even", "footer", &s.even_footer);
    }
    let start = match s.start {
        Start::NextPage => "nextPage",
        Start::Continuous => "continuous",
        Start::OddPage => "oddPage",
        Start::EvenPage => "evenPage",
    };
    let orient = if s.landscape {
        " w:orient=\"landscape\""
    } else {
        ""
    };
    let ln = if s.line_numbers {
        format!(
            "<w:lnNumType w:countBy=\"1\" w:distance=\"360\" w:restart=\"{}\"/>",
            match s.line_restart {
                LineNumberRestart::Page => "newPage",
                LineNumberRestart::Section => "newSection",
                LineNumberRestart::Continuous => "continuous",
            }
        )
    } else {
        String::new()
    };
    let fmt = match s.number_format {
        NumberFormat::Decimal => "decimal",
        NumberFormat::LowerRoman => "lowerRoman",
        NumberFormat::UpperRoman => "upperRoman",
        NumberFormat::LowerLetter => "lowerLetter",
        NumberFormat::UpperLetter => "upperLetter",
    };
    let pg_start = s
        .number_start
        .map(|n| format!(" w:start=\"{n}\""))
        .unwrap_or_default();
    format!(
        "{refs}<w:footnotePr><w:numFmt w:val=\"{}\"/></w:footnotePr><w:endnotePr><w:numFmt w:val=\"{}\"/></w:endnotePr><w:type w:val=\"{start}\"/>\
         <w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/>\
         <w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"{}\"/>\
         {ln}<w:pgNumType w:fmt=\"{fmt}\"{pg_start}/><w:cols w:num=\"{}\" w:space=\"{}\"/>{}{}",
        num_fmt(doc.footnote_format),
        num_fmt(doc.endnote_format),
        s.width,
        s.height,
        s.top,
        s.right,
        s.bottom,
        s.left,
        s.gutter,
        s.columns,
        s.gap,
        if no_endnotes { "<w:noEndnote/>" } else { "" },
        if s.different_first { "<w:titlePg/>" } else { "" }
    )
}

fn style_xml(id: &str, name: &str, s: &Style, outline: Option<u8>, extra_ppr: &str) -> String {
    let f = ParaFmt {
        align: Some(s.align),
        line: Some(s.line),
        before: Some(s.before),
        after: Some(s.after),
        left: Some(s.left),
        right: (s.right != 0).then_some(s.right),
        first: Some(s.first),
        keep_next: Some(s.keep_next),
        keep_lines: Some(s.keep_lines),
        page_break_before: Some(s.page_break_before),
        widow: Some(s.widow),
        tabs: None,
        no_hyphen: None,
    };
    let mut ppr = ppr_xml(None, &f, false, "", extra_ppr);
    if let Some(l) = outline {
        ppr.push_str(&format!("<w:outlineLvl w:val=\"{l}\"/>"));
    }
    let mut rpr = fonts_xml(s.font);
    if s.bold {
        rpr.push_str("<w:b/>");
    }
    if s.italic {
        rpr.push_str("<w:i/>");
    }
    if s.small_caps {
        rpr.push_str("<w:smallCaps/>");
    }
    rpr.push_str(&format!(
        "<w:color w:val=\"{}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/>",
        hex(s.color),
        s.size,
        s.size
    ));
    if s.underline {
        rpr.push_str("<w:u w:val=\"single\"/>");
    }
    let default = if id == "Normal" { " w:default=\"1\"" } else { "" };
    let based = if id == "Normal" {
        String::new()
    } else {
        "<w:basedOn w:val=\"Normal\"/>".into()
    };
    let next = if outline.is_some() || id == "Title" {
        "<w:next w:val=\"Normal\"/>"
    } else {
        ""
    };
    format!(
        "<w:style w:type=\"paragraph\"{default} w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{based}{next}<w:qFormat/>\
         <w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>"
    )
}

fn styles_xml(doc: &Doc) -> String {
    let get = |k: &str| doc.styles.get(k).cloned();
    let normal = get("normal").expect("normal style");
    let mut x = format!(
        "{XML}<w:styles {NS}>\
         <w:docDefaults><w:rPrDefault><w:rPr>{}\
         <w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/><w:lang w:val=\"{}\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"{}\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>",
        fonts_xml(normal.font),
        normal.size,
        normal.size,
        // Word hyphenates and checks spelling in the run's language (ADR-0076).
        esc(doc.language.as_deref().unwrap_or("en-US")),
        normal.line
    );
    x.push_str(&style_xml("Normal", "Normal", &normal, None, ""));
    for (id, word, name, outline) in [
        ("title", "Title", "Title", None),
        ("heading1", "Heading1", "heading 1", Some(0)),
        ("heading2", "Heading2", "heading 2", Some(1)),
        ("heading3", "Heading3", "heading 3", Some(2)),
        ("heading4", "Heading4", "heading 4", Some(3)),
        ("heading5", "Heading5", "heading 5", Some(4)),
        ("heading6", "Heading6", "heading 6", Some(5)),
        ("quote", "Quote", "Quote", None),
        ("caption", "Caption", "caption", None),
        ("abstract", "Abstract", "Abstract", None),
        ("references", "Bibliography", "Bibliography", None),
    ] {
        if let Some(s) = get(id) {
            x.push_str(&style_xml(word, name, &s, outline, ""));
        }
    }
    let toc = get("toc").unwrap_or_else(|| normal.clone());
    for l in 1..=6u8 {
        let s = Style {
            left: 360 * (l as i32 - 1),
            first: 0,
            ..toc.clone()
        };
        x.push_str(&style_xml(&format!("TOC{l}"), &format!("toc {l}"), &s, None, ""));
    }
    x.push_str(&style_xml(
        "TableofFigures",
        "table of figures",
        &Style { first: 0, ..toc },
        None,
        "",
    ));
    x.push_str(
        "<w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/></w:style>\
         <w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"EndnoteText\"><w:name w:val=\"endnote text\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"EndnoteReference\"><w:name w:val=\"endnote reference\"/><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Index1\"><w:name w:val=\"index 1\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"240\" w:hanging=\"240\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Index2\"><w:name w:val=\"index 2\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"480\" w:hanging=\"240\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"IndexHeading\"><w:name w:val=\"index heading\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Index1\"/>\
         <w:pPr><w:keepNext/><w:spacing w:before=\"160\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr><w:rPr><w:b/><w:bCs/></w:rPr></w:style>",
    );
    x.push_str(crate::mathcode::DOCX_STYLES);
    x.push_str("</w:styles>");
    x
}

/// Every place something in the paper links to, and the bookmarks the student named.
fn wanted(doc: &Doc) -> HashSet<String> {
    let mut w = HashSet::new();
    let runs = |rs: &[Run], w: &mut HashSet<String>| {
        for r in rs {
            w.extend(r.anchor.iter().cloned());
            w.extend(r.page_of.iter().cloned());
        }
    };
    for b in &doc.blocks {
        match b {
            Block::P(p) => {
                runs(&p.runs, &mut w);
                w.extend(p.bookmark.iter().cloned());
            }
            Block::Table(t) => {
                for c in t.rows.iter().flatten() {
                    runs(&c.runs, &mut w);
                }
            }
            Block::Toc(t) => w.extend(t.entries.iter().map(|e| e.target.clone())),
            _ => {}
        }
    }
    for n in doc.notes.iter().chain(doc.endnotes.iter()) {
        runs(n, &mut w);
    }
    w
}

pub fn write(doc: &Doc, assets: &Assets) -> Vec<u8> {
    let mut body = String::new();
    let mut rels = String::new();
    let mut media: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pending_break = false;
    let mut pic = 0u32;
    let mut links = Links::default();
    let (comments_xml, comments_ext, comment_ids) = comments_parts(doc);
    let commented = !doc.comments.is_empty();
    links.comments = comment_ids;
    let mut marks = Bookmarks {
        wanted: wanted(doc),
        next: 0,
    };
    let mut lists: Vec<(u32, bool, u8, u64, String)> = Vec::new();
    let mut parts = Parts::default();
    let mut sec = 0usize;
    // Endnotes collected before the references: every section before them keeps its endnotes
    // for the section that ends there (ADR-0072).
    let by_section =
        !doc.endnotes.is_empty() && doc.endnote_place == crate::model::EndnotePlace::EndOfSection;
    // At the end of each section: Word prints them itself (`sectEnd`); the last section's
    // section ends where they are collected, before the references (ADR-0076).
    let last_section_notes = doc
        .blocks
        .iter()
        .rposition(|b| matches!(b, Block::SectionEndnotes(_)))
        .filter(|i| by_section && i + 1 < doc.blocks.len());
    let endnotes_early = !doc.endnotes.is_empty()
        && doc.endnote_place == crate::model::EndnotePlace::BeforeReferences
        // (Only when something follows them: otherwise the end of the document is the place.)
        && doc
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Endnotes))
            .is_some_and(|i| i + 1 < doc.blocks.len());
    let mut endnotes_done = false;
    let mut skip_break = false;
    let section = |i: usize| &doc.sections[i.min(doc.sections.len() - 1)];
    for (bi, b) in doc.blocks.iter().enumerate() {
        let s = section(sec);
        let col_w = (s.text_width() - s.gap * (s.columns as u32 - 1)) / s.columns.max(1) as u32;
        if let Block::P(Para {
            kind: PKind::ListItem(m),
            ..
        }) = b
        {
            if !lists.iter().any(|l| l.0 == m.list) {
                lists.push((m.list, m.ordered, m.level.min(8), m.start, m.style.clone()));
            }
        }
        match b {
            Block::PageBreak if std::mem::take(&mut skip_break) => {}
            Block::PageBreak => {
                if pending_break {
                    body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
                }
                pending_break = true;
            }
            Block::SectionBreak(n) => {
                // The section before ends here; its properties sit in this paragraph.
                let pb = if std::mem::take(&mut pending_break) {
                    "<w:pageBreakBefore/>"
                } else {
                    ""
                };
                // Sections Folio sets around a two-column index keep their endnotes for the
                // student's section they are in.
                let around = by_section && doc.sections[*n].around_index;
                body.push_str(&format!(
                    "<w:p><w:pPr>{pb}<w:sectPr>{}</w:sectPr></w:pPr></w:p>",
                    sect_xml_notes(s, doc, &mut parts, (endnotes_early && !endnotes_done) || around)
                ));
                sec = *n;
            }
            Block::SectionEndnotes(_) => {
                if last_section_notes == Some(bi) {
                    pending_break = false;
                    body.push_str(&format!(
                        "<w:p><w:pPr><w:sectPr>{}</w:sectPr></w:pPr></w:p>",
                        sect_xml(s, doc, &mut parts)
                    ));
                    skip_break = true;
                }
            }
            Block::Endnotes => {
                // Word prints endnotes itself: at the end of the document, or (before the
                // references) at the end of a section that ends here. The references then start
                // their own section on a new page.
                if endnotes_early {
                    pending_break = false;
                    body.push_str(&format!(
                        "<w:p><w:pPr><w:sectPr>{}</w:sectPr></w:pPr></w:p>",
                        sect_xml(s, doc, &mut parts)
                    ));
                    endnotes_done = true;
                    skip_break = true;
                }
            }
            Block::Index(x) => {
                body.push_str(&index_xml(
                    x,
                    &mut links,
                    &mut marks,
                    std::mem::take(&mut pending_break),
                ));
            }
            Block::P(p) => {
                body.push_str(&para_xml(p, pending_break, &mut links, &mut marks));
                pending_break = false;
            }
            Block::Equation { latex, number } => {
                if std::mem::take(&mut pending_break) {
                    body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
                }
                body.push_str(&crate::mathcode::docx_equation(latex, number.as_deref()));
            }
            Block::Code(c) => {
                if std::mem::take(&mut pending_break) {
                    body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
                }
                body.push_str(&crate::mathcode::docx_code(c));
            }
            Block::Rule => {
                let pb = if std::mem::take(&mut pending_break) {
                    "<w:pageBreakBefore/>"
                } else {
                    ""
                };
                body.push_str(&format!(
                    "<w:p><w:pPr>{pb}<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"555555\"/></w:pBdr>\
                     <w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr></w:p>"
                ));
            }
            Block::Toc(t) => {
                body.push_str(&toc_xml(
                    t,
                    col_w,
                    &mut links,
                    &mut marks,
                    std::mem::take(&mut pending_break),
                ));
            }
            Block::Table(t) => {
                if pending_break {
                    body.push_str("<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>");
                    pending_break = false;
                }
                body.push_str(&table_xml(t, col_w, &mut links, &mut marks));
            }
            Block::TextBox { paras, seg } => {
                if pending_break {
                    body.push_str("<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>");
                    pending_break = false;
                }
                pic += 1;
                match text_box_xml(paras, seg, pic, col_w, &mut links, &mut marks) {
                    Some(x) => body.push_str(&x),
                    // Word allows no footnote or endnote in a text box: a box holding one is
                    // written as a one-cell table with a box border, as before (ADR-0074).
                    None => body.push_str(&table_xml(
                        &crate::model::text_box_table(paras, seg),
                        col_w,
                        &mut links,
                        &mut marks,
                    )),
                }
            }
            Block::Image {
                asset_id,
                alt,
                layout,
            } => {
                let brk = if std::mem::take(&mut pending_break) {
                    "<w:pageBreakBefore/>"
                } else {
                    ""
                };
                match assets.get(asset_id).and_then(Asset::picture) {
                    Some(a) => {
                        let (pw, ph) = (a.width(), a.height());
                        pic += 1;
                        let room_h = (s.height - s.top - s.bottom) as f64 / 20.0 - 48.0;
                        // Sized as shown (cropped, then turned); Word gets the whole original
                        // with the crop as `a:srcRect` and the turn and mirroring on the shape, so
                        // Word users can still undo them (Picture Format › Reset, wave 17).
                        let (vw, vh) = layout.shown_px(pw, ph);
                        let (w, h) = layout.fit(vw, vh, col_w as f64 / 20.0, room_h.max(72.0));
                        let (cx, cy) = ((w * 12700.0) as i64, (h * 12700.0) as i64);
                        // The shape before its turn: a quarter turn swaps its sides; the space the
                        // turned picture takes is told to Word as the effect extent.
                        let (sx, sy) = if layout.sideways() { (cy, cx) } else { (cx, cy) };
                        let effect = format!(
                            "<wp:effectExtent l=\"{0}\" t=\"{1}\" r=\"{0}\" b=\"{1}\"/>",
                            (cx - sx) / 2,
                            (cy - sy) / 2
                        );
                        let src_rect = if layout.crop == [0; 4] {
                            String::new()
                        } else {
                            let [t, r, b, l] = layout.crop.map(|v| u32::from(v) * 100);
                            format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
                        };
                        let xfrm_attrs = format!(
                            "{}{}{}",
                            if layout.rotate != 0 {
                                format!(" rot=\"{}\"", u32::from(layout.rotate) * 60_000)
                            } else {
                                String::new()
                            },
                            if layout.flip_h { " flipH=\"1\"" } else { "" },
                            if layout.flip_v { " flipV=\"1\"" } else { "" },
                        );
                        let name = format!("image{pic}.png");
                        rels.push_str(&format!(
                            "<Relationship Id=\"rIdImg{pic}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>"
                        ));
                        media.push((format!("word/media/{name}"), a.to_png()));
                        let alt = esc(alt);
                        let jc = match layout.align {
                            HAlign::Left => "left",
                            HAlign::Center => "center",
                            HAlign::Right => "right",
                        };
                        // In line: the picture on its own line, aligned like a paragraph. Square and
                        // top-and-bottom: anchored to this paragraph at the chosen side, with Word's
                        // own wrapping (ADR-0074).
                        let (open, close) = match layout.wrap {
                            Wrap::Inline => (
                                format!("<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{sx}\" cy=\"{sy}\"/>{effect}"),
                                "</wp:inline>",
                            ),
                            wrap => {
                                let how = if wrap == Wrap::Square {
                                    "<wp:wrapSquare wrapText=\"bothSides\"/>"
                                } else {
                                    "<wp:wrapTopAndBottom/>"
                                };
                                (
                                    format!(
                                        "<wp:anchor distT=\"0\" distB=\"91440\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"{pic}\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"0\">\
                                         <wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"column\"><wp:align>{jc}</wp:align></wp:positionH>\
                                         <wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV>\
                                         <wp:extent cx=\"{sx}\" cy=\"{sy}\"/>{effect}{how}"
                                    ),
                                    "</wp:anchor>",
                                )
                            }
                        };
                        body.push_str(&format!(
                            "<w:p><w:pPr>{brk}<w:ind w:firstLine=\"0\"/><w:jc w:val=\"{jc}\"/></w:pPr><w:r><w:drawing>{open}\
                             <wp:docPr id=\"{pic}\" name=\"Picture {pic}\" descr=\"{alt}\"/>\
                             <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic>\
                             <pic:nvPicPr><pic:cNvPr id=\"{pic}\" name=\"{name}\" descr=\"{alt}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                             <pic:blipFill><a:blip r:embed=\"rIdImg{pic}\"/>{src_rect}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                             <pic:spPr><a:xfrm{xfrm_attrs}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{sx}\" cy=\"{sy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
                             </pic:pic></a:graphicData></a:graphic>{close}</w:drawing></w:r></w:p>"
                        ));
                    }
                    None => body.push_str(&format!(
                        "<w:p><w:pPr>{brk}<w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                        esc(&placeholder(assets, asset_id, alt))
                    )),
                }
            }
        }
    }
    if pending_break {
        body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
    }
    let last = sect_xml(section(sec), doc, &mut parts);
    body.push_str(&format!("<w:sectPr>{last}</w:sectPr>"));
    let document = format!("{XML}<w:document {NS}><w:body>{body}</w:body></w:document>");

    let mut footnotes = format!(
        "{XML}<w:footnotes {NS}>\
         <w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:separator/></w:r></w:p></w:footnote>\
         <w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>"
    );
    let mut note_links = Links::default();
    for (i, n) in doc.notes.iter().enumerate() {
        footnotes.push_str(&format!(
            "<w:footnote w:id=\"{}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr>\
             <w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r>\
             <w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{}</w:p></w:footnote>",
            i + 1,
            runs_xml(n, &mut note_links)
        ));
    }
    footnotes.push_str("</w:footnotes>");

    let styles = styles_xml(doc);
    let mirror = doc.sections.iter().any(|s| s.mirror);
    let odd_even = doc.sections.iter().any(|s| s.odd_even);
    let settings = format!(
        "{XML}<w:settings {NS}>{}<w:defaultTabStop w:val=\"720\"/>{}{}<w:footnotePr><w:numFmt w:val=\"{}\"/><w:footnote w:id=\"-1\"/><w:footnote w:id=\"0\"/></w:footnotePr>\
         <w:endnotePr><w:pos w:val=\"{}\"/><w:numFmt w:val=\"{}\"/><w:endnote w:id=\"-1\"/><w:endnote w:id=\"0\"/></w:endnotePr>\
         <w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>",
        if mirror { "<w:mirrorMargins/>" } else { "" },
        // Word hyphenates automatically where asked (a paragraph can say not to).
        if doc.hyphenate { "<w:autoHyphenation/>" } else { "" },
        if odd_even { "<w:evenAndOddHeaders/>" } else { "" },
        num_fmt(doc.footnote_format),
        if endnotes_early || by_section { "sectEnd" } else { "docEnd" },
        num_fmt(doc.endnote_format)
    );
    let mut endnotes = format!(
        "{XML}<w:endnotes {NS}>\
         <w:endnote w:type=\"separator\" w:id=\"-1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:separator/></w:r></w:p></w:endnote>\
         <w:endnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:continuationSeparator/></w:r></w:p></w:endnote>"
    );
    let mut endnote_links = Links::default();
    for (i, n) in doc.endnotes.iter().enumerate() {
        endnotes.push_str(&format!(
            "<w:endnote w:id=\"{}\"><w:p><w:pPr><w:pStyle w:val=\"EndnoteText\"/></w:pPr>\
             <w:r><w:rPr><w:rStyle w:val=\"EndnoteReference\"/></w:rPr><w:endnoteRef/></w:r>\
             <w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{}</w:p></w:endnote>",
            i + 1,
            runs_xml(n, &mut endnote_links)
        ));
    }
    endnotes.push_str("</w:endnotes>");
    let doc_rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>\
         <Relationship Id=\"rIdFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>\
         <Relationship Id=\"rIdEndnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes\" Target=\"endnotes.xml\"/>\
         {}{}{rels}{}{}</Relationships>",
        parts.rels,
        if lists.is_empty() {
            ""
        } else {
            "<Relationship Id=\"rIdNumbering\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>"
        },
        links.rels,
        if commented {
            "<Relationship Id=\"rIdComments\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>\
             <Relationship Id=\"rIdCommentsEx\" Type=\"http://schemas.microsoft.com/office/2011/relationships/commentsExtended\" Target=\"commentsExtended.xml\"/>"
        } else {
            ""
        }
    );
    let root_rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>\
         </Relationships>"
    );
    let types = format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
         <Default Extension=\"gif\" ContentType=\"image/gif\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
         <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
         <Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
         <Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/>\
         <Override PartName=\"/word/endnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml\"/>\
         {}{}{}\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         <Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
         </Types>",
        parts.types,
        if lists.is_empty() {
            ""
        } else {
            "<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>"
        },
        if commented {
            "<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>\
             <Override PartName=\"/word/commentsExtended.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml\"/>"
        } else {
            ""
        }
    );
    let core = format!(
        "{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>",
        esc(&doc.title)
    );
    let app = format!(
        "{XML}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Folio</Application></Properties>"
    );

    let mut z = Zip::new();
    z.add("[Content_Types].xml", types.as_bytes());
    z.add("_rels/.rels", root_rels.as_bytes());
    z.add("docProps/core.xml", core.as_bytes());
    z.add("docProps/app.xml", app.as_bytes());
    z.add("word/document.xml", document.as_bytes());
    z.add("word/_rels/document.xml.rels", doc_rels.as_bytes());
    z.add("word/styles.xml", styles.as_bytes());
    z.add("word/settings.xml", settings.as_bytes());
    z.add("word/footnotes.xml", footnotes.as_bytes());
    z.add("word/endnotes.xml", endnotes.as_bytes());
    for (name, content) in &parts.files {
        z.add(name, content.as_bytes());
    }
    if !lists.is_empty() {
        z.add("word/numbering.xml", numbering_xml(&lists).as_bytes());
    }
    if commented {
        z.add("word/comments.xml", comments_xml.as_bytes());
        z.add("word/commentsExtended.xml", comments_ext.as_bytes());
    }
    if !note_links.rels.is_empty() {
        z.add(
            "word/_rels/footnotes.xml.rels",
            format!(
                "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
                note_links.rels
            )
            .as_bytes(),
        );
    }
    if !endnote_links.rels.is_empty() {
        z.add(
            "word/_rels/endnotes.xml.rels",
            format!(
                "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
                endnote_links.rels
            )
            .as_bytes(),
        );
    }
    for (name, bytes) in &media {
        z.add(name, bytes);
    }
    z.finish()
}
