//! Glass Screen, extraction side: pictures are decoded only here, under limits; PDFs list the
//! pictures on their pages as figure regions and can draw one page; a PDF with no text layer is
//! refused with a code the parent can act on (OCR). Hostile pictures never crash the parent.

use std::path::PathBuf;

use base64::Engine;
use extractor::{
    extract_full, image_info, parse_response, region_request_bytes, render_page, render_region,
    render_request_bytes, request_bytes_with, Response, THUMBNAIL_PX,
};
use runtime::{run_limited, Limits, RunError};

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

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_folio-extractor"))
}

fn picture(format: image::ImageFormat, w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, format)
        .expect("encode");
    out.into_inner()
}

fn decode_b64_png(b64: &str) -> image::DynamicImage {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .expect("base64");
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).expect("a real PNG")
}

#[test]
fn pictures_are_described_from_their_own_pixels_with_a_thumbnail() {
    for (fmt, mime, word) in [
        (image::ImageFormat::Png, "image/png", "png"),
        (image::ImageFormat::Jpeg, "image/jpeg", "jpeg"),
        (image::ImageFormat::WebP, "image/webp", "webp"),
    ] {
        let info = image_info(mime, &picture(fmt, 1200, 600)).expect(mime);
        assert_eq!((info.format.as_str(), info.width, info.height), (word, 1200, 600));
        let t = decode_b64_png(&info.thumbnail_png);
        assert_eq!((t.width(), t.height()), (THUMBNAIL_PX, THUMBNAIL_PX / 2));
    }
    // The name (media type) must agree with the contents.
    let e = image_info("image/jpeg", &picture(image::ImageFormat::Png, 10, 10)).expect_err("mismatch");
    assert!(e.contains("do not match"), "{e}");
    // A picture has no text of its own here: OCR is the parent's job.
    let x = extract_full("image/png", &picture(image::ImageFormat::Png, 40, 30), None).expect("png");
    assert!(x.text.is_empty() && x.segments.is_empty() && x.image.is_some());
}

/// A PNG header claiming 100,000 x 100,000 pixels (a decompression bomb) with no real data.
fn bomb() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&100_000u32.to_be_bytes());
    ihdr.extend_from_slice(&100_000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
    let mut chunk = b"IHDR".to_vec();
    chunk.extend_from_slice(&ihdr);
    png.extend_from_slice(&chunk);
    png.extend_from_slice(&crc32(&chunk).to_be_bytes());
    png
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

#[test]
fn hostile_pictures_are_refused_and_never_crash_the_parent() {
    let good = picture(image::ImageFormat::Png, 64, 64);
    let mut hostile: Vec<(&str, Vec<u8>)> = vec![
        ("image/png", bomb()),
        ("image/png", good[..good.len() / 2].to_vec()),
        ("image/png", b"\x89PNG\r\n\x1a\n".to_vec()),
        ("image/jpeg", vec![0xff, 0xd8, 0xff, 0xe0, 0, 0x10, b'J', b'F']),
        ("image/webp", b"RIFF\x10\0\0\0WEBPVP8 ".to_vec()),
    ];
    // Random bytes with a valid signature in front.
    let mut seed = 0x2545_f491_u64;
    for i in 0..60 {
        let mut b = if i % 2 == 0 {
            b"\x89PNG\r\n\x1a\n".to_vec()
        } else {
            vec![0xff, 0xd8, 0xff]
        };
        for _ in 0..(200 + i * 37) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            b.push(seed as u8);
        }
        hostile.push((if i % 2 == 0 { "image/png" } else { "image/jpeg" }, b));
    }
    let limits = Limits {
        memory_bytes: 512 * 1024 * 1024,
        cpu_time: std::time::Duration::from_secs(20),
        wall_time: std::time::Duration::from_secs(30),
        max_output_bytes: 4 * 1024 * 1024,
    };
    for (mime, bytes) in &hostile {
        // In process: an error, never a panic.
        assert!(image_info(mime, bytes).is_err(), "{mime} accepted");
        // Across the process boundary: refused or stopped, the parent carries on.
        match run_limited(&exe(), &[], &request_bytes_with(mime, bytes, None), &limits) {
            Ok(out) => assert!(matches!(parse_response(&out), Ok(Response::Refused { .. }))),
            Err(RunError::Failed { .. } | RunError::TimedOut(_) | RunError::OutputTooLarge(_)) => {}
            Err(e) => panic!("unexpected: {e}"),
        }
    }
}

