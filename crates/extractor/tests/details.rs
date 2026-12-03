//! Source details detected from every kind of file Folio imports (ADR-0048): each value keeps
//! where it was found and how much it can be relied on; disagreeing places give two values;
//! hostile files never crash the reader and never make it allocate without limit.

use std::path::PathBuf;

use extractor::details::{detect, Confidence, Detail, FileDetails};
use extractor::zip::{crc32, write_zip};
use extractor::{detect_only, extract_full, office, parse_response, request_bytes, Response};

fn pdfium() -> PathBuf {
    if let Some(p) = std::env::var_os("FOLIO_PDFIUM") {
        return PathBuf::from(p);
    }
    let name = if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    };
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/resources/pdfium")
        .join(name)
}

fn values<'a>(d: &'a FileDetails, field: &str) -> Vec<&'a Detail> {
    d.details.iter().filter(|x| x.field == field).collect()
}
fn one<'a>(d: &'a FileDetails, field: &str) -> &'a Detail {
    values(d, field)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no {field} in {:#?}", d.details))
}

/// A one-page PDF with an Info dictionary and an XMP metadata stream (compressed or not).
fn pdf_with_metadata(info: &str, xmp: &str, compress: bool) -> Vec<u8> {
    let content = "BT /F1 12 Tf 72 720 Td (Designing responsibility) Tj ET";
    let (xmp_dict, xmp_body) = if compress {
        let z = miniz_zlib(xmp.as_bytes());
        (
            format!(
                "<< /Type /Metadata /Subtype /XML /Filter /FlateDecode /Length {} >>",
                z.len()
            ),
            z,
        )
    } else {
        (
            format!("<< /Type /Metadata /Subtype /XML /Length {} >>", xmp.len()),
            xmp.as_bytes().to_vec(),
        )
    };
    let mut parts: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Metadata 6 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes(),
    ];
    let mut m = format!("{xmp_dict}\nstream\n").into_bytes();
    m.extend_from_slice(&xmp_body);
    m.extend_from_slice(b"\nendstream");
    parts.push(m);
    parts.push(info.as_bytes().to_vec());
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in parts.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            parts.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn miniz_zlib(b: &[u8]) -> Vec<u8> {
    // zlib = 2-byte header + raw deflate + Adler-32.
    let mut out = vec![0x78, 0x9c];
    out.extend(raw_deflate(b));
    let (mut a, mut c) = (1u32, 0u32);
    for &x in b {
        a = (a + u32::from(x)) % 65521;
        c = (c + a) % 65521;
    }
    out.extend_from_slice(&((c << 16) | a).to_be_bytes());
    out
}

fn raw_deflate(b: &[u8]) -> Vec<u8> {
    // Stored deflate blocks: valid deflate without a compressor.
    let mut out = Vec::new();
    let chunks: Vec<&[u8]> = if b.is_empty() {
        vec![&[][..]]
    } else {
        b.chunks(65_535).collect()
    };
    for (i, ch) in chunks.iter().enumerate() {
        out.push(u8::from(i + 1 == chunks.len()));
        out.extend_from_slice(&(ch.len() as u16).to_le_bytes());
        out.extend_from_slice(&(!(ch.len() as u16)).to_le_bytes());
        out.extend_from_slice(ch);
    }
    out
}

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:pr="http://prismstandard.org/namespaces/basic/2.0/"
  pr:doi="10.1080/01402390.2024.1234567" pr:volume="47" pr:number="2">
 <dc:title><rdf:Alt><rdf:li xml:lang="fr">Concevoir</rdf:li><rdf:li xml:lang="x-default">Designing responsibility</rdf:li></rdf:Alt></dc:title>
 <dc:creator><rdf:Seq><rdf:li>Anna Lindqvist</rdf:li><rdf:li>Morgan Hale</rdf:li></rdf:Seq></dc:creator>
 <pr:publicationName>Journal of Strategic Studies</pr:publicationName>
 <pr:startingPage>112</pr:startingPage><pr:endingPage>138</pr:endingPage>
 <pr:coverDate>2024-03-07</pr:coverDate>
</rdf:Description></rdf:RDF></x:xmpmeta>
<?xpacket end="w"?>"#;

