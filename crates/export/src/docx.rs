//! DOCX (WordprocessingML) written by hand: Letter pages with one-inch margins, Times New Roman
//! 12 pt, double spacing, a page-number header, real Word footnotes, hanging-indent references,
//! tables and inline images.

use crate::html::esc;
use crate::img;
use crate::model::{Align, Block, Doc, PKind, Para, Run};
use crate::zip::Zip;
use crate::Assets;

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn run_xml(r: &Run) -> String {
    if r.line_break {
        return "<w:r><w:br/></w:r>".into();
    }
    if let Some(n) = r.note {
        return format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{n}\"/></w:r>");
    }
    if r.text.is_empty() {
        return String::new();
    }
    let mut pr = String::new();
    if r.bold {
        pr.push_str("<w:b/>");
    }
    if r.italic {
        pr.push_str("<w:i/>");
    }
    if r.underline {
        pr.push_str("<w:u w:val=\"single\"/>");
    }
    let pr = if pr.is_empty() {
        pr
    } else {
        format!("<w:rPr>{pr}</w:rPr>")
    };
    format!(
        "<w:r>{pr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        esc(&r.text)
    )
}

fn runs_xml(rs: &[Run]) -> String {
    rs.iter().map(run_xml).collect()
}

fn para_xml(p: &Para, page_break_before: bool) -> String {
    let mut pr = String::new();
    let left = p.indent as u32 * 720;
    match &p.kind {
        PKind::Heading(l) => pr.push_str(&format!("<w:pStyle w:val=\"Heading{l}\"/>")),
        PKind::Caption => pr.push_str("<w:pStyle w:val=\"Caption\"/>"),
        PKind::Reference => pr.push_str("<w:pStyle w:val=\"Bibliography\"/>"),
        _ => {}
    }
    if page_break_before {
        pr.push_str("<w:pageBreakBefore/>");
    }
    match &p.kind {
        PKind::Body => pr.push_str(&format!("<w:ind w:left=\"{left}\" w:firstLine=\"720\"/>")),
        PKind::Quote => pr.push_str(&format!("<w:ind w:left=\"{left}\"/>")),
        PKind::ListItem(_) => pr.push_str(&format!("<w:ind w:left=\"{left}\" w:hanging=\"360\"/>")),
        _ => {}
    }
    if p.align == Align::Center {
        pr.push_str("<w:jc w:val=\"center\"/>");
    }
    let marker = match &p.kind {
        PKind::ListItem(m) => format!(
            "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r><w:r><w:tab/></w:r>",
            esc(m)
        ),
        _ => String::new(),
    };
    format!("<w:p><w:pPr>{pr}</w:pPr>{marker}{}</w:p>", runs_xml(&p.runs))
}

