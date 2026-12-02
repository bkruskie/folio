//! Folio's own reader for Kiwix ZIM files (the openZIM format, versions 5 and 6): header, MIME
//! list, directory entries, URL and title indexes, clusters stored plain, xz or zstd compressed
//! (pure-Rust decoders), redirects, metadata (`M/Title`, `M/Date`…) and the file's MD5
//! checksum. Title search uses the file's title index (`X/listing/titleOrdered/v1` when present,
//! else the header's); full-text search (Xapian) is not read.
//!
//! Untrusted input: every position is checked against the file size, a cluster decompresses to
//! at most [`MAX_CLUSTER`], an article is shown as text (no script, style or remote content), and
//! nothing is followed outside the file.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use csm::{ArticleHit, ArticleSection};

pub const MAGIC: u32 = 72_173_914;
/// Largest decompressed cluster read.
pub const MAX_CLUSTER: usize = 128 * 1024 * 1024;
/// Largest article shown (characters of text).
pub const MAX_ARTICLE_CHARS: usize = 300_000;
const CACHE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub major: u16,
    pub minor: u16,
    pub uuid: [u8; 16],
    pub entry_count: u32,
    pub cluster_count: u32,
    pub url_ptr_pos: u64,
    pub title_ptr_pos: u64,
    pub cluster_ptr_pos: u64,
    pub mime_list_pos: u64,
    pub main_page: u32,
    pub checksum_pos: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Blob {
        cluster: u32,
        blob: u32,
    },
    Redirect(u32),
    /// A link target or deleted entry (no content).
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirent {
    pub mime: u16,
    pub namespace: char,
    pub revision: u32,
    pub target: Target,
    pub url: String,
    pub title: String,
}

impl Dirent {
    /// The title, or the URL when the title is empty (as the format says).
    pub fn shown_title(&self) -> &str {
        if self.title.is_empty() {
            &self.url
        } else {
            &self.title
        }
    }
}

/// An article as read from the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub path: String,
    pub sections: Vec<ArticleSection>,
    pub truncated: bool,
    pub redirected_from: Option<String>,
    /// The directory entry's revision number (0 in files that do not record one).
    pub revision: u32,
}

pub struct Zim {
    file: Mutex<File>,
    pub header: Header,
    pub len: u64,
    mimes: Vec<String>,
    /// Entry indexes in title order (from `X/listing/titleOrdered/v1`), when the file has it.
    title_listing: Option<Vec<u32>>,
    cache: Mutex<Vec<(u32, Arc<Cluster>)>>,
}

struct Cluster {
    data: Vec<u8>,
    offsets: Vec<u64>,
}

fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn le64(b: &[u8], i: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[i..i + 8]);
    u64::from_le_bytes(a)
}

fn damaged(what: &str) -> String {
    format!("This ZIM file is damaged or not a ZIM file ({what}).")
}

/// A writer that refuses to grow past a limit (decompression bombs stop early).
struct Limited {
    buf: Vec<u8>,
    limit: usize,
}