#[test]
fn a_pdf_gives_its_properties_and_xmp_with_where_each_was_found() {
    let lib = pdfium();
    assert!(
        lib.is_file(),
        "PDFium missing at {}: run `python3 tools/fetch_pdfium.py`",
        lib.display()
    );
    let info = "<< /Title (Microsoft Word - draft7.docx) /Author (A. Lindqvist) /Subject (J Strat Stud 47\\(2\\), doi:10.1080/01402390.2024.1234567) /CreationDate (D:20240301120000Z) >>";
    for compress in [false, true] {
        let pdf = pdf_with_metadata(info, XMP, compress);
        let x = extract_full("application/pdf", &pdf, Some(&lib)).expect("extract");
        let d = &x.details;
        // Two titles, from two places, both kept: the properties' and the XMP's.
        let titles = values(d, "title");
        assert_eq!(titles.len(), 2, "{titles:#?}");
        assert!(titles.iter().any(|t| t.value == "Microsoft Word - draft7.docx"
            && t.found_in.contains("document properties (Title)")));
        assert!(titles
            .iter()
            .any(|t| t.value == "Designing responsibility" && t.found_in.contains("XMP")));
        assert_eq!(one(d, "authors").value, "A. Lindqvist");
        assert!(values(d, "authors")
            .iter()
            .any(|a| a.value == "Anna Lindqvist; Morgan Hale"));
        let doi = values(d, "doi");
        assert!(doi
            .iter()
            .any(|v| v.found_in.contains("prism:doi") && v.confidence == Confidence::High));
        assert!(doi.iter().any(|v| v.found_in.contains("(Subject)")));
        assert_eq!(one(d, "container_title").value, "Journal of Strategic Studies");
        assert_eq!(one(d, "volume").value, "47");
        assert_eq!(one(d, "issue").value, "2");
        assert_eq!(one(d, "pages").value, "112-138");
        assert_eq!(one(d, "issued").value, "2024-03-07");
        let created = one(d, "created");
        assert_eq!(created.value, "2024-03-01");
        assert_eq!(created.raw.as_deref(), Some("D:20240301120000Z"));
        // The same through detect-only mode (no text read).
        let again = detect_only("application/pdf", &pdf, Some(&lib)).expect("detect");
        assert_eq!(&again, d);
    }
}

fn docx(core: &str, app: &str, body: &str) -> Vec<u8> {
    write_zip(&[
        ("[Content_Types].xml", b"<Types/>", false),
        ("docProps/core.xml", core.as_bytes(), true),
        ("docProps/app.xml", app.as_bytes(), true),
        ("word/document.xml", body.as_bytes(), true),
    ])
}

const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<dc:title>Field notes on the Elbe</dc:title><dc:creator>Hale, Morgan</dc:creator><cp:keywords>rivers; sediment</cp:keywords>
<dcterms:created xsi:type="dcterms:W3CDTF">2023-11-02T09:15:00Z</dcterms:created></cp:coreProperties>"#;
const APP: &str = r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Company>Riverside School</Company></Properties>"#;

#[test]
fn word_files_give_text_and_their_properties() {
    let body = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:r><w:t>Field notes</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Samples were </w:t></w:r><w:r><w:t>taken at dawn.</w:t><w:tab/><w:t>Cold.</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cell A</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#;
    let file = docx(CORE, APP, body);
    let x = extract_full(office::DOCX, &file, None).expect("extract");
    assert_eq!(
        x.text,
        "Field notes\n\nSamples were taken at dawn.\tCold.\n\nCell A"
    );
    extractor::verify(&x.text, &x.segments).expect("locators");
    let d = &x.details;
    assert_eq!(one(d, "title").value, "Field notes on the Elbe");
    assert!(one(d, "title").found_in.contains("dc:title"));
    assert_eq!(one(d, "authors").value, "Hale, Morgan");
    assert_eq!(one(d, "created").value, "2023-11-02");
    let company = one(d, "company");
    assert_eq!(company.confidence, Confidence::Low);
    assert!(company.found_in.contains("often not the publisher"));
}