fn media_ext(t: &str) -> Option<&'static str> {
    match t {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpeg"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

pub fn write(doc: &Doc, assets: &Assets) -> Vec<u8> {
    let mut body = String::new();
    let mut rels = String::new();
    let mut media: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pending_break = false;
    let mut pic = 0u32;
    for b in &doc.blocks {
        match b {
            Block::PageBreak => {
                if pending_break {
                    body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
                }
                pending_break = true;
            }
            Block::P(p) => {
                body.push_str(&para_xml(p, pending_break));
                pending_break = false;
            }
            Block::Table(t) => {
                if pending_break {
                    body.push_str("<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>");
                    pending_break = false;
                }
                let cols = t.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                let w = 9360 / cols as u32;
                body.push_str(
                    "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>\
                    <w:top w:val=\"single\" w:sz=\"8\" w:space=\"0\" w:color=\"000000\"/>\
                    <w:bottom w:val=\"single\" w:sz=\"8\" w:space=\"0\" w:color=\"000000\"/>\
                    <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"000000\"/></w:tblBorders>\
                    <w:tblLook w:val=\"04A0\"/></w:tblPr><w:tblGrid>",
                );
                for _ in 0..cols {
                    body.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
                }
                body.push_str("</w:tblGrid>");
                for (i, row) in t.rows.iter().enumerate() {
                    let head = t.header.get(i).copied().unwrap_or(false);
                    body.push_str(if head {
                        "<w:tr><w:trPr><w:tblHeader/></w:trPr>"
                    } else {
                        "<w:tr>"
                    });
                    for k in 0..cols {
                        let cell = row.get(k).cloned().unwrap_or_default();
                        let cell: Vec<Run> = cell
                            .into_iter()
                            .map(|r| Run {
                                bold: r.bold || head,
                                ..r
                            })
                            .collect();
                        body.push_str(&format!(
                            "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr><w:p><w:pPr><w:spacing w:line=\"276\" w:lineRule=\"auto\"/></w:pPr>{}</w:p></w:tc>",
                            runs_xml(&cell)
                        ));
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
            }
            Block::Image { asset_id, alt } => {
                let brk = if std::mem::take(&mut pending_break) {
                    "<w:pageBreakBefore/>"
                } else {
                    ""
                };
                let placed = assets.get(asset_id).and_then(|a| {
                    let ext = media_ext(&a.media_type)?;
                    let (pw, ph) = img::size(&a.bytes)?;
                    Some((a, ext, pw, ph))
                });
                match placed {
                    Some((a, ext, pw, ph)) => {
                        pic += 1;
                        let (w, h) = img::fit_points(pw, ph, 468.0, 600.0);
                        let (cx, cy) = ((w * 12700.0) as u64, (h * 12700.0) as u64);
                        let name = format!("image{pic}.{ext}");
                        rels.push_str(&format!(
                            "<Relationship Id=\"rIdImg{pic}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>"
                        ));
                        media.push((format!("word/media/{name}"), a.bytes.clone()));
                        let alt = esc(alt);
                        body.push_str(&format!(
                            "<w:p><w:pPr>{brk}<w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
                             <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{pic}\" name=\"Picture {pic}\" descr=\"{alt}\"/>\
                             <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic>\
                             <pic:nvPicPr><pic:cNvPr id=\"{pic}\" name=\"{name}\" descr=\"{alt}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                             <pic:blipFill><a:blip r:embed=\"rIdImg{pic}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
                             </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
                        ));
                    }
                    None => body.push_str(&format!(
                        "<w:p><w:pPr>{brk}<w:jc w:val=\"center\"/></w:pPr><w:r><w:t xml:space=\"preserve\">[Image not available: {}]</w:t></w:r></w:p>",
                        esc(alt)
                    )),
                }
            }
        }
    }
    body.push_str(
        "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"rIdHeader\"/>\
         <w:footnotePr><w:numFmt w:val=\"decimal\"/></w:footnotePr>\
         <w:pgSz w:w=\"12240\" w:h=\"15840\"/>\
         <w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/>\
         </w:sectPr>",
    );
    let document = format!("{XML}<w:document {NS}><w:body>{body}</w:body></w:document>");

    let mut footnotes = format!(
        "{XML}<w:footnotes {NS}>\
         <w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:separator/></w:r></w:p></w:footnote>\
         <w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>"
    );
    for (i, n) in doc.notes.iter().enumerate() {
        footnotes.push_str(&format!(
            "<w:footnote w:id=\"{}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr>\
             <w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r>\
             <w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{}</w:p></w:footnote>",
            i + 1,
            runs_xml(n)
        ));
    }
    footnotes.push_str("</w:footnotes>");

    let page = "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r>\
                <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";
    let header_par = match (&doc.header, doc.style) {
        (Some(h), cite::CitationStyle::Mla9) => {
            format!("<w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{} </w:t></w:r>{page}</w:p>", esc(h))
        }
        (Some(h), _) => format!(
            "<w:p><w:pPr><w:tabs><w:tab w:val=\"right\" w:pos=\"9360\"/></w:tabs></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r><w:r><w:tab/></w:r>{page}</w:p>",
            esc(h)
        ),
        (None, _) => format!("<w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr>{page}</w:p>"),
    };
    let header = format!("{XML}<w:hdr {NS}>{header_par}</w:hdr>");

    let styles = format!(
        "{XML}<w:styles {NS}>\
         <w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Times New Roman\" w:hAnsi=\"Times New Roman\" w:eastAsia=\"Times New Roman\" w:cs=\"Times New Roman\"/>\
         <w:sz w:val=\"24\"/><w:szCs w:val=\"24\"/><w:lang w:val=\"en-US\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"480\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:keepNext/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading3\"><w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:keepNext/><w:outlineLvl w:val=\"2\"/></w:pPr><w:rPr><w:b/><w:i/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:i/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Bibliography\"><w:name w:val=\"Bibliography\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:ind w:left=\"720\" w:hanging=\"720\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>\
         </w:styles>"
    );
    let settings = format!(
        "{XML}<w:settings {NS}><w:footnotePr><w:footnote w:id=\"-1\"/><w:footnote w:id=\"0\"/></w:footnotePr>\
         <w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"
    );
    let doc_rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>\
         <Relationship Id=\"rIdFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>\
         <Relationship Id=\"rIdHeader\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>\
         {rels}</Relationships>"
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
         <Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         <Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
         </Types>"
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
    z.add("word/header1.xml", header.as_bytes());
    for (name, bytes) in &media {
        z.add(name, bytes);
    }
    z.finish()
}
