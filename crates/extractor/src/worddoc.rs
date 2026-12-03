//! Word 97-2003 documents (`.doc`), read only in the limited extractor child (ADR-0064).
//!
//! The file is an OLE compound file; the `cfb` crate (MIT) reads its streams. Word's own
//! binary format is read here, by the published specification ([MS-DOC]): the File Information
//! Block in the `WordDocument` stream says where the piece table is (`Clx`, in the `0Table` or
//! `1Table` stream) and how long the main text is (`ccpText`); each piece names where its
//! characters are and whether they are 8-bit (Windows-1252) or UTF-16. Only the main document's
//! text is read (not headers, footnotes or comments); field codes are left out and their
//! shown results kept. Title, author and other properties come from the `SummaryInformation`
//! property set.
//!
//! Nothing in the file is ever run: macros (`Macros`, `_VBA_PROJECT_CUR`) are not read, only
//! noticed. Encrypted and Word 6/95 files are refused with a reason. Every length read from the
//! file is checked against the stream it points into, and the text is capped.

use std::io::{Cursor, Read};

/// Most characters of text read from one document.
pub const MAX_CHARS: usize = 20_000_000;
/// Most pieces in a piece table.
const MAX_PIECES: usize = 1_000_000;
/// Largest stream read.
const MAX_STREAM: u64 = 256 * 1024 * 1024;

/// What was read from a Word 97-2003 document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WordDoc {
    pub text: String,
    /// Document properties: `title`, `subject`, `author`, `keywords`, `comments`,
    /// `last_author`, `created`, `saved` (dates as `YYYY-MM-DD`), `company`.
    pub info: Vec<(String, String)>,
    pub notes: Vec<String>,
}

fn damaged(what: &str) -> String {
    format!("This Word document could not be read: {what}. It may be damaged.")
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn read_stream(cf: &mut cfb::CompoundFile<Cursor<&[u8]>>, path: &str) -> Result<Option<Vec<u8>>, String> {
    if !cf.is_stream(path) {
        return Ok(None);
    }
    let len = cf.entry(path).map(|e| e.len()).unwrap_or(0);
    if len > MAX_STREAM {
        return Err("This Word document is larger than Folio reads.".into());
    }
    let mut s = cf
        .open_stream(path)
        .map_err(|_| damaged("a part of it is missing"))?;
    let mut out = Vec::with_capacity(len as usize);
    s.by_ref()
        .take(MAX_STREAM)
        .read_to_end(&mut out)
        .map_err(|_| damaged("a part of it could not be read"))?;
    Ok(Some(out))
}

/// Windows-1252 for the bytes that differ from Latin-1 (0x80-0x9F).
fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0xFFFD, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0xFFFD, 0x017D, 0xFFFD, 0xFFFD, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
        0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0xFFFD, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) {
        char::from_u32(u32::from(HIGH[(b - 0x80) as usize])).unwrap_or('\u{FFFD}')
    } else {
        char::from(b)
    }
}

