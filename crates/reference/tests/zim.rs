//! Folio's ZIM reader against small ZIM files generated here (both namespace schemes, plain, xz
//! and zstd clusters, redirects, metadata, the title listing and the MD5 checksum).

use std::path::Path;

use md5::{Digest, Md5};
use reference::zim::{self, Zim};

struct E {
    ns: char,
    url: String,
    title: String,
    /// Index into the MIME list, or None for a redirect.
    mime: Option<u16>,
    redirect: Option<(char, String)>,
    content: Vec<u8>,
}

fn e(ns: char, url: &str, title: &str, mime: u16, content: &str) -> E {
    E {
        ns,
        url: url.into(),
        title: title.into(),
        mime: Some(mime),
        redirect: None,
        content: content.as_bytes().to_vec(),
    }
}

fn redirect(ns: char, url: &str, title: &str, to: (char, &str)) -> E {
    E {
        ns,
        url: url.into(),
        title: title.into(),
        mime: None,
        redirect: Some((to.0, to.1.into())),
        content: Vec::new(),
    }
}

fn cluster(blobs: &[Vec<u8>], compression: u8) -> Vec<u8> {
    let mut body = Vec::new();
    let n = blobs.len() as u32;
    let mut off = 4 * (n + 1);
    for b in blobs {
        body.extend_from_slice(&off.to_le_bytes());
        off += b.len() as u32;
    }
    body.extend_from_slice(&off.to_le_bytes());
    for b in blobs {
        body.extend_from_slice(b);
    }
    let mut out = vec![compression];
    match compression {
        1 => out.extend_from_slice(&body),
        4 => {
            let mut input = std::io::BufReader::new(body.as_slice());
            lzma_rs::xz_compress(&mut input, &mut out).expect("xz");
        }
        5 => out.extend(ruzstd::encoding::compress_to_vec(
            body.as_slice(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )),
        _ => unreachable!(),
    }
    out
}

/// Write a ZIM file: header, MIME list, URL and title pointers, directory entries, clusters
/// (content split over two), cluster pointers and the MD5 checksum.
fn write_zim(path: &Path, mut entries: Vec<E>, compression: u8, minor: u16, listing: bool) {
    let mimes = ["text/html", "text/plain", "image/png"];
    entries.sort_by(|a, b| (a.ns, a.url.as_bytes()).cmp(&(b.ns, b.url.as_bytes())));
    if listing {
        // Front articles (HTML content in C) in title order; X sorts after C and M.
        let mut front: Vec<(String, u32)> = entries
            .iter()
            .enumerate()
            .filter(|(_, x)| x.ns == 'C' && x.mime == Some(0))
            .map(|(i, x)| (x.title.clone(), i as u32))
            .collect();
        front.sort();
        let bytes: Vec<u8> = front.iter().flat_map(|(_, i)| i.to_le_bytes()).collect();
        entries.push(E {
            ns: 'X',
            url: "listing/titleOrdered/v1".into(),
            title: String::new(),
            mime: Some(1),
            redirect: None,
            content: bytes,
        });
    }
    let n = entries.len();
    let index = |ns: char, url: &str| {
        entries
            .iter()
            .position(|x| x.ns == ns && x.url == url)
            .expect("redirect target") as u32
    };
    // Content blobs: first half of content entries in cluster 0, the rest in cluster 1.
    let content: Vec<usize> = (0..n).filter(|&i| entries[i].mime.is_some()).collect();
    let half = content.len().div_ceil(2);
    let mut place = vec![(0u32, 0u32); n];
    let mut clusters_blobs: Vec<Vec<Vec<u8>>> = vec![Vec::new(), Vec::new()];
    for (k, &i) in content.iter().enumerate() {
        let c = usize::from(k >= half);
        place[i] = (c as u32, clusters_blobs[c].len() as u32);
        clusters_blobs[c].push(entries[i].content.clone());
    }
    let clusters: Vec<Vec<u8>> = clusters_blobs
        .iter()
        .enumerate()
        .map(|(i, b)| cluster(b, if i == 0 { compression } else { 1 }))
        .collect();
    let dirents: Vec<Vec<u8>> = (0..n)
        .map(|i| {
            let x = &entries[i];
            let mut d = Vec::new();
            d.extend_from_slice(&x.mime.unwrap_or(0xffff).to_le_bytes());
            d.push(0);
            d.push(x.ns as u8);
            d.extend_from_slice(&0u32.to_le_bytes());
            match &x.redirect {
                Some((ns, url)) => d.extend_from_slice(&index(*ns, url).to_le_bytes()),
                None => {
                    d.extend_from_slice(&place[i].0.to_le_bytes());
                    d.extend_from_slice(&place[i].1.to_le_bytes());
                }
            }
            d.extend_from_slice(x.url.as_bytes());
            d.push(0);
            d.extend_from_slice(x.title.as_bytes());
            d.push(0);
            d
        })
        .collect();
    let mut title_order: Vec<u32> = (0..n as u32).collect();
    title_order.sort_by(|&a, &b| {
        let t = |i: u32| {
            let x = &entries[i as usize];
            (
                x.ns,
                if x.title.is_empty() {
                    x.url.clone()
                } else {
                    x.title.clone()
                },
            )
        };
        t(a).cmp(&t(b))
    });
    let mut mime_list = Vec::new();
    for m in mimes {
        mime_list.extend_from_slice(m.as_bytes());
        mime_list.push(0);
    }
    mime_list.push(0);
    let mime_pos = 80u64;
    let url_ptr_pos = mime_pos + mime_list.len() as u64;
    let title_ptr_pos = url_ptr_pos + 8 * n as u64;
    let dirents_pos = title_ptr_pos + 4 * n as u64;
    let mut pos = dirents_pos;
    let mut dirent_pos = Vec::new();
    for d in &dirents {
        dirent_pos.push(pos);
        pos += d.len() as u64;
    }
    let mut cluster_pos = Vec::new();
    for c in &clusters {
        cluster_pos.push(pos);
        pos += c.len() as u64;
    }
    let cluster_ptr_pos = pos;
    let checksum_pos = cluster_ptr_pos + 8 * clusters.len() as u64;
    let mut f = Vec::new();
    f.extend_from_slice(&zim::MAGIC.to_le_bytes());
    f.extend_from_slice(&6u16.to_le_bytes());
    f.extend_from_slice(&minor.to_le_bytes());
    f.extend_from_slice(&[7u8; 16]);
    f.extend_from_slice(&(n as u32).to_le_bytes());
    f.extend_from_slice(&(clusters.len() as u32).to_le_bytes());
    for v in [url_ptr_pos, title_ptr_pos, cluster_ptr_pos, mime_pos] {
        f.extend_from_slice(&v.to_le_bytes());
    }
    f.extend_from_slice(&u32::MAX.to_le_bytes());
    f.extend_from_slice(&u32::MAX.to_le_bytes());
    f.extend_from_slice(&checksum_pos.to_le_bytes());
    assert_eq!(f.len(), 80);
    f.extend_from_slice(&mime_list);
    for p in &dirent_pos {
        f.extend_from_slice(&p.to_le_bytes());
    }
    for t in &title_order {
        f.extend_from_slice(&t.to_le_bytes());
    }
    for d in &dirents {
        f.extend_from_slice(d);
    }
    for c in &clusters {
        f.extend_from_slice(c);
    }
    for p in &cluster_pos {
        f.extend_from_slice(&p.to_le_bytes());
    }
    assert_eq!(f.len() as u64, checksum_pos);
    let sum = Md5::digest(&f);
    f.extend_from_slice(&sum);
    std::fs::write(path, f).expect("write");
}

const RAY: &str = "<html><head><title>x</title><style>p{}</style></head><body><h1>Ray Charles</h1>\
<p>Ray Charles Robinson was an American singer<sup class=\"reference\">[1]</sup> and pianist.</p>\
<table><tr><td>Infobox</td></tr></table>\
<h2>Early life<span class=\"mw-editsection\">edit</span></h2><p>He was born in Albany, Georgia.</p>\
<script>alert(1)</script><ul><li>One</li><li>Two &amp; three</li></ul></body></html>";

fn entries(ns: char) -> Vec<E> {
    vec![
        e(ns, "Ray_Charles", "Ray Charles", 0, RAY),
        e(
            ns,
            "Raymond_Carver",
            "Raymond Carver",
            0,
            "<h1>Raymond Carver</h1><p>Raymond Carver was a writer.</p>",
        ),
        e(ns, "Albany", "Albany", 0, "<p>Albany is a city.</p>"),
        e(ns, "Picture.png", "", 2, "PNGDATA"),
        redirect(ns, "Ray_Robinson", "Ray Robinson", (ns, "Ray_Charles")),
        e('M', "Title", "", 1, "Wikipedia (English) test"),
        e('M', "Name", "", 1, "wikipedia_en_test_mini"),
        e('M', "Creator", "", 1, "Wikipedia"),
        e('M', "Publisher", "", 1, "Kiwix"),
        e('M', "Date", "", 1, "2026-11-01"),
        e('M', "Language", "", 1, "eng"),
    ]
}

fn check_reads(z: &Zim) {
    let meta = z.all_metadata();
    assert_eq!(
        meta.get("Title").map(String::as_str),
        Some("Wikipedia (English) test")
    );
    assert_eq!(meta.get("Date").map(String::as_str), Some("2026-11-01"));
    let (hits, more) = z.search_titles("ray", 10);
    let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
    assert!(titles.contains(&"Ray Charles"), "{titles:?}");
    assert!(titles.contains(&"Raymond Carver"), "{titles:?}");
    assert!(!titles.contains(&"Albany"));
    assert!(!more);
    let (hits, more) = z.search_titles("Ray", 1);
    assert_eq!(hits.len(), 1);
    assert!(more);
    let a = z.read_article("Ray_Charles").expect("article");
    assert_eq!(a.title, "Ray Charles");
    assert!(a.redirected_from.is_none());
    let text: Vec<&str> = a
        .sections
        .iter()
        .flat_map(|s| s.paragraphs.iter().map(String::as_str))
        .collect();
    assert!(
        text.contains(&"Ray Charles Robinson was an American singer and pianist."),
        "{text:?}"
    );
    assert!(text.contains(&"Two & three"), "{text:?}");
    assert!(!text
        .iter()
        .any(|t| t.contains("alert") || t.contains("Infobox") || t.contains("[1]") || t.contains("p{}")));
    let early = a
        .sections
        .iter()
        .find(|s| s.heading.as_deref() == Some("Early life"))
        .expect("section");
    assert_eq!(early.level, 2);
    assert_eq!(
        early.paragraphs,
        vec!["He was born in Albany, Georgia.", "One", "Two & three"]
    );
    let r = z.read_article("Ray_Robinson").expect("redirect");
    assert_eq!(r.title, "Ray Charles");
    assert_eq!(r.path, "Ray_Charles");
    assert_eq!(r.redirected_from.as_deref(), Some("Ray Robinson"));
    assert!(z
        .read_article("Picture.png")
        .expect_err("not an article")
        .contains("not an article"));
    assert!(z.read_article("Nowhere").is_err());
    assert_eq!(
        zim::article_url(&meta, "Ray_Charles").as_deref(),
        Some("https://en.wikipedia.org/wiki/Ray_Charles")
    );
    assert!(zim::licence(&meta).0.contains("CC BY-SA 4.0"));
}

#[test]
fn a_new_style_zim_with_zstd_clusters_and_a_title_listing_is_read() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("new.zim");
    write_zim(&p, entries('C'), 5, 1, true);
    let z = Zim::open(&p).expect("open");
    assert_eq!(z.article_namespace(), 'C');
    check_reads(&z);
    assert_eq!(zim::verify_checksum(&p).expect("checksum").len(), 32);
}

