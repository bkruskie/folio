//! Folio's own reader for Kiwix ZIM files (the openZIM format, versions 5 and 6): header, MIME
//! list, directory entries, URL and title indexes, clusters stored plain, xz or zstd compressed
//! (pure-Rust decoders), redirects, metadata (`M/Title`, `M/Date`…) and the file's MD5
//! checksum. Title search uses the file's title index (`X/listing/titleOrdered/v1` when present,
//! else the header's); the file's own full-text index (Xapian) is not read: [`index`] reads every
//! article once so Folio can build its own (ADR-0052 §4, ADR-0055).
//!
//! Untrusted input, read **only in the limited extractor child** (ADR-0055): the child is handed
//! the open file (never its path) and answers with the index or one article as text. Every
//! position is checked against the file size, a cluster decompresses to at most
//! [`MAX_CLUSTER`], redirects are followed at most [`MAX_REDIRECTS`] times (cycles are refused),
//! an article is shown as text (no script, style or remote content) with its links to other
//! articles of the same file, and nothing is followed outside the file.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use csm::{ArticleHit, ArticleImage, ArticleLink, ArticleSection};
use serde::{Deserialize, Serialize};

pub const MAGIC: u32 = 72_173_914;
/// Largest decompressed cluster read.
pub const MAX_CLUSTER: usize = 128 * 1024 * 1024;
/// Most redirects followed from one entry (a cycle is refused before this).
pub const MAX_REDIRECTS: usize = 8;
/// Most links kept from one article.
pub const MAX_LINKS: usize = 3_000;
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
    /// Largest decompressed cluster read ([`MAX_CLUSTER`]; lower in tests).
    max_cluster: usize,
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
        let f = File::open(path).map_err(|_| "Folio could not open that file.".to_string())?;
        Self::from_file(f)
    }

    /// Read a ZIM file from a handle (the extractor child is given the handle, not the path).
    pub fn from_file(mut f: File) -> Result<Zim, String> {
        f.seek(SeekFrom::Start(0))
            .map_err(|_| "Folio could not read that file.".to_string())?;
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
            max_cluster: MAX_CLUSTER,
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
        if start >= end || end - start > (self.max_cluster as u64) * 2 {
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
                    limit: self.max_cluster,
                };
                let mut input = BufReader::new(&raw[1..]);
                if lzma_rs::xz_decompress(&mut input, &mut out).is_err() {
                    return Err(if out.buf.len() >= self.max_cluster / 2 {
                        "A part of this ZIM file is larger than Folio reads.".into()
                    } else {
                        damaged("xz cluster")
                    });
                }
                out.buf
            }
            5 => {
                let dec = ruzstd::decoding::StreamingDecoder::new(&raw[1..])
                    .map_err(|_| damaged("zstd cluster"))?;
                let mut out = Vec::new();
                dec.take(self.max_cluster as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| damaged("zstd cluster"))?;
                if out.len() > self.max_cluster {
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

    /// The bytes of entry `idx` (redirects followed, at most [`MAX_REDIRECTS`]).
    pub fn content(&self, idx: u32) -> Result<Vec<u8>, String> {
        let (_, d) = self.resolve(idx)?;
        self.blob(&d)
    }

    /// The bytes a (resolved) entry points at.
    fn blob(&self, d: &Dirent) -> Result<Vec<u8>, String> {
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

    /// Follow redirects from `idx`: the final entry number and the dirent. A cycle, or more
    /// than [`MAX_REDIRECTS`] steps, is refused.
    pub fn resolve(&self, idx: u32) -> Result<(u32, Dirent), String> {
        let mut i = idx;
        let mut d = self.dirent(i)?;
        let mut seen = vec![i];
        for _ in 0..=MAX_REDIRECTS {
            match d.target {
                Target::Redirect(r) => {
                    if seen.contains(&r) {
                        return Err("That entry redirects in a circle.".into());
                    }
                    seen.push(r);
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
        let bytes = self.blob(&d)?;
        let html = String::from_utf8_lossy(&bytes);
        let (mut sections, heading, truncated) = html_sections(&html, &d.url);
        // Only links to articles this file has are kept.
        let mut known: HashMap<String, bool> = HashMap::new();
        for s in &mut sections {
            s.links.retain(|l| {
                *known.entry(l.path.clone()).or_insert_with(|| {
                    self.find(ns, &l.path)
                        .and_then(|i| self.resolve(i).ok())
                        .is_some_and(|(_, t)| self.mime(&t).is_some_and(|m| m.starts_with("text/html")))
                })
            });
        }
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
        META_KEYS
            .iter()
            .filter_map(|k| self.metadata(k).map(|v| (k.to_string(), v)))
            .collect()
    }
}

/// Check the file's own MD5 checksum (the last 16 bytes, over everything before them). Returns
/// the checksum as hex. Reads the whole file.
pub fn verify_checksum(path: &Path) -> Result<String, String> {
    Zim::open(path)?.checksum()
}

impl Zim {
    /// Check the file's own MD5 checksum through the open handle. Reads the whole file.
    pub fn checksum(&self) -> Result<String, String> {
        use md5::{Digest, Md5};
        let pos = self.header.checksum_pos;
        if pos == 0 || pos.checked_add(16) != Some(self.len) {
            return Err("This ZIM file has no checksum to check it against.".into());
        }
        let stored = self.read_at(pos, 16)?;
        let mut f = self.file.lock().map_err(|_| damaged("busy"))?;
        f.seek(SeekFrom::Start(0))
            .map_err(|_| "Folio could not read that file.".to_string())?;
        let mut r = BufReader::with_capacity(1 << 20, &mut *f).take(pos);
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
        Ok(hex_of(&got))
    }

    /// Lower the largest decompressed cluster read (tests of decompression bombs).
    #[doc(hidden)]
    pub fn set_cluster_limit(&mut self, bytes: usize) {
        self.max_cluster = bytes.min(MAX_CLUSTER);
    }
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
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

/// The paragraph being read: text with runs of white space already collapsed (so a link's
/// place is counted in the characters shown), and the links in it.
#[derive(Default)]
struct Para {
    text: String,
    chars: usize,
    links: Vec<(usize, usize, String)>,
    open: Option<(usize, String)>,
}

impl Para {
    fn push(&mut self, s: &str) {
        for c in s.chars() {
            if c.is_whitespace() {
                if self.chars > 0 && !self.text.ends_with(' ') {
                    self.text.push(' ');
                    self.chars += 1;
                }
            } else {
                self.text.push(c);
                self.chars += 1;
            }
        }
    }
    fn close_link(&mut self) {
        if let Some((start, path)) = self.open.take() {
            if self.chars > start && self.links.len() < MAX_LINKS {
                self.links.push((start, self.chars, path));
            }
        }
    }
}

/// An article's HTML as sections of plain paragraphs (headings h1–h6 start sections), with the
/// links in them to other entries of the same file (`base` is the article's own path, which
/// relative links are read against). Footnote markers ("[1]") and edit links are left out.
/// Returns the sections, the first heading (the title) and whether the text was cut.
pub fn html_sections(html: &str, base: &str) -> (Vec<ArticleSection>, Option<String>, bool) {
    let tokens = match crate::html::tokens(html) {
        Ok(t) => t,
        Err(_) => return (Vec::new(), None, true),
    };
    use crate::html::Token;
    let mut sections = vec![ArticleSection {
        heading: None,
        level: 0,
        paragraphs: Vec::new(),
        links: Vec::new(),
        images: Vec::new(),
    }];
    let mut pictures = 0usize;
    let mut cur = Para::default();
    let mut heading: Option<(u8, String)> = None;
    let mut title = None;
    let mut skip: Vec<String> = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    fn flush(cur: &mut Para, sections: &mut [ArticleSection], total: &mut usize) {
        cur.close_link();
        let t = cur.text.trim_end().to_string();
        let n = t.chars().count();
        if n > 0 {
            *total += n;
            if let Some(s) = sections.last_mut() {
                let paragraph = s.paragraphs.len() as u32;
                for (a, b, path) in cur.links.drain(..) {
                    let (a, b) = (a.min(n), b.min(n));
                    // A link's span without the spaces at its edges.
                    let words: Vec<char> = t.chars().skip(a).take(b - a).collect();
                    let lead = words.iter().take_while(|c| **c == ' ').count();
                    let trail = words.iter().rev().take_while(|c| **c == ' ').count();
                    if a + lead < b.saturating_sub(trail) {
                        s.links.push(ArticleLink {
                            paragraph,
                            start: (a + lead) as u32,
                            end: (b - trail) as u32,
                            path,
                        });
                    }
                }
                s.paragraphs.push(t);
            }
        }
        *cur = Para::default();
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
                // Pictures stored in the file, also inside tables (an infobox's picture), but
                // not in scripts, navigation or icons.
                if name == "img"
                    && !note
                    && pictures < MAX_PICTURES
                    && !skip.iter().any(|t| SKIP.contains(&t.as_str()))
                {
                    let attr = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
                    let small = |k: &str| {
                        attr(k)
                            .and_then(|v| v.trim().parse::<u32>().ok())
                            .is_some_and(|v| v < 40)
                    };
                    if let Some(path) = attr("src")
                        .filter(|_| !small("width") && !small("height"))
                        .and_then(|s| link_target(base, s))
                    {
                        if let Some(sec) = sections.last_mut() {
                            pictures += 1;
                            sec.images.push(ArticleImage {
                                path,
                                alt: attr("alt").unwrap_or("").trim().chars().take(300).collect(),
                                before_paragraph: sec.paragraphs.len() as u32,
                            });
                        }
                    }
                }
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
                } else if name == "a" && heading.is_none() {
                    cur.close_link();
                    let href = attrs.iter().find(|(k, _)| k == "href").map(|(_, v)| v.as_str());
                    if let Some(p) = href.and_then(|h| link_target(base, h)) {
                        cur.open = Some((cur.chars, p));
                    }
                }
            }
            Token::Close { name } => {
                if let Some(top) = skip.last() {
                    if top == name {
                        skip.pop();
                    }
                    continue;
                }
                if name == "a" {
                    cur.close_link();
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
                                links: Vec::new(),
                                images: Vec::new(),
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
                    cur.push(s);
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut sections, &mut total);
    sections.retain(|s| s.heading.is_some() || !s.paragraphs.is_empty() || !s.images.is_empty());
    (sections, title, truncated)
}

/// Where a link in an article points, as a path in the article namespace, read against the
/// article's own path `base`; `None` for links out of the file (`https:`, `//host`, `mailto:`),
/// links to a place in the same article, and anything malformed.
pub fn link_target(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    let href = href.split(['#', '?']).next().unwrap_or("");
    if href.is_empty() || href.starts_with('/') || href.len() > 2_000 {
        return None;
    }
    // A scheme ("https:", "mailto:", "javascript:") before any slash: out of the file.
    if let Some(colon) = href.find(':') {
        if !href[..colon].contains('/') {
            return None;
        }
    }
    let decoded = percent_decode(href)?;
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop(); // the article's own name
    let mut above = 0usize;
    for seg in decoded.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    above += 1;
                }
            }
            s => parts.push(s),
        }
    }
    // Old files link "../A/Name" from "A/…" pages; the namespace letter is not part of the path.
    if above > 0 && parts.len() > 1 && parts[0].len() == 1 && parts[0].chars().all(|c| c.is_ascii_uppercase())
    {
        parts.remove(0);
    }
    let path = parts.join("/");
    (!path.is_empty()).then_some(path)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ---- the index Folio builds from a file (in the child, on install) --------------------------

/// Most titles listed in Folio's index of one file.
pub const MAX_INDEX_TITLES: usize = 2_000_000;
/// Most articles whose words go into Folio's full-text index of one file.
pub const MAX_INDEX_TEXTS: usize = 40_000;
/// Characters of one article kept in the whole-article index (the rest of a very long
/// article is found by its opening and title only).
pub const MAX_FULLTEXT_ARTICLE_CHARS: usize = 200_000;
/// Most pictures listed in one article.
pub const MAX_PICTURES: usize = 60;
/// Characters of each article's text indexed (its opening sections).
pub const INDEX_TEXT_CHARS: usize = 3_000;
/// Most decompressed bytes read while indexing words (the rest of a very large file is listed
/// by title only).
pub const MAX_INDEX_READ: u64 = 2 * 1024 * 1024 * 1024;

/// An article title, and the article it opens when it is a redirect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexTitle {
    pub title: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// The opening words of one article, for Folio's own full-text index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexText {
    pub path: String,
    pub title: String,
    pub text: String,
    /// The article's place in the file's article list (cluster order): the same article has
    /// the same place in the opening-words index and in a later whole-article batch.
    #[serde(default)]
    pub seq: u64,
}

/// What the child read from a ZIM file for Folio's index: its identity, metadata, every article
/// title (redirects resolved, cycles left out) and the opening words of the articles, with
/// counts of what was left out and why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZimIndex {
    pub uuid: String,
    pub major: u16,
    pub minor: u16,
    pub entry_count: u32,
    pub namespace: String,
    /// The file's own MD5 checksum (hex), when it was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    pub metadata: BTreeMap<String, String>,
    pub titles: Vec<IndexTitle>,
    pub texts: Vec<IndexText>,
    /// Articles in the file (not counting redirects).
    pub articles: u64,
    pub redirects: u64,
    /// Redirects left out because they go round in a circle or nowhere.
    pub broken_redirects: u64,
    /// Articles whose text could not be read (a damaged or oversized part of the file).
    pub unreadable: u64,
    /// Titles beyond [`MAX_INDEX_TITLES`] were not listed.
    pub titles_cut: bool,
    /// Articles beyond the word-index budget were listed by title only.
    pub texts_cut: bool,
}

const META_KEYS: &[&str] = &[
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
];

impl Zim {
    /// Read everything Folio's own index needs, under the limits above. With `check`, the file's
    /// own checksum is verified first (on install).
    pub fn index(&self, check: bool) -> Result<ZimIndex, String> {
        let checksum = if check { Some(self.checksum()?) } else { None };
        let ns = self.article_namespace();
        let mut out = ZimIndex {
            uuid: hex_of(&self.header.uuid),
            major: self.header.major,
            minor: self.header.minor,
            entry_count: self.header.entry_count,
            namespace: ns.to_string(),
            checksum,
            metadata: META_KEYS
                .iter()
                .filter_map(|k| self.metadata(k).map(|v| (k.to_string(), v)))
                .collect(),
            ..Default::default()
        };
        // Articles with their place in the file, so each cluster is decompressed once.
        let mut blobs: Vec<(u32, u32, String, String)> = Vec::new();
        for i in 0..self.header.entry_count {
            let Ok(d) = self.dirent(i) else {
                out.unreadable += 1;
                continue;
            };
            if d.namespace != ns {
                continue;
            }
            match d.target {
                Target::Redirect(_) => {
                    out.redirects += 1;
                    match self.resolve(i) {
                        Ok((_, t))
                            if t.namespace == ns
                                && self.mime(&t).is_some_and(|m| m.starts_with("text/html")) =>
                        {
                            if out.titles.len() < MAX_INDEX_TITLES {
                                out.titles.push(IndexTitle {
                                    title: d.shown_title().to_string(),
                                    path: d.url.clone(),
                                    target: Some(t.url),
                                });
                            } else {
                                out.titles_cut = true;
                            }
                        }
                        _ => out.broken_redirects += 1,
                    }
                }
                Target::Blob { cluster, blob }
                    if self.mime(&d).is_some_and(|m| m.starts_with("text/html")) =>
                {
                    out.articles += 1;
                    if out.titles.len() < MAX_INDEX_TITLES {
                        out.titles.push(IndexTitle {
                            title: d.shown_title().to_string(),
                            path: d.url.clone(),
                            target: None,
                        });
                        blobs.push((cluster, blob, d.url.clone(), d.shown_title().to_string()));
                    } else {
                        out.titles_cut = true;
                    }
                }
                _ => {}
            }
        }
        blobs.sort();
        let mut read = 0u64;
        let mut last_cluster = None;
        for (seq, (cluster, blob, path, title)) in blobs.into_iter().enumerate() {
            if out.texts.len() >= MAX_INDEX_TEXTS || read > MAX_INDEX_READ {
                out.texts_cut = true;
                break;
            }
            let c = match self.cluster(cluster) {
                Ok(c) => c,
                Err(_) => {
                    out.unreadable += 1;
                    continue;
                }
            };
            if last_cluster != Some(cluster) {
                read += c.data.len() as u64;
                last_cluster = Some(cluster);
            }
            let b = blob as usize;
            if b + 1 >= c.offsets.len() {
                out.unreadable += 1;
                continue;
            }
            let bytes = &c.data[c.offsets[b] as usize..c.offsets[b + 1] as usize];
            let html = String::from_utf8_lossy(bytes);
            let (sections, _, _) = html_sections(&html, &path);
            let mut text = String::new();
            'fill: for s in &sections {
                for p in s.heading.iter().chain(s.paragraphs.iter()) {
                    if text.chars().count() >= INDEX_TEXT_CHARS {
                        break 'fill;
                    }
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(p);
                }
            }
            let text: String = text.chars().take(INDEX_TEXT_CHARS).collect();
            out.texts.push(IndexText {
                path,
                title,
                text,
                seq: seq as u64,
            });
        }
        Ok(out)
    }

    /// Every article's place in the file (cluster, blob), path and title, in cluster order:
    /// the order the index and the whole-article batches both use.
    fn article_blobs(&self) -> Vec<(u32, u32, String, String)> {
        let ns = self.article_namespace();
        let mut blobs = Vec::new();
        for i in 0..self.header.entry_count {
            let Ok(d) = self.dirent(i) else { continue };
            if d.namespace != ns || blobs.len() >= MAX_INDEX_TITLES {
                continue;
            }
            if let Target::Blob { cluster, blob } = d.target {
                if self.mime(&d).is_some_and(|m| m.starts_with("text/html")) {
                    blobs.push((cluster, blob, d.url.clone(), d.shown_title().to_string()));
                }
            }
        }
        blobs.sort();
        blobs
    }

    /// Whole articles' text for Folio's full-text index, from place `from` on, until about
    /// `budget` characters were read (ADR-0063). Each article is cut at
    /// [`MAX_FULLTEXT_ARTICLE_CHARS`]. `next` is where the following batch starts (None at the
    /// end).
    pub fn texts_from(&self, from: u64, budget: usize) -> Result<ZimTexts, String> {
        let blobs = self.article_blobs();
        let mut out = ZimTexts {
            uuid: hex_of(&self.header.uuid),
            total: blobs.len() as u64,
            ..Default::default()
        };
        let mut chars = 0usize;
        let mut k = from as usize;
        while k < blobs.len() {
            let (cluster, blob, path, title) = &blobs[k];
            k += 1;
            let Ok(c) = self.cluster(*cluster) else {
                out.unreadable += 1;
                continue;
            };
            let b = *blob as usize;
            if b + 1 >= c.offsets.len() {
                out.unreadable += 1;
                continue;
            }
            let bytes = &c.data[c.offsets[b] as usize..c.offsets[b + 1] as usize];
            let html = String::from_utf8_lossy(bytes);
            let (sections, _, _) = html_sections(&html, path);
            let mut text = String::new();
            let mut n = 0usize;
            'fill: for s in &sections {
                for p in s.heading.iter().chain(s.paragraphs.iter()) {
                    let len = p.chars().count();
                    if n + len > MAX_FULLTEXT_ARTICLE_CHARS {
                        out.cut += 1;
                        break 'fill;
                    }
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(p);
                    n += len + 1;
                }
            }
            chars += n;
            out.texts.push(IndexText {
                path: path.clone(),
                title: title.clone(),
                text,
                seq: (k - 1) as u64,
            });
            if chars >= budget {
                break;
            }
        }
        out.chars = chars as u64;
        out.next = (k < blobs.len()).then_some(k as u64);
        Ok(out)
    }

    /// A picture stored in the file, decoded here and drawn again as PNG no larger than
    /// `max_px` a side. `path` is as an article's `<img src>` resolves ([`link_target`]): it is
    /// looked for in the article namespace and in the old picture namespaces (`I`, `-`).
    pub fn picture(&self, path: &str, max_px: u32) -> Result<(Vec<u8>, u32, u32), String> {
        let ns = self.article_namespace();
        let idx = [ns, 'I', '-']
            .into_iter()
            .find_map(|n| self.find(n, path))
            .ok_or_else(|| "That picture is not in this file.".to_string())?;
        let (_, d) = self.resolve(idx)?;
        let mime = self.mime(&d).unwrap_or("").to_string();
        let media = match mime.as_str() {
            "image/png" | "image/jpeg" | "image/webp" => mime.clone(),
            "image/jpg" => "image/jpeg".to_string(),
            other => {
                return Err(format!(
                    "Folio cannot show this kind of picture ({}) yet.",
                    if other.is_empty() { "unknown" } else { other }
                ))
            }
        };
        let bytes = self.blob(&d)?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err("That picture is larger than Folio shows.".into());
        }
        let img = crate::decode_image(&media, &bytes)?;
        let img = if img.width().max(img.height()) > max_px {
            img.thumbnail(max_px, max_px)
        } else {
            img
        };
        crate::png_of(&img)
    }

    /// One article for the Reference panel, with the file's identity (so the parent can tell
    /// a swapped file).
    pub fn article_answer(&self, path: &str) -> Result<ZimArticle, String> {
        let a = self.read_article(path)?;
        Ok(ZimArticle {
            uuid: hex_of(&self.header.uuid),
            title: a.title,
            path: a.path,
            sections: a.sections,
            truncated: a.truncated,
            redirected_from: a.redirected_from,
            revision: a.revision,
        })
    }
}