/// Turn Word's special characters into plain text: paragraph and line ends become new lines,
/// table cells tabs; field codes (between 0x13 and 0x14) are dropped and their results (between
/// 0x14 and 0x15) kept; object anchors and soft hyphens are dropped.
fn plain(raw: &[char]) -> String {
    let mut out = String::with_capacity(raw.len());
    // Field nesting: for each open field, whether we are still in its code part.
    let mut fields: Vec<bool> = Vec::new();
    for &c in raw {
        match c {
            '\u{13}' => {
                if fields.len() < 64 {
                    fields.push(true);
                }
                continue;
            }
            '\u{14}' => {
                if let Some(f) = fields.last_mut() {
                    *f = false;
                }
                continue;
            }
            '\u{15}' => {
                fields.pop();
                continue;
            }
            _ => {}
        }
        if fields.iter().any(|in_code| *in_code) {
            continue;
        }
        match c {
            '\r' | '\u{0B}' | '\u{0C}' => out.push('\n'),
            '\u{07}' => out.push('\t'),
            '\u{1E}' => out.push('-'),
            '\u{1F}' | '\u{01}' | '\u{02}' | '\u{03}' | '\u{04}' | '\u{05}' | '\u{08}' => {}
            '\t' | '\n' => out.push(c),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    // Table rows end with a cell mark too: a tab at a line's end is dropped.
    let mut tidy = String::with_capacity(out.len());
    for (k, l) in out.split('\n').enumerate() {
        if k > 0 {
            tidy.push('\n');
        }
        tidy.push_str(l.trim_end_matches('\t'));
    }
    tidy
}

/// Read a `.doc` file's main text and document properties.
pub fn parse(bytes: &[u8]) -> Result<WordDoc, String> {
    let mut cf = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| {
        "This file is not a Word 97-2003 document (its container could not be read).".to_string()
    })?;
    let mut notes: Vec<String> = Vec::new();
    if cf.exists("/Macros") || cf.exists("/_VBA_PROJECT_CUR") {
        notes.push("This document contains macros. Folio never runs them; only its text was read.".into());
    }
    let word = read_stream(&mut cf, "/WordDocument")?
        .ok_or_else(|| "This file is not a Word document (it has no WordDocument part).".to_string())?;
    let ident = u16_at(&word, 0).ok_or_else(|| damaged("it is too short"))?;
    if ident != 0xA5EC {
        return Err("This file is not a Word 97-2003 document.".into());
    }
    let nfib = u16_at(&word, 2).ok_or_else(|| damaged("it is too short"))?;
    if nfib < 0x00C0 {
        return Err("This document was saved by Word 95 or older, which Folio cannot read. Save it as .docx and import that.".into());
    }
    let flags = u16_at(&word, 0x0A).ok_or_else(|| damaged("it is too short"))?;
    if flags & 0x0100 != 0 {
        return Err("This Word document is password-protected. Open it in Word, remove the password, and import it again.".into());
    }
    let table_name = if flags & 0x0200 != 0 { "/1Table" } else { "/0Table" };
    // The FIB's variable parts: FibRgW97 (csw u16s), FibRgLw97 (cslw u32s), FibRgFcLcb.
    let csw = u16_at(&word, 32).ok_or_else(|| damaged("its header is cut short"))? as usize;
    let lw_at = 34 + csw * 2;
    let cslw = u16_at(&word, lw_at).ok_or_else(|| damaged("its header is cut short"))? as usize;
    let lw = lw_at + 2;
    if cslw < 4 {
        return Err(damaged("its header is cut short"));
    }
    let ccp_text = u32_at(&word, lw + 3 * 4).ok_or_else(|| damaged("its header is cut short"))? as usize;
    let fclcb_at = lw + cslw * 4;
    let cb_fclcb = u16_at(&word, fclcb_at).ok_or_else(|| damaged("its header is cut short"))? as usize;
    if cb_fclcb <= 33 {
        return Err(damaged("its header has no piece table"));
    }
    let pair = |i: usize| -> Option<(u32, u32)> {
        let at = fclcb_at + 2 + i * 8;
        Some((u32_at(&word, at)?, u32_at(&word, at + 4)?))
    };
    let (fc_clx, lcb_clx) = pair(33).ok_or_else(|| damaged("its header is cut short"))?;
    let table = read_stream(&mut cf, table_name)?.ok_or_else(|| damaged("its table part is missing"))?;
    let clx = table
        .get(fc_clx as usize..(fc_clx as usize).saturating_add(lcb_clx as usize))
        .ok_or_else(|| damaged("its piece table points outside the file"))?;
    // Skip the Prc entries (formatting), find the Pcdt (the piece table).
    let mut i = 0;
    let plc = loop {
        match clx.get(i) {
            Some(1) => {
                let cb = u16_at(clx, i + 1).ok_or_else(|| damaged("its piece table is cut short"))? as usize;
                i += 3 + cb;
            }
            Some(2) => {
                let lcb = u32_at(clx, i + 1).ok_or_else(|| damaged("its piece table is cut short"))? as usize;
                break clx
                    .get(i + 5..(i + 5).saturating_add(lcb))
                    .ok_or_else(|| damaged("its piece table is cut short"))?;
            }
            _ => return Err(damaged("its piece table is not where it should be")),
        }
    };
    if plc.len() < 4 || !(plc.len() - 4).is_multiple_of(12) {
        return Err(damaged("its piece table has the wrong size"));
    }
    let n = (plc.len() - 4) / 12;
    if n > MAX_PIECES {
        return Err(damaged("its piece table is too large"));
    }
    let cp = |k: usize| u32_at(plc, k * 4).unwrap_or(0) as usize;
    let mut raw: Vec<char> = Vec::new();
    let want = ccp_text.min(MAX_CHARS);
    for k in 0..n {
        let (start, end) = (cp(k), cp(k + 1));
        if end <= start || start >= want {
            continue;
        }
        let end = end.min(want);
        let len = end - start;
        let pcd = (n + 1) * 4 + k * 8;
        let fc = u32_at(plc, pcd + 2).ok_or_else(|| damaged("a piece is cut short"))?;
        let compressed = fc & 0x4000_0000 != 0;
        let fc = (fc & 0x3FFF_FFFF) as usize;
        if compressed {
            let at = fc / 2;
            let b = word
                .get(at..at.saturating_add(len))
                .ok_or_else(|| damaged("a piece of its text is outside the file"))?;
            raw.extend(b.iter().map(|&c| cp1252(c)));
        } else {
            let b = word
                .get(fc..fc.saturating_add(len * 2))
                .ok_or_else(|| damaged("a piece of its text is outside the file"))?;
            let units: Vec<u16> = b.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            raw.extend(char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')));
        }
        if raw.len() >= MAX_CHARS {
            raw.truncate(MAX_CHARS);
            notes.push("Only the beginning of this very long document was read.".into());
            break;
        }
    }
    if ccp_text > MAX_CHARS && !notes.iter().any(|n| n.starts_with("Only the beginning")) {
        notes.push("Only the beginning of this very long document was read.".into());
    }
    let text = plain(&raw);
    let mut info = Vec::new();
    if let Ok(Some(s)) = read_stream(&mut cf, "/\u{5}SummaryInformation") {
        summary(&s, &mut info);
    }
    if let Ok(Some(s)) = read_stream(&mut cf, "/\u{5}DocumentSummaryInformation") {
        let mut more = Vec::new();
        doc_summary(&s, &mut more);
        info.extend(more);
    }
    Ok(WordDoc { text, info, notes })
}

/// A property set's first section: (property id, value) for the text and date properties.
fn section(b: &[u8]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let Some(sections) = u32_at(b, 24) else {
        return out;
    };
    if sections == 0 {
        return out;
    }
    let Some(at) = u32_at(b, 44).map(|v| v as usize) else {
        return out;
    };
    let Some(count) = u32_at(b, at + 4).map(|v| v as usize) else {
        return out;
    };
    // Code page (property 1): 1200 is UTF-16; 65001 UTF-8; anything else read as Windows-1252.
    let mut codepage = 1252u32;
    for k in 0..count.min(256) {
        let (Some(id), Some(off)) = (u32_at(b, at + 8 + k * 8), u32_at(b, at + 12 + k * 8)) else {
            break;
        };
        if id == 1 {
            if let Some(v) = u16_at(b, at + off as usize + 4) {
                codepage = u32::from(v);
            }
        }
    }
    for k in 0..count.min(256) {
        let (Some(id), Some(off)) = (u32_at(b, at + 8 + k * 8), u32_at(b, at + 12 + k * 8)) else {
            break;
        };
        let p = at + off as usize;
        let Some(ty) = u32_at(b, p) else { continue };
        let value = match ty & 0xFFFF {
            // VT_LPSTR
            30 => {
                let Some(len) = u32_at(b, p + 4).map(|l| l as usize) else {
                    continue;
                };
                let Some(raw) = b.get(p + 8..(p + 8).saturating_add(len.min(65_536))) else {
                    continue;
                };
                let raw: &[u8] = raw.split(|c| *c == 0).next().unwrap_or(&[]);
                match codepage {
                    65001 => String::from_utf8_lossy(raw).into_owned(),
                    1200 => {
                        let u: Vec<u16> = raw
                            .chunks(2)
                            .filter(|p| p.len() == 2)
                            .map(|p| u16::from_le_bytes([p[0], p[1]]))
                            .collect();
                        String::from_utf16_lossy(&u)
                    }
                    _ => raw.iter().map(|&c| cp1252(c)).collect(),
                }
            }
            // VT_LPWSTR
            31 => {
                let Some(len) = u32_at(b, p + 4).map(|l| l as usize) else {
                    continue;
                };
                let Some(raw) = b.get(p + 8..(p + 8).saturating_add(len.min(32_768) * 2)) else {
                    continue;
                };
                let u: Vec<u16> = raw
                    .chunks(2)
                    .filter(|p| p.len() == 2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .take_while(|c| *c != 0)
                    .collect();
                String::from_utf16_lossy(&u)
            }
            // VT_FILETIME: 100 ns since 1601-01-01.
            64 => {
                let (Some(lo), Some(hi)) = (u32_at(b, p + 4), u32_at(b, p + 8)) else {
                    continue;
                };
                let t = (u64::from(hi) << 32) | u64::from(lo);
                match filetime_date(t) {
                    Some(d) => d,
                    None => continue,
                }
            }
            _ => continue,
        };
        let value = value.trim().to_string();
        if !value.is_empty() {
            out.push((id, value));
        }
    }
    out
}

/// A FILETIME as `YYYY-MM-DD` (None for zero, durations and dates before 1980).
fn filetime_date(t: u64) -> Option<String> {
    const TO_UNIX: u64 = 11_644_473_600;
    let secs = (t / 10_000_000).checked_sub(TO_UNIX)?;
    let days = (secs / 86_400) as i64;
    if days < 3_652 {
        return None;
    }
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn summary(b: &[u8], info: &mut Vec<(String, String)>) {
    for (id, v) in section(b) {
        let k = match id {
            2 => "title",
            3 => "subject",
            4 => "author",
            5 => "keywords",
            6 => "comments",
            8 => "last_author",
            12 => "created",
            13 => "saved",
            _ => continue,
        };
        info.push((k.into(), v));
    }
}

fn doc_summary(b: &[u8], info: &mut Vec<(String, String)>) {
    for (id, v) in section(b) {
        if id == 15 {
            info.push(("company".into(), v));
        }
    }
}

/// Writes small Word 97-2003 files for Folio's tests: the main text in one or more pieces
/// (8-bit or UTF-16), and optional title and author. Not used by the app.
#[doc(hidden)]
pub fn sample(pieces: &[(&str, bool)], title: Option<&str>, author: Option<&str>) -> Vec<u8> {
    use std::io::Write;
    // WordDocument: a 1,024-byte FIB area, then the pieces' bytes.
    let csw = 14usize;
    let cslw = 22usize;
    let cb_fclcb = 93usize;
    let mut word = vec![0u8; 1024];
    word[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    word[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    word[0x0A..0x0C].copy_from_slice(&0x0200u16.to_le_bytes()); // 1Table
    word[32..34].copy_from_slice(&(csw as u16).to_le_bytes());
    let lw_at = 34 + csw * 2;
    word[lw_at..lw_at + 2].copy_from_slice(&(cslw as u16).to_le_bytes());
    let lw = lw_at + 2;
    let fclcb_at = lw + cslw * 4;
    word[fclcb_at..fclcb_at + 2].copy_from_slice(&(cb_fclcb as u16).to_le_bytes());
    let mut cps = vec![0u32];
    let mut pcds = Vec::new();
    let mut total = 0u32;
    for (text, unicode) in pieces {
        let fc = word.len() as u32;
        let n = text.encode_utf16().count() as u32;
        if *unicode {
            for u in text.encode_utf16() {
                word.extend_from_slice(&u.to_le_bytes());
            }
            pcds.push(fc);
        } else {
            word.extend(
                text.chars()
                    .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }),
            );
            pcds.push((fc * 2) | 0x4000_0000);
        }
        total += n;
        cps.push(total);
    }
    word[lw + 12..lw + 16].copy_from_slice(&total.to_le_bytes());
    let mut plc = Vec::new();
    for c in &cps {
        plc.extend_from_slice(&c.to_le_bytes());
    }
    for fc in &pcds {
        plc.extend_from_slice(&[0, 0]);
        plc.extend_from_slice(&fc.to_le_bytes());
        plc.extend_from_slice(&[0, 0]);
    }
    let mut table = vec![0u8; 16];
    let fc_clx = table.len() as u32;
    // One empty Prc, then the Pcdt.
    table.extend_from_slice(&[1, 0, 0]);
    table.push(2);
    table.extend_from_slice(&(plc.len() as u32).to_le_bytes());
    table.extend_from_slice(&plc);
    let lcb_clx = table.len() as u32 - fc_clx;
    let at = fclcb_at + 2 + 33 * 8;
    word[at..at + 4].copy_from_slice(&fc_clx.to_le_bytes());
    word[at + 4..at + 8].copy_from_slice(&lcb_clx.to_le_bytes());

    // SummaryInformation with VT_LPSTR title (2) and author (4), code page 1252.
    let mut props: Vec<(u32, Vec<u8>)> = vec![(1, {
        let mut v = 2u32.to_le_bytes().to_vec();
        v.extend_from_slice(&1252u16.to_le_bytes());
        v.extend_from_slice(&[0, 0]);
        v
    })];
    for (id, s) in [(2u32, title), (4u32, author)] {
        if let Some(s) = s {
            let mut v = 30u32.to_le_bytes().to_vec();
            let mut b: Vec<u8> = s
                .chars()
                .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' })
                .collect();
            b.push(0);
            while !b.len().is_multiple_of(4) {
                b.push(0);
            }
            v.extend_from_slice(&(b.len() as u32).to_le_bytes());
            v.extend_from_slice(&b);
            props.push((id, v));
        }
    }
    let mut sec = Vec::new();
    let head = 8 + props.len() * 8;
    let mut off = head;
    let mut idx = Vec::new();
    let mut body = Vec::new();
    for (id, v) in &props {
        idx.push((*id, off as u32));
        off += v.len();
        body.extend_from_slice(v);
    }
    sec.extend_from_slice(&(off as u32).to_le_bytes());
    sec.extend_from_slice(&(props.len() as u32).to_le_bytes());
    for (id, o) in idx {
        sec.extend_from_slice(&id.to_le_bytes());
        sec.extend_from_slice(&o.to_le_bytes());
    }
    sec.extend_from_slice(&body);
    let mut si = Vec::new();
    si.extend_from_slice(&0xFFFEu16.to_le_bytes());
    si.extend_from_slice(&0u16.to_le_bytes());
    si.extend_from_slice(&0u32.to_le_bytes());
    si.extend_from_slice(&[0u8; 16]);
    si.extend_from_slice(&1u32.to_le_bytes());
    si.extend_from_slice(&[0u8; 16]); // FMTID (not checked here)
    si.extend_from_slice(&48u32.to_le_bytes());
    si.extend_from_slice(&sec);

    let mut cf = cfb::CompoundFile::create(Cursor::new(Vec::new())).expect("cfb");
    cf.create_stream("/WordDocument")
        .expect("stream")
        .write_all(&word)
        .expect("write");
    cf.create_stream("/1Table")
        .expect("stream")
        .write_all(&table)
        .expect("write");
    cf.create_stream("/\u{5}SummaryInformation")
        .expect("stream")
        .write_all(&si)
        .expect("write");
    cf.flush().expect("flush");
    cf.into_inner().into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_eight_bit_and_unicode_pieces_paragraphs_fields_and_properties() {
        let doc = sample(
            &[
                (
                    "Coastal erosion\rA field \u{13} HYPERLINK \"x\" \u{14}report\u{15} on caf\u{e9}s.\r",
                    false,
                ),
                (
                    "Bølger og «kyst» \u{2014} naïve\u{0B}second line\rCell\u{7}Cell\u{7}\u{7}\r",
                    true,
                ),
            ],
            Some("Erosion report"),
            Some("Ana Núñez"),
        );
        let d = parse(&doc).expect("parse");
        assert_eq!(
            d.text,
            "Coastal erosion\nA field report on cafés.\nBølger og «kyst» \u{2014} naïve\nsecond line\nCell\tCell\n"
        );
        assert!(d.info.contains(&("title".into(), "Erosion report".into())));
        assert!(d.info.contains(&("author".into(), "Ana Núñez".into())));
        assert!(d.notes.is_empty());
    }

    #[test]
    fn refuses_what_it_cannot_read_with_a_reason() {
        assert!(parse(b"not a compound file at all").is_err());
        let mut doc = sample(&[("text", false)], None, None);
        // Not a Word file inside: a compound file whose WordDocument has the wrong signature.
        let at = doc
            .windows(4)
            .position(|w| w == [0xEC, 0xA5, 0xC1, 0x00])
            .expect("fib");
        doc[at] = 0;
        assert!(parse(&doc).expect_err("ident").contains("not a Word 97-2003"));
        doc[at] = 0xEC;
        // Encrypted.
        doc[at + 0x0B] |= 0x01;
        assert!(parse(&doc).expect_err("enc").contains("password"));
    }

    #[test]
    fn dates_from_filetime() {
        // 2021-03-07 00:00:00 UTC.
        let t = (1_615_075_200u64 + 11_644_473_600) * 10_000_000;
        assert_eq!(filetime_date(t).as_deref(), Some("2021-03-07"));
        assert_eq!(filetime_date(0), None);
    }

    /// Random damage never panics, never reads outside the file and never hangs: every
    /// answer is text or a reason.
    #[test]
    fn fuzzed_files_never_panic() {
        let base = sample(
            &[
                ("Some text in a piece.\rAnd more.\r", false),
                ("Unicode piece ✓\r", true),
            ],
            Some("T"),
            Some("A"),
        );
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut read = 0;
        for _ in 0..3_000 {
            let mut d = base.clone();
            for _ in 0..(next() % 12 + 1) {
                let i = (next() as usize) % d.len();
                d[i] = next() as u8;
            }
            if next() % 7 == 0 {
                let cut = (next() as usize) % d.len();
                d.truncate(cut);
            }
            if let Ok(w) = parse(&d) {
                assert!(w.text.chars().count() <= MAX_CHARS);
                read += 1;
            }
        }
        assert!(read > 0, "some damage leaves the text readable");
    }
}