#[test]
fn slides_and_sheets_are_pages_and_their_properties_are_read() {
    let slide = |t: &str| {
        format!(
            r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
        )
    };
    let (s1, s2, s10) = (slide("First slide"), slide("Second slide"), slide("Tenth slide"));
    let pptx = write_zip(&[
        ("docProps/core.xml", CORE.as_bytes(), false),
        ("ppt/slides/slide10.xml", s10.as_bytes(), true),
        ("ppt/slides/slide2.xml", s2.as_bytes(), true),
        ("ppt/slides/slide1.xml", s1.as_bytes(), true),
    ]);
    let x = extract_full(office::PPTX, &pptx, None).expect("pptx");
    assert_eq!(x.pages, Some(3));
    let page_of = |w: &str| {
        x.segments
            .iter()
            .find(|s| s.text.contains(w))
            .and_then(|s| s.locator.page)
    };
    assert_eq!(page_of("First"), Some(1));
    assert_eq!(
        page_of("Tenth"),
        Some(3),
        "slides in number order, not name order"
    );
    assert!(one(&x.details, "title").found_in.contains("PowerPoint"));

    let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    let shared =
        format!(r#"<sst {ns}><si><t>Station</t></si><si><r><t>Elbe </t></r><r><t>North</t></r></si></sst>"#);
    let sheet = format!(
        r#"<worksheet {ns}><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>pH</t></is></c></row><row r="2"><c t="s"><v>1</v></c><c><v>7.4</v></c></row></sheetData></worksheet>"#
    );
    let xlsx = write_zip(&[
        ("docProps/core.xml", CORE.as_bytes(), false),
        ("xl/sharedStrings.xml", shared.as_bytes(), true),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes(), true),
    ]);
    let x = extract_full(office::XLSX, &xlsx, None).expect("xlsx");
    assert_eq!(x.text, "Station\tpH\nElbe North\t7.4");
    assert_eq!(x.segments[0].locator.page, Some(1));
    assert!(one(&x.details, "authors").found_in.contains("Excel"));
}

#[test]
fn an_epub_gives_its_chapters_in_reading_order_and_its_package_metadata() {
    let container = r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r##"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
<dc:title>Rivers of Europe</dc:title>
<dc:creator id="c1" opf:file-as="Lindqvist, Anna">Anna Lindqvist</dc:creator>
<dc:creator id="c2">Ed Itor</dc:creator><meta refines="#c2" property="role">edt</meta>
<dc:publisher>Northbank Press</dc:publisher><dc:date>2019-06</dc:date>
<dc:identifier id="pub-id">urn:isbn:9780306406157</dc:identifier><dc:language>en</dc:language></metadata>
<manifest><item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/><item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="ch1"/><itemref idref="ch2"/></spine></package>"##;
    let ch = |t: &str| {
        format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>x</title></head><body><h1>{t}</h1><p>Text of {t}&nbsp;here.</p></body></html>")
    };
    let (c1, c2) = (ch("One"), ch("Two"));
    let epub = write_zip(&[
        ("mimetype", b"application/epub+zip", false),
        ("META-INF/container.xml", container.as_bytes(), true),
        ("OEBPS/content.opf", opf.as_bytes(), true),
        ("OEBPS/text/ch1.xhtml", c1.as_bytes(), true),
        ("OEBPS/text/ch2.xhtml", c2.as_bytes(), true),
    ]);
    let x = extract_full(office::EPUB, &epub, None).expect("epub");
    assert_eq!(x.text, "One\n\nText of One here.\n\nTwo\n\nText of Two here.");
    let d = &x.details;
    assert_eq!(one(d, "title").value, "Rivers of Europe");
    assert_eq!(
        one(d, "authors").value,
        "Lindqvist, Anna",
        "the editor is not an author"
    );
    assert_eq!(one(d, "publisher").value, "Northbank Press");
    assert_eq!(one(d, "issued").value, "2019-06");
    assert_eq!(one(d, "isbn").value, "9780306406157");
    assert_eq!(one(d, "isbn").confidence, Confidence::High);
}

