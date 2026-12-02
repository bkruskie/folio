//! Pictures in an exported paper are decoded only in the limited extractor child (ADR-0034,
//! ADR-0037): a hostile PNG fails only its own picture, with a labelled placeholder, and the app
//! carries on; a half-transparent PNG and a 16-bit PNG still print with the right colours.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{kinds, Id};
use folio_app::extract::{extractor_with, locate_pdfium, Child, EXTRACT_ARG};
use folio_app::host::{CoreHost, DataDirs};
use serde_json::{json, Value};

fn child() -> Result<Child, String> {
    Ok(Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![EXTRACT_ARG.to_string()],
    })
}

fn cmd(t: &str, project: Option<&str>, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "pictures",
        "payload": payload
    })
}

fn settle(h: &CoreHost) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let busy = tasks.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        });
        if !busy || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    h.drain();
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for b in data {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A PNG written by hand: `rows` are the unfiltered scanlines, stored (uncompressed) in zlib.
fn png(w: u32, h: u32, color_type: u8, depth: u8, rows: &[Vec<u8>]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = ty.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }
    let mut raw = Vec::new();
    for r in rows {
        raw.push(0);
        raw.extend_from_slice(r);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, blk) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(blk.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(blk.len() as u16)).to_le_bytes());
        z.extend_from_slice(blk);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[depth, color_type, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// 80×40 RGBA: left half fully transparent red, right half opaque blue.
fn alpha_png() -> Vec<u8> {
    let row: Vec<u8> = (0..80)
        .flat_map(|x| if x < 40 { [255, 0, 0, 0] } else { [0, 0, 255, 255] })
        .collect();
    png(80, 40, 6, 8, &vec![row; 40])
}

/// 80×40 RGB at 16 bits per sample: solid green (0x0000, 0xC000, 0x0000).
fn deep_png() -> Vec<u8> {
    let row: Vec<u8> = (0..80).flat_map(|_| [0, 0, 0xC0, 0, 0, 0]).collect();
    png(80, 40, 2, 16, &vec![row; 40])
}

/// A PNG whose header claims 60,000 × 60,000 pixels over a few bytes of data: a decompression
/// bomb. Decoding it must fail in the child, never in Folio.
fn hostile_png() -> Vec<u8> {
    let mut p = png(1, 1, 2, 8, &[vec![1, 2, 3]]);
    p[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    p[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    let crc = crc32(&p[12..29]);
    p[29..33].copy_from_slice(&crc.to_be_bytes());
    p
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).expect("write");
    p
}

/// Every page of a PDF drawn in the child and decoded there: RGBA per page.
fn pages(pdf: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let lib = locate_pdfium(None).expect("pdfium");
    let n = extractor::extract_full("application/pdf", pdf, Some(&lib))
        .expect("read")
        .pages
        .expect("pages");
    (1..=n)
        .map(|p| {
            let pic = child()
                .expect("child")
                .picture(
                    "application/pdf",
                    pdf,
                    Some(&lib),
                    Some(p),
                    Some([0.0, 0.0, 1.0, 1.0]),
                    2000,
                )
                .expect("page drawn");
            (pic.width(), pic.height(), pic.rgba().to_vec())
        })
        .collect()
}

#[test]
fn a_hostile_picture_fails_alone_and_transparent_and_16_bit_pictures_print_right() {
    folio_app::host::set_child(child().expect("child"));
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    h.start_background(
        Arc::new(|| {}),
        extractor_with(child, locate_pdfium(None), folio_app::ocr::locate),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("project.create", None, json!({ "name": "Pictures" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    let pr = Some(project.as_str());
    h.execute(cmd("project.open", None, json!({}), Some((&project, None))))
        .expect("open");

    h.import_paths(vec![
        write(dir.path(), "alpha.png", &alpha_png()),
        write(dir.path(), "deep.png", &deep_png()),
        write(dir.path(), "bomb.png", &hostile_png()),
    ])
    .expect("import");
    settle(&h);
    let list = h.query("assets.list", &Value::Null).expect("assets");
    let id_of = |name: &str| {
        list.as_array()
            .expect("list")
            .iter()
            .find(|a| a.to_string().contains(name))
            .unwrap_or_else(|| panic!("{name} imported: {list}"))["id"]
            .as_str()
            .expect("id")
            .to_string()
    };
    let (alpha, deep, bomb) = (id_of("alpha.png"), id_of("deep.png"), id_of("bomb.png"));

    let (d, _) = h
        .execute(cmd(
            "document.create",
            pr,
            json!({ "name": "Paper", "settings": { "style": "apa7", "title": "Pictures", "author": "Mara Jensen",
                "course": "", "instructor": "", "date": "", "running_head": null } }),
            None,
        ))
        .expect("doc");
    let doc = d["summary"]["id"].as_str().expect("id").to_string();
    let seg = || Id::<kinds::Segment>::new().to_string();
    let image = |asset: &str, alt: &str| json!({ "type": "image", "attrs": { "segmentId": seg(), "assetId": asset, "alt": alt } });
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": seg() }, "content": [{ "type": "text", "text": "Three pictures follow." }] },
        image(&alpha, "Half transparent"),
        image(&bomb, "Hostile picture"),
        image(&deep, "Deep green"),
        { "type": "paragraph", "attrs": { "segmentId": seg() }, "content": [{ "type": "text", "text": "The paper goes on." }] }
    ]});
    h.execute(cmd(
        "document.save",
        pr,
        json!({ "body": body, "origins": [] }),
        Some((&doc, Some(1))),
    ))
    .expect("saved");

    // PDF: the export succeeds, the hostile picture is a labelled placeholder, the other two
    // are placed, and the app is still answering.
    let (_, pdf) = h.export_document(&doc, export::Format::Pdf).expect("pdf");
    let lib = locate_pdfium(None).expect("pdfium");
    let text = extractor::extract_full("application/pdf", &pdf, Some(&lib))
        .expect("read")
        .text;
    assert!(text.contains("[Picture not shown: Hostile picture."), "{text}");
    assert!(text.contains("The paper goes on."), "{text}");
    assert!(
        !text.contains("Half transparent") && !text.contains("Deep green"),
        "{text}"
    );
    let raw = String::from_utf8_lossy(&pdf);
    assert_eq!(
        raw.matches("/Subtype /Image").count(),
        3,
        "two pictures and one soft mask"
    );
    assert!(raw.contains("/SMask"));

    // Drawn: the transparent half shows the white page (no red anywhere), the opaque half is
    // blue, and the 16-bit picture is green.
    let (mut blue, mut green, mut red) = (0, 0, 0);
    for (_, _, px) in pages(&pdf) {
        for c in px.as_chunks::<4>().0 {
            let (r, g, b) = (c[0], c[1], c[2]);
            if b > 200 && r < 60 && g < 60 {
                blue += 1;
            }
            if g > 150 && r < 60 && b < 60 {
                green += 1;
            }
            if r > 200 && g < 60 && b < 60 {
                red += 1;
            }
        }
    }
    assert!(blue > 200, "opaque blue drawn: {blue}");
    assert!(green > 400, "16-bit green drawn: {green}");
    assert_eq!(red, 0, "transparent red never shows");

    // DOCX and HTML: the same placeholder; the pictures are PNGs Folio wrote from the decoded
    // pixels.
    let (_, docx) = h.export_document(&doc, export::Format::Docx).expect("docx");
    let parts = export::read_stored(&docx).expect("zip");
    let xml = String::from_utf8(
        parts
            .iter()
            .find(|(k, _)| k == "word/document.xml")
            .expect("doc")
            .1
            .clone(),
    )
    .expect("utf8");
    assert!(
        xml.contains("[Picture not shown: Hostile picture."),
        "docx placeholder"
    );
    assert_eq!(
        parts.iter().filter(|(k, _)| k.starts_with("word/media/")).count(),
        2
    );
    let (_, html) = h.export_document(&doc, export::Format::Html).expect("html");
    let html = String::from_utf8(html).expect("utf8");
    assert_eq!(html.matches("data:image/png;base64,").count(), 2);
    assert!(html.contains("[Picture not shown: Hostile picture."));
    // Still answering.
    assert!(h.query("assets.list", &Value::Null).is_ok());

    // The instructor report: one PDF with the paper, the citation check, the AI use statement
    // and the process summary, the record's fingerprint (its last hash) on every page.
    let fingerprint = h
        .query("provenance.ai_statement", &Value::Null)
        .expect("statement")["fingerprint"]
        .as_str()
        .expect("fp")
        .to_string();
    assert_eq!(fingerprint.len(), 64);
    let (_, report) = h.export_instructor_report(&doc).expect("instructor report");
    let read = extractor::extract_full("application/pdf", &report, Some(&lib)).expect("read back");
    let n = read.pages.expect("pages");
    assert!(n >= 5, "{n} pages");
    for page in 1..=n {
        let on_page: String = read
            .segments
            .iter()
            .filter(|s| s.locator.page == Some(page))
            .map(|s| s.text.as_str())
            .collect();
        assert!(
            on_page.contains(&format!("Folio record fingerprint: {fingerprint}")),
            "page {page}: {on_page}"
        );
    }
    let t = &read.text;
    for part in [
        "Instructor report",
        "Three pictures follow.",
        "[Picture not shown: Hostile picture.",
        "Citation check: Paper",
        "Statement of AI use — Pictures",
        "How this project was made — Pictures",
    ] {
        assert!(t.contains(part), "{part}: {t}");
    }
    // Two pictures again, decoded in the child.
    assert_eq!(
        String::from_utf8_lossy(&report)
            .matches("/Subtype /Image")
            .count(),
        3
    );
    let out = dir.path().join("report.pdf");
    assert_eq!(
        h.export_instructor_report_to(&doc, &out).expect("written"),
        std::fs::metadata(&out).expect("file").len()
    );
}
