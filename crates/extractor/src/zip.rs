//! Reading named parts out of a ZIP container (Word, PowerPoint, Excel, EPUB) under limits.
//!
//! Only the central directory is trusted for where parts are, and each part is inflated with a
//! hard ceiling on its size and on the total inflated for one file, so a ZIP bomb stops at the
//! limit instead of filling memory. ZIP64, encryption and compression methods other than
//! stored and deflate are refused. Nothing is ever written to disk.

/// Most entries listed from one container.
pub const MAX_ENTRIES: usize = 20_000;
/// Largest single part inflated.
pub const MAX_PART_BYTES: usize = 32 * 1024 * 1024;
/// Most bytes inflated from one container in total.
pub const MAX_TOTAL_BYTES: usize = 192 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    method: u16,
    flags: u16,
    compressed: usize,
    uncompressed: usize,
    offset: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    pub entries: Vec<Entry>,
    spent: std::cell::Cell<usize>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

const BAD: &str = "This file's ZIP container could not be read. It may be damaged.";

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 22 || &bytes[..4] != b"PK\x03\x04" {
            return Err("This file is not a ZIP container.".into());
        }
        // End of central directory: in the last 64 KiB + 22 bytes.
        let from = bytes.len().saturating_sub(65_557);
        let eocd = (from..=bytes.len() - 22)
            .rev()
            .find(|&i| &bytes[i..i + 4] == b"PK\x05\x06")
            .ok_or(BAD)?;
        let count = u16_at(bytes, eocd + 10).ok_or(BAD)? as usize;
        let cd_size = u32_at(bytes, eocd + 12).ok_or(BAD)? as usize;
        let cd_off = u32_at(bytes, eocd + 16).ok_or(BAD)? as usize;
        if count == 0xFFFF || cd_off == 0xFFFF_FFFF {
            return Err("This file uses ZIP64, which Folio does not read.".into());
        }
        if count > MAX_ENTRIES {
            return Err("This file holds more parts than Folio reads.".into());
        }
        if cd_off.checked_add(cd_size).is_none_or(|e| e > bytes.len()) {
            return Err(BAD.into());
        }
        let mut entries = Vec::with_capacity(count);
        let mut p = cd_off;
        for _ in 0..count {
            if u32_at(bytes, p) != Some(0x0201_4b50) {
                return Err(BAD.into());
            }
            let flags = u16_at(bytes, p + 8).ok_or(BAD)?;
            let method = u16_at(bytes, p + 10).ok_or(BAD)?;
            let compressed = u32_at(bytes, p + 20).ok_or(BAD)? as usize;
            let uncompressed = u32_at(bytes, p + 24).ok_or(BAD)? as usize;
            let n = u16_at(bytes, p + 28).ok_or(BAD)? as usize;
            let x = u16_at(bytes, p + 30).ok_or(BAD)? as usize;
            let c = u16_at(bytes, p + 32).ok_or(BAD)? as usize;
            let offset = u32_at(bytes, p + 42).ok_or(BAD)? as usize;
            let name_bytes = bytes.get(p + 46..p + 46 + n).ok_or(BAD)?;
            let name = String::from_utf8_lossy(name_bytes).into_owned();
            entries.push(Entry {
                name,
                method,
                flags,
                compressed,
                uncompressed,
                offset,
            });
            p += 46 + n + x + c;
        }
        Ok(Self {
            bytes,
            entries,
            spent: std::cell::Cell::new(0),
        })
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.name == name)
    }

    /// The bytes of one part, inflated under the limits; `None` when there is no such part.
    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(e) = self.entries.iter().find(|e| e.name == name) else {
            return Ok(None);
        };
        if e.flags & 1 != 0 {
            return Err("This file is encrypted.".into());
        }
        if e.uncompressed > MAX_PART_BYTES {
            return Err("A part of this file is larger than Folio reads.".into());
        }
        let b = self.bytes;
        if u32_at(b, e.offset) != Some(0x0403_4b50) {
            return Err(BAD.into());
        }
        let n = u16_at(b, e.offset + 26).ok_or(BAD)? as usize;
        let x = u16_at(b, e.offset + 28).ok_or(BAD)? as usize;
        let start = e.offset + 30 + n + x;
        let data = b
            .get(start..start.checked_add(e.compressed).ok_or(BAD)?)
            .ok_or(BAD)?;
        let room = MAX_PART_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(self.spent.get()));
        let out = match e.method {
            0 => {
                if data.len() > room {
                    return Err("This file inflates to more than Folio reads.".into());
                }
                data.to_vec()
            }
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, room).map_err(|_| {
                "This file inflates to more than Folio reads, or a part is damaged.".to_string()
            })?,
            _ => return Err("This file uses a compression method Folio does not read.".into()),
        };
        self.spent.set(self.spent.get() + out.len());
        Ok(Some(out))
    }

    /// One part as UTF-8 text (a byte-order mark removed); `None` when there is no such part.
    pub fn text(&self, name: &str) -> Result<Option<String>, String> {
        match self.read(name)? {
            None => Ok(None),
            Some(b) => {
                let s =
                    String::from_utf8(b).map_err(|_| "A part of this file is not UTF-8 text.".to_string())?;
                Ok(Some(s.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(s)))
            }
        }
    }
}