const PAGE: &str = r#"<!doctype html><html><head>
<title>Designing responsibility | Journal of Strategic Studies</title>
<meta name="citation_title" content="Designing responsibility">
<meta name="citation_author" content="Lindqvist, Anna"><meta name="citation_author" content="Hale, Morgan">
<meta name="citation_publication_date" content="2024/03/07">
<meta name="citation_journal_title" content="Journal of Strategic Studies">
<meta name="citation_volume" content="47"><meta name="citation_issue" content="2">
<meta name="citation_firstpage" content="112"><meta name="citation_lastpage" content="138">
<meta name="citation_doi" content="10.1080/01402390.2024.1234567">
<meta name="DC.Title" content="Designing Responsibility (accepted version)">
<meta name="prism.publicationName" content="J. Strateg. Stud.">
<meta property="og:site_name" content="Taylor &amp; Francis Online">
<meta property="og:title" content="Designing responsibility">
<meta property="article:published_time" content="2024-03-08T08:00:00Z">
<link rel="canonical" href="https://example.org/doi/full/10.1080/01402390.2024.1234567">
<script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"ScholarlyArticle","headline":"Designing responsibility","author":[{"@type":"Person","familyName":"Lindqvist","givenName":"Anna"}],"datePublished":"2024-03-07","isPartOf":{"@type":"PublicationIssue","issueNumber":"2","isPartOf":{"@type":"PublicationVolume","volumeNumber":"47","isPartOf":{"@type":"Periodical","name":"Journal of Strategic Studies"}}},"pageStart":"112","pageEnd":"138","sameAs":"https://doi.org/10.1080/01402390.2024.1234567"}]}</script>
<script>document.write('<meta name="citation_title" content="injected">')</script>
</head><body><p class="article-byline">By Anna Lindqvist and Morgan Hale</p><p>Body text.</p></body></html>"#;

#[test]
fn a_page_gives_every_scheme_it_declares_and_disagreements_stay_visible() {
    let x = extract_full("text/html", PAGE.as_bytes(), None).expect("html");
    assert_eq!(x.text, "By Anna Lindqvist and Morgan Hale\n\nBody text.");
    let d = &x.details;
    let titles: Vec<(&str, &str)> = values(d, "title")
        .iter()
        .map(|t| (t.value.as_str(), t.found_in.as_str()))
        .collect();
    assert!(titles
        .iter()
        .any(|(v, w)| *v == "Designing responsibility" && w.contains("citation_title")));
    assert!(
        titles
            .iter()
            .any(|(v, _)| *v == "Designing Responsibility (accepted version)"),
        "Dublin Core's title is kept beside it"
    );
    assert!(titles
        .iter()
        .any(|(v, w)| v.contains("| Journal") && w.contains("<title>")));
    assert!(
        !titles.iter().any(|(v, _)| *v == "injected"),
        "scripts are never run or read"
    );
    assert_eq!(
        values(d, "title")
            .iter()
            .find(|t| t.found_in.contains("<title>"))
            .map(|t| t.confidence),
        Some(Confidence::Low)
    );
    let hw = values(d, "authors")
        .into_iter()
        .find(|a| a.found_in.contains("citation_author"))
        .expect("hw");
    assert_eq!(hw.value, "Lindqvist, Anna; Hale, Morgan");
    assert!(values(d, "authors")
        .iter()
        .any(|a| a.found_in.contains("byline") && a.value == "Anna Lindqvist and Morgan Hale"));
    assert!(values(d, "authors")
        .iter()
        .any(|a| a.found_in.contains("schema.org")));
    let issued: Vec<&str> = values(d, "issued").iter().map(|v| v.value.as_str()).collect();
    assert!(
        issued.contains(&"2024-03-07") && issued.contains(&"2024-03-08"),
        "{issued:?}"
    );
    let containers: Vec<&str> = values(d, "container_title")
        .iter()
        .map(|v| v.value.as_str())
        .collect();
    assert!(containers.contains(&"Journal of Strategic Studies"));
    assert!(containers.contains(&"J. Strateg. Stud."));
    assert!(containers.contains(&"Taylor & Francis Online"));
    assert!(values(d, "pages").iter().all(|p| p.value == "112-138"));
    assert!(values(d, "volume")
        .iter()
        .any(|p| p.found_in.contains("volumeNumber")));
    assert!(values(d, "url").iter().any(|u| u.found_in.contains("canonical")));
    assert!(values(d, "doi").len() >= 2);
}