impl Write for Limited {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.buf.len() + b.len() > self.limit {
            return Err(std::io::Error::other("too large"));
        }
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Zim {
    pub fn open(path: &Path) -> Result<Zim, String> {
        let mut f = File::open(path).map_err(|_| "Folio could not open that file.".to_string())?;
        let len = f
            .metadata()
            .map_err(|_| "Folio could not read that file.".to_string())?
            .len();
        let mut h = [0u8; 80];
        let mut got = 0;
        while got < h.len() {
            match f.read(&mut h[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => return Err("Folio could not read that file.".into()),
            }
        }
        if got < 4 || le32(&h, 0) != MAGIC {
            return Err("This is not a ZIM file.".into());
        }
        if got < h.len() {
            return Err(damaged("too short"));
        }
        let header = Header {
            major: le16(&h, 4),
            minor: le16(&h, 6),
            uuid: h[8..24].try_into().map_err(|_| damaged("header"))?,
            entry_count: le32(&h, 24),
            cluster_count: le32(&h, 28),
            url_ptr_pos: le64(&h, 32),
            title_ptr_pos: le64(&h, 40),
            cluster_ptr_pos: le64(&h, 48),
            mime_list_pos: le64(&h, 56),
            main_page: le32(&h, 64),
            checksum_pos: le64(&h, 72),
        };
        if !(5..=6).contains(&header.major) {
            return Err(format!(
                "This ZIM file is version {}; Folio reads versions 5 and 6.",
                header.major
            ));
        }
        let fits = |pos: u64, n: u64| pos.checked_add(n).is_some_and(|e| e <= len);
        if !fits(header.url_ptr_pos, header.entry_count as u64 * 8)
            || !fits(header.cluster_ptr_pos, header.cluster_count as u64 * 8)
            || !fits(header.mime_list_pos, 1)
            || (header.title_ptr_pos != u64::MAX
                && header.title_ptr_pos != 0
                && !fits(header.title_ptr_pos, header.entry_count as u64 * 4))
        {
            return Err(damaged("an index runs past the end"));
        }
        // MIME types: zero-terminated strings ending with an empty one.
        f.seek(SeekFrom::Start(header.mime_list_pos))
            .map_err(|_| damaged("MIME list"))?;
        let mut raw = Vec::new();
        Read::by_ref(&mut f)
            .take(64 * 1024)
            .read_to_end(&mut raw)
            .map_err(|_| damaged("MIME list"))?;
        let mut mimes = Vec::new();
        for s in raw.split(|&b| b == 0) {
            if s.is_empty() || mimes.len() >= 4_096 {
                break;
            }
            mimes.push(String::from_utf8_lossy(s).into_owned());
        }
        let mut z = Zim {
            file: Mutex::new(f),
            header,
            len,
            mimes,
            title_listing: None,
            cache: Mutex::new(Vec::new()),
        };
        if let Some(i) = z.find('X', "listing/titleOrdered/v1") {
            if let Ok(b) = z.content(i) {
                let ids: Vec<u32> = b
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c))
                    .collect();
                if ids.iter().all(|&x| x < header.entry_count) {
                    z.title_listing = Some(ids);
                }
            }
        }
        Ok(z)
    }

    /// Files written with the newer namespace scheme keep articles in `C` (else `A`).
    pub fn article_namespace(&self) -> char {
        if self.header.major >= 6 && self.header.minor >= 1 {
            'C'
        } else {
            'A'
        }
    }

    fn read_at(&self, pos: u64, n: usize) -> Result<Vec<u8>, String> {
        if pos.checked_add(n as u64).is_none_or(|e| e > self.len) {
            return Err(damaged("a position runs past the end"));
        }
        let mut f = self.file.lock().map_err(|_| damaged("busy"))?;
        f.seek(SeekFrom::Start(pos)).map_err(|_| damaged("seek"))?;
        let mut b = vec![0u8; n];
        f.read_exact(&mut b).map_err(|_| damaged("read"))?;
        Ok(b)
    }

    pub fn mime(&self, d: &Dirent) -> Option<&str> {
        self.mimes.get(d.mime as usize).map(String::as_str)
    }

    /// Directory entry number `idx` (in URL order).
    pub fn dirent(&self, idx: u32) -> Result<Dirent, String> {
        if idx >= self.header.entry_count {
            return Err(damaged("entry number"));
        }
        let ptr = le64(&self.read_at(self.header.url_ptr_pos + idx as u64 * 8, 8)?, 0);
        let avail = (self.len.saturating_sub(ptr)).min(4_096) as usize;
        let b = self.read_at(ptr, avail)?;
        if b.len() < 8 {
            return Err(damaged("entry"));
        }
        let mime = le16(&b, 0);
        let param_len = b[2] as usize;
        let namespace = b[3] as char;
        let revision = le32(&b, 4);
        let (target, mut i) = match mime {
            0xffff => {
                if b.len() < 12 {
                    return Err(damaged("entry"));
                }
                (Target::Redirect(le32(&b, 8)), 12)
            }
            0xfffe | 0xfffd => (Target::Nothing, 8),
            _ => {
                if b.len() < 16 {
                    return Err(damaged("entry"));
                }
                (
                    Target::Blob {
                        cluster: le32(&b, 8),
                        blob: le32(&b, 12),
                    },
                    16,
                )
            }
        };
        let mut take = || -> Result<String, String> {
            let end = b[i..]
                .iter()
                .position(|&c| c == 0)
                .ok_or_else(|| damaged("entry name"))?;
            let s = String::from_utf8_lossy(&b[i..i + end]).into_owned();
            i += end + 1;
            Ok(s)
        };
        let url = take()?;
        let title = take()?;
        let _ = param_len;
        Ok(Dirent {
            mime,
            namespace,
            revision,
            target,
            url,
            title,
        })
    }