#[test]
fn an_old_style_zim_with_xz_clusters_is_read() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("old.zim");
    write_zim(&p, entries('A'), 4, 0, false);
    let z = Zim::open(&p).expect("open");
    assert_eq!(z.article_namespace(), 'A');
    check_reads(&z);
}

#[test]
fn uncompressed_clusters_are_read() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("plain.zim");
    write_zim(&p, entries('C'), 1, 1, false);
    check_reads(&Zim::open(&p).expect("open"));
}

#[test]
fn a_changed_byte_fails_the_files_own_checksum() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("t.zim");
    write_zim(&p, entries('C'), 5, 1, true);
    let mut b = std::fs::read(&p).expect("read");
    let at = b.len() - 40;
    b[at] ^= 0x20;
    std::fs::write(&p, &b).expect("write");
    let why = zim::verify_checksum(&p).expect_err("refused");
    assert!(why.contains("does not match its own checksum"), "{why}");
}

#[test]
fn damaged_and_foreign_files_are_refused_in_words() {
    let dir = tempfile::tempdir().expect("dir");
    let p = dir.path().join("x.zim");
    std::fs::write(
        &p,
        b"not a zim file at all, just text that is long enough to have a header....",
    )
    .expect("w");
    assert_eq!(Zim::open(&p).err().as_deref(), Some("This is not a ZIM file."));
    write_zim(&p, entries('C'), 5, 1, true);
    let b = std::fs::read(&p).expect("read");
    std::fs::write(&p, &b[..200]).expect("truncate");
    assert!(Zim::open(&p).err().expect("refused").contains("damaged"));
    // A cluster whose contents are garbage is reported, not trusted.
    write_zim(&p, entries('C'), 5, 1, false);
    let mut b = std::fs::read(&p).expect("read");
    let z = Zim::open(&p).expect("open");
    let first_cluster = {
        let pos = z.header.cluster_ptr_pos as usize;
        u64::from_le_bytes(b[pos..pos + 8].try_into().expect("8")) as usize
    };
    drop(z);
    for x in &mut b[first_cluster + 1..first_cluster + 12] {
        *x = 0xAB;
    }
    std::fs::write(&p, &b).expect("w");
    let z = Zim::open(&p).expect("header still fine");
    assert!(z.read_article("Albany").is_err() || z.read_article("Ray_Charles").is_err());
}