#[test]
fn front_matter_json_and_reference_files() {
    let md = "---\ntitle: Notes\nauthor: [Ada Lovelace, \"Hale, Morgan\"]\ndate: March 2021\n---\nBody\n";
    let x = extract_full("text/markdown", md.as_bytes(), None).expect("md");
    assert_eq!(one(&x.details, "issued").value, "2021-03");
    assert_eq!(one(&x.details, "issued").raw.as_deref(), Some("March 2021"));

    let j = r#"{"title":"A dataset","authors":[{"family":"Hale","given":"Morgan"}],"doi":"https://doi.org/10.5555/abcd.1","year":2022}"#;
    let d = detect("application/json", j.as_bytes(), &[]);
    assert_eq!(one(&d, "doi").value, "10.5555/abcd.1");
    assert_eq!(one(&d, "issued").value, "2022");

    let csl = r#"[{"id":"a","type":"article-journal","title":"Designing responsibility","author":[{"family":"Lindqvist","given":"Anna"},{"literal":"WHO"}],"issued":{"date-parts":[[2024,3,7]]},"container-title":"Journal of Strategic Studies","volume":"47","page":"112–138","DOI":"10.1080/01402390.2024.1234567"},
                 {"id":"b","type":"webpage","title":"A page","URL":"https://example.org","accessed":{"date-parts":[[2025,1,2]]}}]"#;
    let d = detect("application/json", csl.as_bytes(), &[]);
    assert_eq!(d.references.len(), 2);
    assert_eq!(d.references[0].fields.authors[1].family, "WHO");
    assert_eq!(d.references[0].fields.issued.as_deref(), Some("2024-03-07"));
    assert_eq!(d.references[0].fields.pages.as_deref(), Some("112-138"));
    assert_eq!(d.references[1].fields.retrieved.as_deref(), Some("2025-01-02"));
    assert!(
        d.details.is_empty(),
        "entries are listed, not mixed into the file's own details"
    );

    let bib = b"@article{k, title={T}, author={Hale, Morgan}, year={2020}}";
    let x = extract_full("application/x-bibtex", bib, None).expect("bib");
    assert!(x.text.contains("@article"), "the file's text is kept as written");
    assert_eq!(x.details.references.len(), 1);
    let ris = b"TY  - BOOK\nTI  - A Book\nSN  - 0-306-40615-2\nER  - \n";
    let x = extract_full("application/x-research-info-systems", ris, None).expect("ris");
    assert_eq!(x.details.references[0].fields.isbn.as_deref(), Some("0306406152"));
}

/// A tiny real JPEG with EXIF, XMP and IPTC segments inserted after SOI.
fn jpeg_with_metadata() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 30, 30]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .expect("jpeg");
    let base = buf.into_inner();
    // EXIF (little endian): IFD0 with Artist and Copyright, and an EXIF IFD with DateTimeOriginal.
    let artist = b"Morgan Hale\0";
    let copy = b"(c) 2021 Morgan Hale\0";
    let date = b"2021:06:01 10:00:00\0";
    let mut t = b"II*\0".to_vec();
    t.extend_from_slice(&8u32.to_le_bytes());
    let ifd0_entries = 3u16;
    let ifd0_size = 2 + ifd0_entries as usize * 12 + 4;
    let data_at = 8 + ifd0_size;
    let exif_ifd_at = data_at + artist.len() + copy.len();
    let date_at = exif_ifd_at + 2 + 12 + 4;
    t.extend_from_slice(&ifd0_entries.to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, count: u32, val: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&ty.to_le_bytes());
        t.extend_from_slice(&count.to_le_bytes());
        t.extend_from_slice(&val.to_le_bytes());
    };
    entry(&mut t, 0x013B, 2, artist.len() as u32, data_at as u32);
    entry(
        &mut t,
        0x8298,
        2,
        copy.len() as u32,
        (data_at + artist.len()) as u32,
    );
    entry(&mut t, 0x8769, 4, 1, exif_ifd_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(artist);
    t.extend_from_slice(copy);
    t.extend_from_slice(&1u16.to_le_bytes());
    entry(&mut t, 0x9003, 2, date.len() as u32, date_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(date);
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&t);
    let xmp = br#"http://ns.adobe.com/xap/1.0/ <x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" photoshop:Credit="Elbe Survey"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Sediment core 4</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let mut xmp = xmp.to_vec();
    xmp[28] = 0; // the namespace string ends with NUL
                 // IPTC By-line (2:80) and Object Name (2:05) in a Photoshop 8BIM 0x0404 block.
    let mut iim = Vec::new();
    for (ds, v) in [(80u8, &b"Hale, Morgan"[..]), (5u8, &b"Core four"[..])] {
        iim.extend_from_slice(&[0x1C, 2, ds]);
        iim.extend_from_slice(&(v.len() as u16).to_be_bytes());
        iim.extend_from_slice(v);
    }
    let mut ps = b"Photoshop 3.0\0".to_vec();
    ps.extend_from_slice(b"8BIM");
    ps.extend_from_slice(&0x0404u16.to_be_bytes());
    ps.extend_from_slice(&[0, 0]); // empty name, padded
    ps.extend_from_slice(&(iim.len() as u32).to_be_bytes());
    ps.extend_from_slice(&iim);
    let seg = |marker: u8, body: &[u8]| {
        let mut s = vec![0xFF, marker];
        s.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        s.extend_from_slice(body);
        s
    };
    let mut out = base[..2].to_vec();
    out.extend(seg(0xE1, &app1));
    out.extend(seg(0xE1, &xmp));
    out.extend(seg(0xED, &ps));
    out.extend_from_slice(&base[2..]);
    out
}