#[test]
fn pdf_pictures_are_listed_as_figure_regions_with_their_page() {
    // A picture 306 x 198 points at (153, 396) on a 612 x 792 page: x 0.25, y 0.25, w 0.5, h 0.25.
    let doc =
        extractor::sample_pdf_with_image(&["Figure 1 shows review points."], (153.0, 396.0, 306.0, 198.0));
    let x = extract_full("application/pdf", &doc, Some(&pdfium())).expect("pdf");
    assert_eq!(x.figures.len(), 1, "{:?}", x.figures);
    let f = x.figures[0];
    assert_eq!(f.page, 1);
    for (got, want) in [(f.x, 0.25), (f.y, 0.25), (f.w, 0.5), (f.h, 0.25)] {
        assert!((got - want).abs() < 0.01, "{f:?}");
    }
    assert!(x.text.contains("Figure 1"));
}

#[test]
fn a_page_is_drawn_as_png_within_the_size_cap() {
    let doc = extractor::sample_pdf_with_image(&["Page text."], (72.0, 72.0, 100.0, 100.0));
    let (png, w, h) = render_page(&doc, &pdfium(), 1, 800).expect("render");
    assert!(w <= 800 && h <= 800 && h > w, "{w}x{h}");
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).expect("png");
    assert_eq!((img.width(), img.height()), (w, h));
    assert!(render_page(&doc, &pdfium(), 2, 800).is_err(), "no page 2");
}

#[test]
fn a_scanned_pdf_is_refused_with_a_code_and_its_pages_can_be_drawn_in_the_child() {
    let scan = extractor::sample_pdf_with_image(&[], (0.0, 0.0, 612.0, 792.0));
    let limits = Limits {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_time: std::time::Duration::from_secs(60),
        wall_time: std::time::Duration::from_secs(90),
        max_output_bytes: 32 * 1024 * 1024,
    };
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes_with("application/pdf", &scan, Some(&pdfium())),
        &limits,
    )
    .expect("child ran");
    match parse_response(&out).expect("answer") {
        Response::Refused {
            code, pages, reason, ..
        } => {
            assert_eq!(
                (code.as_deref(), pages),
                (Some("no_text_layer"), Some(1)),
                "{reason}"
            );
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    let out = run_limited(
        &exe(),
        &[],
        &render_request_bytes(&scan, &pdfium(), 1, 600),
        &limits,
    )
    .expect("child ran");
    match parse_response(&out).expect("answer") {
        Response::Rendered {
            png, width, height, ..
        } => {
            let img = decode_b64_png(&png);
            assert_eq!((img.width(), img.height()), (width, height));
        }
        other => panic!("expected a page, got {other:?}"),
    }
}

#[test]
fn a_region_is_cut_from_its_own_pixels_and_small_regions_are_enlarged_for_reading() {
    // Left half red, right half blue: the right-hand region must come back blue.
    let img = image::RgbImage::from_fn(800, 400, |x, _| {
        if x < 400 {
            image::Rgb([255, 0, 0])
        } else {
            image::Rgb([0, 0, 255])
        }
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("encode");
    let png = png.into_inner();
    let (out, w, h) =
        render_region("image/png", &png, None, None, [0.5, 0.0, 0.5, 1.0], 2000).expect("region");
    let got = image::load_from_memory(&out).expect("png").to_rgb8();
    assert_eq!((got.width(), got.height()), (w, h));
    assert_eq!((w, h), (1200, 1200), "a 400px region is enlarged 3x for reading");
    assert_eq!(got.get_pixel(w / 2, h / 2).0, [0, 0, 255]);
    // A tiny region is enlarged so OCR can read it; a big one is capped.
    let (_, w, _) = render_region("image/png", &png, None, None, [0.0, 0.0, 0.1, 0.1], 2000).expect("small");
    assert_eq!(w, 240);
    let (_, w, _) = render_region("image/png", &png, None, None, [0.0, 0.0, 1.0, 1.0], 300).expect("capped");
    assert_eq!(w, 300);
    // Regions outside the picture, empty or not numbers are refused.
    for r in [
        [0.6, 0.0, 0.5, 0.5],
        [0.0, 0.0, 0.0, 0.5],
        [f32::NAN, 0.0, 0.5, 0.5],
        [-0.1, 0.0, 0.5, 0.5],
    ] {
        assert!(
            render_region("image/png", &png, None, None, r, 2000).is_err(),
            "{r:?}"
        );
    }
    // A PDF page region, drawn in the child.
    let pdf = extractor::sample_pdf_with_image(&["Figure 1"], (153.0, 396.0, 306.0, 198.0));
    let out = run_limited(
        &exe(),
        &[],
        &region_request_bytes(
            "application/pdf",
            &pdf,
            Some(&pdfium()),
            Some(1),
            [0.25, 0.25, 0.5, 0.25],
            1000,
        ),
        &Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: std::time::Duration::from_secs(60),
            wall_time: std::time::Duration::from_secs(90),
            max_output_bytes: 32 * 1024 * 1024,
        },
    )
    .expect("child ran");
    match parse_response(&out).expect("answer") {
        Response::Rendered {
            png, width, height, ..
        } => {
            let img = decode_b64_png(&png);
            assert_eq!((img.width(), img.height()), (width, height));
            assert!(width <= 1000 && height < width, "{width}x{height}");
        }
        other => panic!("expected a region, got {other:?}"),
    }
    // A hostile picture asked for a region is refused in the child, never crashing the parent.
    let out = run_limited(
        &exe(),
        &[],
        &region_request_bytes(
            "image/png",
            &[0x89, b'P', b'N', b'G', 0, 0],
            None,
            None,
            [0.0, 0.0, 1.0, 1.0],
            500,
        ),
        &Limits {
            memory_bytes: 512 * 1024 * 1024,
            cpu_time: std::time::Duration::from_secs(20),
            wall_time: std::time::Duration::from_secs(30),
            max_output_bytes: 1024 * 1024,
        },
    )
    .expect("child ran");
    assert!(matches!(parse_response(&out), Ok(Response::Refused { .. })));
}

/// A 2×1 palette PNG: entry 0 red and fully transparent (tRNS), entry 1 opaque blue.
fn palette_png() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = ty.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }
    let raw = [0u8, 0, 1];
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 3, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"PLTE", &[255, 0, 0, 0, 0, 255]);
    chunk(&mut out, b"tRNS", &[0]);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn encoded(img: image::DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("encode");
    out.into_inner()
}