    /// The entry at `path` in namespace `ns` (binary search of the URL index).
    pub fn find(&self, ns: char, path: &str) -> Option<u32> {
        let key = (ns, path.as_bytes());
        let (mut lo, mut hi) = (0u32, self.header.entry_count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let d = self.dirent(mid).ok()?;
            match (d.namespace, d.url.as_bytes()).cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    fn title_count(&self) -> u32 {
        match &self.title_listing {
            Some(l) => l.len() as u32,
            None => self.header.entry_count,
        }
    }

    /// Entry number of the `i`-th entry in title order.
    fn title_entry(&self, i: u32) -> Result<u32, String> {
        match &self.title_listing {
            Some(l) => l.get(i as usize).copied().ok_or_else(|| damaged("title index")),
            None => Ok(le32(
                &self.read_at(self.header.title_ptr_pos + i as u64 * 4, 4)?,
                0,
            )),
        }
    }

    /// Articles whose titles start with `prefix` (as typed, then capitalised, lower case and
    /// title case), at most `limit`. Returns the hits and whether there were more.
    pub fn search_titles(&self, prefix: &str, limit: usize) -> (Vec<ArticleHit>, bool) {
        let ns = self.article_namespace();
        let prefix = prefix.trim();
        if prefix.is_empty() || (self.title_listing.is_none() && self.header.title_ptr_pos == u64::MAX) {
            return (Vec::new(), false);
        }
        let mut variants = vec![prefix.to_string()];
        let cap_first = |s: &str| {
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        };
        variants.push(cap_first(prefix));
        variants.push(prefix.to_lowercase());
        variants.push(prefix.split(' ').map(cap_first).collect::<Vec<_>>().join(" "));
        let mut seen = std::collections::HashSet::new();
        let mut hits = Vec::new();
        let mut more = false;
        for v in variants {
            if !seen.insert(v.clone()) {
                continue;
            }
            let key = (ns, v.as_bytes());
            let (mut lo, mut hi) = (0u32, self.title_count());
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let Ok(d) = self.title_entry(mid).and_then(|e| self.dirent(e)) else {
                    return (hits, more);
                };
                if (d.namespace, d.shown_title().as_bytes()) < key {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            let mut i = lo;
            while i < self.title_count() {
                let Ok(e) = self.title_entry(i) else { break };
                let Ok(d) = self.dirent(e) else { break };
                if d.namespace != ns || !d.shown_title().starts_with(v.as_str()) {
                    break;
                }
                i += 1;
                if hits.iter().any(|h: &ArticleHit| h.path == d.url) {
                    continue;
                }
                if hits.len() >= limit {
                    more = true;
                    break;
                }
                hits.push(ArticleHit {
                    title: d.shown_title().to_string(),
                    path: d.url,
                });
            }
        }
        (hits, more)
    }

    fn cluster(&self, n: u32) -> Result<Arc<Cluster>, String> {
        if let Ok(c) = self.cache.lock() {
            if let Some((_, x)) = c.iter().find(|(k, _)| *k == n) {
                return Ok(x.clone());
            }
        }
        if n >= self.header.cluster_count {
            return Err(damaged("cluster number"));
        }
        let start = le64(&self.read_at(self.header.cluster_ptr_pos + n as u64 * 8, 8)?, 0);
        // The cluster ends at the next thing in the file after it.
        let mut end = self.len;
        let mut candidates = vec![
            self.header.url_ptr_pos,
            self.header.title_ptr_pos,
            self.header.cluster_ptr_pos,
            self.header.mime_list_pos,
            self.header.checksum_pos,
        ];
        if n + 1 < self.header.cluster_count {
            candidates.push(le64(
                &self.read_at(self.header.cluster_ptr_pos + (n as u64 + 1) * 8, 8)?,
                0,
            ));
        }
        for c in candidates {
            if c > start && c < end {
                end = c;
            }
        }
        if start >= end || end - start > (MAX_CLUSTER as u64) * 2 {
            return Err(damaged("cluster size"));
        }
        let raw = self.read_at(start, (end - start) as usize)?;
        let info = *raw.first().ok_or_else(|| damaged("cluster"))?;
        let extended = info & 0x10 != 0;
        let data = match info & 0x0f {
            0 | 1 => raw[1..].to_vec(),
            4 => {
                let mut out = Limited {
                    buf: Vec::new(),
                    limit: MAX_CLUSTER,
                };
                let mut input = BufReader::new(&raw[1..]);
                lzma_rs::xz_decompress(&mut input, &mut out).map_err(|_| damaged("xz cluster"))?;
                out.buf
            }
            5 => {
                let dec = ruzstd::decoding::StreamingDecoder::new(&raw[1..])
                    .map_err(|_| damaged("zstd cluster"))?;
                let mut out = Vec::new();
                dec.take(MAX_CLUSTER as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| damaged("zstd cluster"))?;
                if out.len() > MAX_CLUSTER {
                    return Err("A part of this ZIM file is larger than Folio reads.".into());
                }
                out
            }
            c => {
                return Err(format!(
                    "This ZIM file uses a compression Folio does not read ({c}); newer files use zstd or xz."
                ))
            }
        };
        let w = if extended { 8 } else { 4 };
        if data.len() < w {
            return Err(damaged("cluster offsets"));
        }
        let read = |i: usize| -> u64 {
            if extended {
                le64(&data, i)
            } else {
                le32(&data, i) as u64
            }
        };
        let first = read(0);
        if first == 0 || first % w as u64 != 0 || first as usize > data.len() {
            return Err(damaged("cluster offsets"));
        }
        let count = first as usize / w;
        let mut offsets = Vec::with_capacity(count);
        for k in 0..count {
            let o = read(k * w);
            if o as usize > data.len() || offsets.last().is_some_and(|&p| o < p) {
                return Err(damaged("cluster offsets"));
            }
            offsets.push(o);
        }
        let c = Arc::new(Cluster { data, offsets });
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE {
                cache.remove(0);
            }
            cache.push((n, c.clone()));
        }
        Ok(c)
    }

    /// The bytes of entry `idx` (redirects followed, at most 8).
    pub fn content(&self, idx: u32) -> Result<Vec<u8>, String> {
        let mut d = self.dirent(idx)?;
        for _ in 0..8 {
            match d.target {
                Target::Redirect(r) => d = self.dirent(r)?,
                _ => break,
            }
        }
        match d.target {
            Target::Blob { cluster, blob } => {
                let c = self.cluster(cluster)?;
                let b = blob as usize;
                if b + 1 >= c.offsets.len() {
                    return Err(damaged("blob number"));
                }
                Ok(c.data[c.offsets[b] as usize..c.offsets[b + 1] as usize].to_vec())
            }
            _ => Err("That entry has no content.".into()),
        }
    }

    /// Follow redirects from `idx`: the final entry number and the dirent.
    pub fn resolve(&self, idx: u32) -> Result<(u32, Dirent), String> {
        let mut i = idx;
        let mut d = self.dirent(i)?;
        for _ in 0..8 {
            match d.target {
                Target::Redirect(r) => {
                    i = r;
                    d = self.dirent(r)?;
                }
                _ => return Ok((i, d)),
            }
        }
        Err("That entry redirects too many times.".into())
    }

    /// An article by its path in the article namespace: its title, its text as sections, whether
    /// the text was cut, and the title it was reached from when it was a redirect.
    pub fn read_article(&self, path: &str) -> Result<Article, String> {
        let ns = self.article_namespace();
        let idx = self
            .find(ns, path)
            .ok_or_else(|| "That article is not in this file.".to_string())?;
        let first = self.dirent(idx)?;
        let (_, d) = self.resolve(idx)?;
        let mime = self.mime(&d).unwrap_or("");
        if !mime.starts_with("text/html") {
            return Err(format!("That entry is not an article ({mime})."));
        }
        let Target::Blob { .. } = d.target else {
            return Err("That entry has no content.".into());
        };
        let bytes = self.content(idx)?;
        let html = String::from_utf8_lossy(&bytes);
        let (sections, heading, truncated) = html_sections(&html);
        let redirected_from =
            matches!(first.target, Target::Redirect(_)).then(|| first.shown_title().to_string());
        Ok(Article {
            title: heading
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| d.shown_title().to_string()),
            path: d.url.clone(),
            sections,
            truncated,
            redirected_from,
            revision: d.revision,
        })
    }

    /// A metadata value (`M/Title`, `M/Date`…), as text.
    pub fn metadata(&self, name: &str) -> Option<String> {
        let i = self.find('M', name)?;
        let b = self.content(i).ok()?;
        let s = String::from_utf8_lossy(&b).trim().to_string();
        (!s.is_empty() && s.len() <= 4_000).then_some(s)
    }

    /// Every metadata value Folio shows.
    pub fn all_metadata(&self) -> HashMap<String, String> {
        [
            "Name",
            "Title",
            "Creator",
            "Publisher",
            "Date",
            "Description",
            "Language",
            "License",
            "Source",
            "Flavour",
        ]
        .iter()
        .filter_map(|k| self.metadata(k).map(|v| (k.to_string(), v)))
        .collect()
    }
}

/// Check the file's own MD5 checksum (the last 16 bytes, over everything before them). Returns
/// the checksum as hex. Reads the whole file.
pub fn verify_checksum(path: &Path) -> Result<String, String> {
    use md5::{Digest, Md5};
    let z = Zim::open(path)?;
    let pos = z.header.checksum_pos;
    if pos == 0 || pos.checked_add(16) != Some(z.len) {
        return Err("This ZIM file has no checksum to check it against.".into());
    }
    let stored = z.read_at(pos, 16)?;
    drop(z);
    let f = File::open(path).map_err(|_| "Folio could not open that file.".to_string())?;
    let mut r = BufReader::with_capacity(1 << 20, f).take(pos);
    let mut h = Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r
            .read(&mut buf)
            .map_err(|_| "Folio could not read that file.".to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got = h.finalize();
    if got.as_slice() != stored.as_slice() {
        return Err(
            "This ZIM file does not match its own checksum: it is damaged or incomplete. It was not installed."
                .into(),
        );
    }
    Ok(hex::encode(got))
}

const BLOCKS: &[&str] = &[
    "p",
    "li",
    "dd",
    "dt",
    "blockquote",
    "figcaption",
    "pre",
    "div",
    "section",
    "br",
    "tr",
    "caption",
];
const SKIP: &[&str] = &[
    "script", "style", "head", "svg", "math", "nav", "footer", "noscript", "button", "form",
];

/// An article's HTML as sections of plain paragraphs (headings h1–h6 start sections). Footnote
/// markers ("[1]") and edit links are left out. Returns the sections, the first heading (the
/// title) and whether the text was cut.
pub fn html_sections(html: &str) -> (Vec<ArticleSection>, Option<String>, bool) {
    let tokens = match extractor::html::tokens(html) {
        Ok(t) => t,
        Err(_) => return (Vec::new(), None, true),
    };
    use extractor::html::Token;
    let mut sections = vec![ArticleSection {
        heading: None,
        level: 0,
        paragraphs: Vec::new(),
    }];
    let mut cur = String::new();
    let mut heading: Option<(u8, String)> = None;
    let mut title = None;
    let mut skip: Vec<String> = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    fn flush(cur: &mut String, sections: &mut [ArticleSection], total: &mut usize) {
        let t = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            *total += t.chars().count();
            if let Some(s) = sections.last_mut() {
                s.paragraphs.push(t);
            }
        }
        cur.clear();
    }
    for t in &tokens {
        if total > MAX_ARTICLE_CHARS {
            truncated = true;
            break;
        }
        match t {
            Token::Open { name, attrs } => {
                let class = attrs
                    .iter()
                    .find(|(k, _)| k == "class")
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("");
                let note = (name == "sup" && class.contains("reference"))
                    || class.contains("mw-editsection")
                    || class.contains("noprint");
                if !skip.is_empty() || SKIP.contains(&name.as_str()) || note || name == "table" {
                    if !matches!(name.as_str(), "br" | "img" | "hr" | "meta" | "link" | "input") {
                        skip.push(name.clone());
                    }
                    continue;
                }
                if let Some(l) = name
                    .strip_prefix('h')
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|l| (1..=6).contains(l))
                {
                    flush(&mut cur, &mut sections, &mut total);
                    heading = Some((l, String::new()));
                } else if BLOCKS.contains(&name.as_str()) {
                    flush(&mut cur, &mut sections, &mut total);
                }
            }
            Token::Close { name } => {
                if let Some(top) = skip.last() {
                    if top == name {
                        skip.pop();
                    }
                    continue;
                }
                if let Some((l, text)) = heading.as_ref() {
                    if name.strip_prefix('h').and_then(|n| n.parse::<u8>().ok()) == Some(*l) {
                        let h = text.split_whitespace().collect::<Vec<_>>().join(" ");
                        if *l == 1 && title.is_none() {
                            title = Some(h);
                        } else if !h.is_empty() {
                            sections.push(ArticleSection {
                                heading: Some(h),
                                level: *l,
                                paragraphs: Vec::new(),
                            });
                        }
                        heading = None;
                        continue;
                    }
                }
                if BLOCKS.contains(&name.as_str()) {
                    flush(&mut cur, &mut sections, &mut total);
                }
            }
            Token::Text(s) if skip.is_empty() => {
                if let Some((_, h)) = heading.as_mut() {
                    h.push_str(s);
                } else {
                    cur.push_str(s);
                    cur.push(' ');
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut sections, &mut total);
    sections.retain(|s| s.heading.is_some() || !s.paragraphs.is_empty());
    (sections, title, truncated)
}

/// Wikimedia projects, whose text is CC BY-SA 4.0 by the projects' terms.
const WIKIMEDIA: &[&str] = &[
    "wikipedia",
    "wiktionary",
    "wikibooks",
    "wikiquote",
    "wikivoyage",
    "wikisource",
    "wikinews",
    "wikiversity",
];

/// The Wikimedia project and language a Kiwix file name states (`wikipedia_en_all_maxi`).
pub fn wikimedia_project(name: &str) -> Option<(&'static str, String)> {
    let mut p = name.split('_');
    let project = p.next()?;
    let lang = p.next()?;
    let known = WIKIMEDIA.iter().find(|w| **w == project)?;
    (lang.len() >= 2 && lang.len() <= 3 && lang.chars().all(|c| c.is_ascii_lowercase()))
        .then(|| (*known, lang.to_string()))
}

/// The article's address on the original site: from the file's `Source`, or for a Wikimedia
/// file from its name. `None` when the file gives neither.
pub fn article_url(meta: &HashMap<String, String>, path: &str) -> Option<String> {
    let page = crate::online::encode_title(path);
    if let Some((project, lang)) = meta.get("Name").and_then(|n| wikimedia_project(n)) {
        return Some(format!("https://{lang}.{project}.org/wiki/{page}"));
    }
    let src = meta.get("Source")?;
    (src.starts_with("https://") || src.starts_with("http://"))
        .then(|| format!("{}/{page}", src.trim_end_matches('/')))
}

/// The licence a ZIM file's content is under: its own `License`, or Wikimedia's terms for a
/// Wikimedia file; otherwise unknown, said so.
pub fn licence(meta: &HashMap<String, String>) -> (String, Option<String>) {
    if let Some(l) = meta.get("License") {
        return (l.clone(), None);
    }
    let wikimedia = meta.get("Name").and_then(|n| wikimedia_project(n)).is_some()
        || meta
            .get("Creator")
            .is_some_and(|c| WIKIMEDIA.iter().any(|w| c.to_lowercase() == *w));
    if wikimedia {
        (
            "CC BY-SA 4.0 (Wikimedia project text, by its contributors)".into(),
            Some("https://creativecommons.org/licenses/by-sa/4.0/".into()),
        )
    } else {
        (
            "Not stated in the file: check the publisher's terms before reusing text.".into(),
            None,
        )
    }
}