fn png_chunk(ty: &[u8], data: &[u8]) -> Vec<u8> {
    let mut c = (data.len() as u32).to_be_bytes().to_vec();
    c.extend_from_slice(ty);
    c.extend_from_slice(data);
    let mut crc_in = ty.to_vec();
    crc_in.extend_from_slice(data);
    c.extend_from_slice(&crc32(&crc_in).to_be_bytes());
    c
}

#[test]
fn pictures_give_exif_xmp_iptc_and_png_text() {
    let j = jpeg_with_metadata();
    let x = extract_full("image/jpeg", &j, None).expect("a picture with metadata still decodes");
    let d = &x.details;
    assert!(values(d, "authors")
        .iter()
        .any(|a| a.value == "Morgan Hale" && a.found_in.contains("EXIF (Artist)")));
    assert!(values(d, "authors")
        .iter()
        .any(|a| a.value == "Hale, Morgan" && a.found_in.contains("IPTC")));
    assert_eq!(one(d, "rights").value, "(c) 2021 Morgan Hale");
    assert!(values(d, "created")
        .iter()
        .any(|c| c.value == "2021-06-01" && c.found_in.contains("taken")));
    assert!(values(d, "title").iter().any(|t| t.value == "Sediment core 4"));
    assert!(values(d, "title").iter().any(|t| t.value == "Core four"));
    assert_eq!(one(d, "credit").value, "Elbe Survey");

    let img = image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("png");
    let base = buf.into_inner();
    let ihdr_end = 8 + 25;
    let mut png = base[..ihdr_end].to_vec();
    png.extend(png_chunk(b"tEXt", b"Author\0Ada Lovelace"));
    png.extend(png_chunk(b"tEXt", b"Title\0Analytical engine notes"));
    let mut itxt = b"XML:com.adobe.xmp\0\0\0\0\0".to_vec();
    itxt.extend_from_slice(br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:rights><rdf:Alt><rdf:li xml:lang="x-default">CC BY 4.0</rdf:li></rdf:Alt></dc:rights></rdf:Description></rdf:RDF></x:xmpmeta>"#);
    png.extend(png_chunk(b"iTXt", &itxt));
    png.extend_from_slice(&base[ihdr_end..]);
    let x = extract_full("image/png", &png, None).expect("png decodes");
    assert_eq!(one(&x.details, "authors").value, "Ada Lovelace");
    assert_eq!(one(&x.details, "title").value, "Analytical engine notes");
    assert_eq!(one(&x.details, "rights").value, "CC BY 4.0");

    // WebP: RIFF chunks (read without decoding the picture).
    let mut webp = b"RIFF\0\0\0\0WEBP".to_vec();
    let xmp = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator><rdf:Seq><rdf:li>Ada Lovelace</rdf:li></rdf:Seq></dc:creator></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    webp.extend_from_slice(b"XMP ");
    webp.extend_from_slice(&(xmp.len() as u32).to_le_bytes());
    webp.extend_from_slice(xmp);
    let d = detect("image/webp", &webp, &[]);
    assert_eq!(one(&d, "authors").value, "Ada Lovelace");
}

#[test]
fn hostile_files_are_read_within_limits_and_never_crash() {
    // A Word file whose document part is a ZIP bomb: refused, not inflated without limit.
    let zeros = vec![b' '; 40 * 1024 * 1024];
    let bomb = write_zip(&[
        ("docProps/core.xml", CORE.as_bytes(), false),
        ("word/document.xml", &zeros, true),
    ]);
    let r = extract_full(office::DOCX, &bomb, None);
    assert!(r.is_err(), "the bomb is refused");
    // Its properties can still be read on their own.
    let d = detect(office::DOCX, &bomb, &[]);
    assert_eq!(one(&d, "title").value, "Field notes on the Elbe");

    // Deeply nested XML and a billion-laughs DOCTYPE in the properties: noted, not expanded.
    let deep = format!(
        "<cp:coreProperties xmlns:cp=\"x\">{}</cp:coreProperties>",
        "<a>".repeat(10_000)
    );
    let d = detect(office::DOCX, &docx(&deep, APP, "<w:document/>"), &[]);
    assert!(d.notes.iter().any(|n| n.contains("nested")), "{:?}", d.notes);
    let laughs = r#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;"><!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>&lol2;&xxe;</dc:title></cp:coreProperties>"#;
    let d = detect(office::DOCX, &docx(laughs, APP, "<w:document/>"), &[]);
    assert_eq!(
        one(&d, "title").value,
        "&lol2;&xxe;",
        "entities are kept as written, never expanded or fetched"
    );

    // Huge meta values are left out, not cut; thousands of meta tags stop at the detail limit.
    let huge = format!("<meta name=\"citation_title\" content=\"{}\">", "x".repeat(5_000));
    let many = "<meta name=\"citation_author\" content=\"A B\">".repeat(50_000);
    let many_titles: String = (0..1_000)
        .map(|i| format!("<meta name=\"DC.title\" content=\"T{i}\">"))
        .collect();
    let page = format!("<html><head>{huge}{many}{many_titles}</head><body>x</body></html>");
    let d = detect("text/html", page.as_bytes(), &[]);
    assert!(values(&d, "title")
        .iter()
        .all(|t| t.value.chars().count() <= 1_000));
    assert!(d.details.len() <= extractor::details::MAX_DETAILS);

    // Pictures with lying lengths and looping IFDs.
    let mut bad = vec![0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF];
    bad.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0\xff\xff");
    let _ = detect("image/jpeg", &bad, &[]);
    let mut looped = b"II*\0\x08\0\0\0".to_vec();
    looped.extend_from_slice(&1u16.to_le_bytes());
    looped.extend_from_slice(&0x8769u16.to_le_bytes());
    looped.extend_from_slice(&4u16.to_le_bytes());
    looped.extend_from_slice(&1u32.to_le_bytes());
    looped.extend_from_slice(&8u32.to_le_bytes());
    let mut j = vec![0xFF, 0xD8];
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&looped);
    j.extend_from_slice(&[0xFF, 0xE1]);
    j.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    j.extend_from_slice(&app1);
    let _ = detect("image/jpeg", &j, &[]);
    // A PNG iTXt chunk whose compressed text inflates past the limit.
    let mut itxt = b"XML:com.adobe.xmp\0\x01\0\0\0".to_vec();
    itxt.extend(miniz_zlib(&vec![b'a'; 3 * 1024 * 1024]));
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(png_chunk(b"iTXt", &itxt));
    let _ = detect("image/png", &png, &[]);
    // Junk in every format.
    for m in [
        "application/pdf",
        "text/html",
        office::DOCX,
        office::EPUB,
        "image/png",
        "application/json",
        "application/x-bibtex",
    ] {
        let _ = detect(m, b"\0\xff<<<{{{@@@", &[]);
    }
}