/// An article as the child sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZimArticle {
    pub uuid: String,
    pub title: String,
    pub path: String,
    pub sections: Vec<ArticleSection>,
    pub truncated: bool,
    pub redirected_from: Option<String>,
    pub revision: u32,
}

/// One batch of whole articles for the full-text index (`mode: "zim_texts"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZimTexts {
    pub uuid: String,
    pub texts: Vec<IndexText>,
    /// Where the next batch starts; None when every article was read.
    pub next: Option<u64>,
    /// Articles in the file.
    pub total: u64,
    /// Characters in this batch.
    pub chars: u64,
    /// Articles in this batch cut at [`MAX_FULLTEXT_ARTICLE_CHARS`].
    pub cut: u64,
    pub unreadable: u64,
}

// ---- small ZIM files for tests --------------------------------------------------------------

/// Writes small ZIM files for Folio's tests (both namespace schemes; plain, xz and zstd
/// clusters; redirects; a title listing; the MD5 checksum). Not used by the app.
#[doc(hidden)]
pub mod fixture {
    use md5::{Digest, Md5};
    use std::path::Path;

    pub struct E {
        pub ns: char,
        pub url: String,
        pub title: String,
        /// Index into the MIME list (`text/html`, `text/plain`, `image/png`), or None for a
        /// redirect.
        pub mime: Option<u16>,
        pub redirect: Option<(char, String)>,
        pub content: Vec<u8>,
    }