#[test]
fn pictures_for_export_are_decoded_here_to_rgba_within_the_cap() {
    use extractor::{export_pixels, picture_request_bytes, MAX_EXPORT_PX};
    // Alpha kept.
    let alpha = encoded(image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(
        4,
        2,
        |x, _| {
            if x < 2 {
                image::Rgba([255, 0, 0, 0])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        },
    )));
    let (w, h, px) = export_pixels("image/png", &alpha, None, None, None, 2000).expect("alpha");
    assert_eq!((w, h), (4, 2));
    assert_eq!(&px[..4], &[255, 0, 0, 0]);
    assert_eq!(&px[8..12], &[0, 0, 255, 255]);
    // 16-bit samples are scaled to 8 bits (0xC000 / 257 = 191).
    let deep = encoded(image::DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(
        3,
        3,
        image::Rgb([0u16, 0xC000, 0]),
    )));
    let (_, _, px) = export_pixels("image/png", &deep, None, None, None, 2000).expect("16-bit");
    assert_eq!(&px[..4], &[0, 191, 0, 255], "0xC000 scaled to 8 bits");
    // Palette transparency becomes alpha.
    let (_, _, px) = export_pixels("image/png", &palette_png(), None, None, None, 2000).expect("palette");
    assert_eq!(px, vec![255, 0, 0, 0, 0, 0, 255, 255]);
    // JPEG and WebP too; large pictures are reduced to the cap, never enlarged.
    for (fmt, mime) in [
        (image::ImageFormat::Jpeg, "image/jpeg"),
        (image::ImageFormat::WebP, "image/webp"),
    ] {
        let (w, h, px) = export_pixels(mime, &picture(fmt, 3000, 1500), None, None, None, 5000).expect(mime);
        assert_eq!((w, h), (MAX_EXPORT_PX, MAX_EXPORT_PX / 2));
        assert_eq!(px.len(), (w * h * 4) as usize);
    }
    let (w, h, _) = export_pixels(
        "image/png",
        &picture(image::ImageFormat::Png, 30, 20),
        None,
        None,
        None,
        2000,
    )
    .expect("small");
    assert_eq!((w, h), (30, 20));
    // Through the child, as the app asks: an answer of RGBA pixels, or a refusal for a hostile file.
    let limits = Limits {
        memory_bytes: 512 * 1024 * 1024,
        cpu_time: std::time::Duration::from_secs(20),
        wall_time: std::time::Duration::from_secs(30),
        max_output_bytes: 64 * 1024 * 1024,
    };
    let out = run_limited(
        &exe(),
        &[],
        &picture_request_bytes("image/png", &alpha, None, None, None, 2000),
        &limits,
    )
    .expect("ran");
    match parse_response(&out).expect("parsed") {
        Response::Picture {
            width, height, rgba, ..
        } => {
            assert_eq!((width, height), (4, 2));
            let px = base64::engine::general_purpose::STANDARD
                .decode(rgba)
                .expect("b64");
            assert_eq!(px.len(), 32);
        }
        other => panic!("{other:?}"),
    }
    for bad in [bomb(), alpha[..alpha.len() / 2].to_vec()] {
        let out = run_limited(
            &exe(),
            &[],
            &picture_request_bytes("image/png", &bad, None, None, None, 2000),
            &limits,
        )
        .expect("ran");
        assert!(matches!(parse_response(&out), Ok(Response::Refused { .. })));
    }
}