#[test]
fn the_child_answers_detect_requests_and_extractions_carry_details() {
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_folio-extractor"));
    let limits = runtime::Limits {
        memory_bytes: 512 * 1024 * 1024,
        cpu_time: std::time::Duration::from_secs(30),
        wall_time: std::time::Duration::from_secs(60),
        max_output_bytes: 8 * 1024 * 1024,
    };
    let out =
        runtime::run_limited(&exe, &[], &request_bytes("text/html", PAGE.as_bytes()), &limits).expect("run");
    match parse_response(&out).expect("parse") {
        Response::Extracted { details: Some(d), .. } => assert!(!d.details.is_empty()),
        other => panic!("{other:?}"),
    }
    let req = extractor::detect_request_bytes("text/html", PAGE.as_bytes(), None);
    let out = runtime::run_limited(&exe, &[], &req, &limits).expect("run");
    match parse_response(&out).expect("parse") {
        Response::Detected { details, .. } => assert!(details.details.iter().any(|d| d.field == "doi")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn opendocument_text_gives_its_words_in_order_and_its_meta_xml() {
    let content = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0">
<office:automatic-styles/><office:body><office:text>
<text:tracked-changes><text:changed-region><text:deletion><text:p>Deleted words</text:p></text:deletion></text:changed-region></text:tracked-changes>
<text:h text:outline-level="1">Field   notes</text:h>
<text:p>Samples were <text:span>taken</text:span> at<text:s text:c="2"/>dawn.<text:tab/>Cold.<text:line-break/>Windy.<text:note><text:note-body><text:p>A footnote.</text:p></text:note-body></text:note></text:p>
<text:list><text:list-item><text:p>First item</text:p></text:list-item></text:list>
<table:table><table:table-row><table:table-cell><text:p>Cell A</text:p></table:table-cell></table:table-row></table:table>
<text:p><office:annotation><text:p>A comment</text:p></office:annotation>After <text:a xlink:href="https://x.example">the link</text:a>.</text:p>
</office:text></office:body></office:document-content>"#;
    let meta = r#"<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><office:meta>
<dc:title>Field notes on the Elbe</dc:title><meta:initial-creator>Morgan Hale</meta:initial-creator><dc:creator>Library PC</dc:creator>
<meta:keyword>rivers</meta:keyword><meta:keyword>sediment</meta:keyword><meta:creation-date>2023-11-02T09:15:00</meta:creation-date><dc:language>en-GB</dc:language>
</office:meta></office:document-meta>"#;
    let file = write_zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text", false),
        ("content.xml", content.as_bytes(), true),
        ("meta.xml", meta.as_bytes(), true),
    ]);
    let x = extract_full(office::ODT, &file, None).expect("extract");
    assert_eq!(
        x.text,
        "Field notes\n\nSamples were taken at  dawn.\tCold.\nWindy.\n\nFirst item\n\nCell A\n\nAfter the link."
    );
    extractor::verify(&x.text, &x.segments).expect("locators");
    let d = &x.details;
    assert_eq!(one(d, "title").value, "Field notes on the Elbe");
    assert!(one(d, "title").found_in.contains("meta.xml"));
    assert_eq!(one(d, "authors").value, "Morgan Hale");
    assert!(
        values(d, "authors").iter().all(|a| a.value != "Library PC"),
        "the last saver is not the author"
    );
    assert_eq!(one(d, "keywords").value, "rivers; sediment");
    assert_eq!(one(d, "created").value, "2023-11-02");
}

#[test]
fn rich_text_gives_its_words_and_its_information_group() {
    let rtf = br#"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Times;}}{\info{\title Coral reefs}{\author Lima, Ana}{\creatim\yr2024\mo3\dy7}{\company Riverside School}}
\pard The reef \u8212? a living wall.\par Second paragraph.\par}"#;
    let x = extract_full("application/rtf", rtf, None).expect("extract");
    assert_eq!(x.text, "The reef — a living wall.\n\nSecond paragraph.");
    extractor::verify(&x.text, &x.segments).expect("locators");
    let d = &x.details;
    assert_eq!(one(d, "title").value, "Coral reefs");
    assert!(one(d, "title").found_in.contains("information group"));
    assert_eq!(one(d, "authors").value, "Lima, Ana");
    assert_eq!(one(d, "created").value, "2024-03-07");
    assert_eq!(one(d, "company").confidence, Confidence::Low);
    // A file that is not Rich Text, and one with no words, are refused in words.
    assert!(extract_full("application/rtf", b"{\\rtf1 }", None).is_err());
    assert!(extract_full("application/rtf", b"hello", None).is_err());
}