    pub fn e(ns: char, url: &str, title: &str, mime: u16, content: &str) -> E {
        E {
            ns,
            url: url.into(),
            title: title.into(),
            mime: Some(mime),
            redirect: None,
            content: content.as_bytes().to_vec(),
        }
    }

    pub fn redirect(ns: char, url: &str, title: &str, to: (char, &str)) -> E {
        E {
            ns,
            url: url.into(),
            title: title.into(),
            mime: None,
            redirect: Some((to.0, to.1.into())),
            content: Vec::new(),
        }
    }

    /// A cluster of `blobs`: 1 plain, 4 xz, 5 zstd.
    pub fn cluster(blobs: &[Vec<u8>], compression: u8) -> Vec<u8> {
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
            4 => {
                let mut input = std::io::BufReader::new(body.as_slice());
                let _ = lzma_rs::xz_compress(&mut input, &mut out);
            }
            5 => out.extend(ruzstd::encoding::compress_to_vec(
                body.as_slice(),
                ruzstd::encoding::CompressionLevel::Fastest,
            )),
            _ => out.extend_from_slice(&body),
        }
        out
    }

    /// Write a ZIM file: header, MIME list, URL and title pointers, directory entries, clusters
    /// (content split over two; the first compressed with `compression`, unless
    /// `first_cluster` replaces it), cluster pointers and the MD5 checksum.
    pub fn write(path: &Path, mut entries: Vec<E>, compression: u8, minor: u16, listing: bool) {
        write_with(path, &mut entries, compression, minor, listing, None);
    }

    pub fn write_with(
        path: &Path,
        entries: &mut Vec<E>,
        compression: u8,
        minor: u16,
        listing: bool,
        first_cluster: Option<Vec<u8>>,
    ) {
        let mimes = ["text/html", "text/plain", "image/png"];
        entries.sort_by(|a, b| (a.ns, a.url.as_bytes()).cmp(&(b.ns, b.url.as_bytes())));
        if listing {
            let front_ns = if minor >= 1 { 'C' } else { 'A' };
            let mut front: Vec<(String, u32)> = entries
                .iter()
                .enumerate()
                .filter(|(_, x)| x.ns == front_ns && x.mime == Some(0))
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
                .unwrap_or(u32::MAX as usize) as u32
        };
        let content: Vec<usize> = (0..n).filter(|&i| entries[i].mime.is_some()).collect();
        let half = content.len().div_ceil(2);
        let mut place = vec![(0u32, 0u32); n];
        let mut clusters_blobs: Vec<Vec<Vec<u8>>> = vec![Vec::new(), Vec::new()];
        for (k, &i) in content.iter().enumerate() {
            let c = usize::from(k >= half);
            place[i] = (c as u32, clusters_blobs[c].len() as u32);
            clusters_blobs[c].push(entries[i].content.clone());
        }
        let mut clusters: Vec<Vec<u8>> = clusters_blobs
            .iter()
            .enumerate()
            .map(|(i, b)| cluster(b, if i == 0 { compression } else { 1 }))
            .collect();
        if let Some(c) = first_cluster {
            clusters[0] = c;
        }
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
        f.extend_from_slice(&super::MAGIC.to_le_bytes());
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
        let sum = Md5::digest(&f);
        f.extend_from_slice(&sum);
        let _ = std::fs::write(path, f);
    }
}