/// Build a ZIP in memory (tests and fixtures): `(name, bytes, deflate?)`.
#[doc(hidden)]
pub fn write_zip(parts: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data, deflate) in parts {
        let (method, body) = if *deflate {
            (8u16, miniz_oxide::deflate::compress_to_vec(data, 6))
        } else {
            (0u16, data.to_vec())
        };
        let crc = crc32(data);
        let offset = out.len() as u32;
        let mut h = Vec::new();
        h.extend_from_slice(b"PK\x03\x04");
        h.extend_from_slice(&20u16.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(&method.to_le_bytes());
        h.extend_from_slice(&[0, 0, 0, 0]);
        h.extend_from_slice(&crc.to_le_bytes());
        h.extend_from_slice(&(body.len() as u32).to_le_bytes());
        h.extend_from_slice(&(data.len() as u32).to_le_bytes());
        h.extend_from_slice(&(name.len() as u16).to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(&body);
        let mut c = Vec::new();
        c.extend_from_slice(b"PK\x01\x02");
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&method.to_le_bytes());
        c.extend_from_slice(&[0, 0, 0, 0]);
        c.extend_from_slice(&crc.to_le_bytes());
        c.extend_from_slice(&(body.len() as u32).to_le_bytes());
        c.extend_from_slice(&(data.len() as u32).to_le_bytes());
        c.extend_from_slice(&(name.len() as u16).to_le_bytes());
        c.extend_from_slice(&[0; 12]);
        c.extend_from_slice(&offset.to_le_bytes());
        c.extend_from_slice(name.as_bytes());
        central.extend_from_slice(&c);
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// CRC-32 (ZIP, PNG), for fixtures.
#[doc(hidden)]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_read_and_a_bomb_stops_at_the_limit() {
        let z = write_zip(&[("a.txt", b"hello", false), ("b.xml", b"<x>deflated</x>", true)]);
        let zip = Zip::open(&z).expect("open");
        assert_eq!(zip.text("a.txt").expect("a").as_deref(), Some("hello"));
        assert_eq!(zip.text("b.xml").expect("b").as_deref(), Some("<x>deflated</x>"));
        assert!(zip.read("missing").expect("ok").is_none());

        // 33 MiB of zeros deflates to a few KiB; the part limit stops it, whatever it declares.
        let zeros = vec![0u8; 33 * 1024 * 1024];
        let mut bomb = write_zip(&[("word/document.xml", &zeros, true)]);
        // Lie about the inflated size in the central directory (claim 1 KiB).
        let cd = bomb.windows(4).rposition(|w| w == b"PK\x01\x02").expect("cd");
        bomb[cd + 24..cd + 28].copy_from_slice(&1024u32.to_le_bytes());
        let zip = Zip::open(&bomb).expect("open");
        assert!(zip.read("word/document.xml").is_err());
        assert!(Zip::open(b"PK\x03\x04 not really a zip at all......").is_err());
    }
}
