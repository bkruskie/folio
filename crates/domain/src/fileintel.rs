//! File Intelligence, level 1: Identify (ADR-0026).
//!
//! Says what a file is from its own bytes, and how each thing is known. It only ever *reads*
//! bytes: nothing here runs, opens, unpacks or follows anything in the file, so identifying a
//! hostile file is as safe as hashing it. Deeper levels (reading structure, interpreting it)
//! belong in the sandbox and are not claimed here.
//!
//! The registry below is the single list of formats Folio recognizes and of what it can do
//! with each today. A level is listed only where a test in this repository proves it.

use std::io::Read;
use std::path::Path;

use csm::{CapabilityLevel, EvidenceGrade, FileFact, FileIdentity, LevelClaim};
use sha2::{Digest, Sha256};

/// How many bytes from the start are examined. Every signature below sits within this.
pub const HEAD: usize = 64 * 1024;

struct Format {
    id: &'static str,
    name: &'static str,
    family: &'static str,
    /// (offset, bytes) that must all match.
    magic: &'static [(usize, &'static [u8])],
    /// Extensions that normally go with this format (lowercase, no dot).
    exts: &'static [&'static str],
    /// The highest level Folio reaches today, proven by tests.
    reaches: CapabilityLevel,
}

use CapabilityLevel::{Identify, Read as ReadLevel};

/// Order matters only where one signature is a prefix of another; the more specific comes first.
const FORMATS: &[Format] = &[
    Format {
        id: "pdf",
        name: "PDF document",
        family: "document",
        magic: &[(0, b"%PDF-")],
        exts: &["pdf"],
        reaches: ReadLevel,
    },
    // An OLE compound file: Word 97-2003 when named .doc (read in the child, ADR-0063); Excel
    // and PowerPoint 97-2003 and other programs use the same container.
    Format {
        id: "ole",
        name: "Compound file (Word 97-2003 and other Office 97-2003 files)",
        family: "document",
        magic: &[(0, b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")],
        exts: &["doc"],
        // Identify only: the container alone does not say it is a Word document.
        reaches: Identify,
    },
    Format {
        id: "png",
        name: "PNG image",
        family: "image",
        magic: &[(0, b"\x89PNG\r\n\x1a\n")],
        exts: &["png"],
        reaches: Identify,
    },
    Format {
        id: "jpeg",
        name: "JPEG image",
        family: "image",
        magic: &[(0, b"\xFF\xD8\xFF")],
        exts: &["jpg", "jpeg"],
        reaches: Identify,
    },
    Format {
        id: "gif",
        name: "GIF image",
        family: "image",
        magic: &[(0, b"GIF8"), (5, b"a")],
        exts: &["gif"],
        reaches: Identify,
    },
    Format {
        id: "webp",
        name: "WebP image",
        family: "image",
        magic: &[(0, b"RIFF"), (8, b"WEBP")],
        exts: &["webp"],
        reaches: Identify,
    },
    Format {
        id: "wav",
        name: "WAV audio",
        family: "audio",
        magic: &[(0, b"RIFF"), (8, b"WAVE")],
        exts: &["wav"],
        reaches: Identify,
    },
    Format {
        id: "avi",
        name: "AVI video",
        family: "video",
        magic: &[(0, b"RIFF"), (8, b"AVI ")],
        exts: &["avi"],
        reaches: Identify,
    },
    Format {
        id: "ogg",
        name: "Ogg container",
        family: "audio",
        magic: &[(0, b"OggS")],
        exts: &["ogg", "oga", "ogv", "opus"],
        reaches: Identify,
    },
    Format {
        id: "flac",
        name: "FLAC audio",
        family: "audio",
        magic: &[(0, b"fLaC")],
        exts: &["flac"],
        reaches: Identify,
    },
    Format {
        id: "mp3",
        name: "MP3 audio (ID3 tag)",
        family: "audio",
        magic: &[(0, b"ID3")],
        exts: &["mp3"],
        reaches: Identify,
    },
    Format {
        id: "mp4",
        name: "MP4 / QuickTime container",
        family: "video",
        magic: &[(4, b"ftyp")],
        exts: &["mp4", "m4a", "m4v", "mov"],
        reaches: Identify,
    },
    Format {
        id: "zip",
        name: "ZIP archive",
        family: "archive",
        magic: &[(0, b"PK\x03\x04")],
        exts: &["zip"],
        reaches: Identify,
    },
    Format {
        id: "gzip",
        name: "gzip compressed data",
        family: "archive",
        magic: &[(0, b"\x1F\x8B")],
        exts: &["gz", "tgz"],
        reaches: Identify,
    },
    Format {
        id: "7z",
        name: "7-Zip archive",
        family: "archive",
        magic: &[(0, b"7z\xBC\xAF\x27\x1C")],
        exts: &["7z"],
        reaches: Identify,
    },
    Format {
        id: "xz",
        name: "xz compressed data",
        family: "archive",
        magic: &[(0, b"\xFD7zXZ\x00")],
        exts: &["xz"],
        reaches: Identify,
    },
    Format {
        id: "zstd",
        name: "Zstandard compressed data",
        family: "archive",
        magic: &[(0, b"\x28\xB5\x2F\xFD")],
        exts: &["zst"],
        reaches: Identify,
    },
    Format {
        id: "tar",
        name: "tar archive",
        family: "archive",
        magic: &[(257, b"ustar")],
        exts: &["tar"],
        reaches: Identify,
    },
    Format {
        id: "elf",
        name: "ELF executable or library",
        family: "executable",
        magic: &[(0, b"\x7FELF")],
        exts: &["so", "elf", "o", ""],
        reaches: Identify,
    },
    Format {
        id: "wasm",
        name: "WebAssembly module",
        family: "executable",
        magic: &[(0, b"\x00asm")],
        exts: &["wasm"],
        reaches: Identify,
    },
    Format {
        id: "macho",
        name: "Mach-O executable or library",
        family: "executable",
        magic: &[(0, b"\xCF\xFA\xED\xFE")],
        exts: &["dylib", ""],
        reaches: Identify,
    },
    Format {
        id: "macho",
        name: "Mach-O executable or library",
        family: "executable",
        magic: &[(0, b"\xCE\xFA\xED\xFE")],
        exts: &["dylib", ""],
        reaches: Identify,
    },
    Format {
        id: "sqlite",
        name: "SQLite database",
        family: "data",
        magic: &[(0, b"SQLite format 3\x00")],
        exts: &["sqlite", "sqlite3", "db"],
        reaches: Identify,
    },
    Format {
        id: "gguf",
        name: "GGUF model file",
        family: "model",
        magic: &[(0, b"GGUF")],
        exts: &["gguf"],
        reaches: Identify,
    },
    Format {
        id: "unityfs",
        name: "Unity asset bundle",
        family: "data",
        magic: &[(0, b"UnityFS\x00")],
        exts: &["unity3d", "bundle", "assets"],
        reaches: Identify,
    },
];

/// What a ZIP container's name suggests it holds. The name can be wrong, so this is Inferred.
const ZIP_KINDS: &[(&str, &str)] = &[
    ("docx", "Word document"),
    ("xlsx", "Excel workbook"),
    ("pptx", "PowerPoint presentation"),
    ("odt", "OpenDocument text"),
    ("epub", "EPUB book"),
    ("jar", "Java archive"),
    ("apk", "Android package"),
];

fn fact(label: &str, value: impl Into<String>, grade: EvidenceGrade, basis: impl Into<String>) -> FileFact {
    FileFact {
        label: label.to_string(),
        value: value.into(),
        grade,
        basis: basis.into(),
    }
}

fn ext_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn matches(head: &[u8], f: &Format) -> bool {
    f.magic
        .iter()
        .all(|(at, bytes)| head.get(*at..*at + bytes.len()) == Some(*bytes))
}

fn u16_at(head: &[u8], at: usize, little: bool) -> Option<u16> {
    let b: [u8; 2] = head.get(at..at + 2)?.try_into().ok()?;
    Some(if little {
        u16::from_le_bytes(b)
    } else {
        u16::from_be_bytes(b)
    })
}
fn u32_le(head: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(head.get(at..at + 4)?.try_into().ok()?))
}

fn machine_name(elf: bool, code: u16) -> Option<&'static str> {
    Some(match (elf, code) {
        (true, 0x03) => "x86 (32-bit)",
        (true, 0x3E) => "x86-64",
        (true, 0x28) => "ARM (32-bit)",
        (true, 0xB7) => "ARM64",
        (true, 0xF3) => "RISC-V",
        (false, 0x014C) => "x86 (32-bit)",
        (false, 0x8664) => "x86-64",
        (false, 0x01C0 | 0x01C4) => "ARM (32-bit)",
        (false, 0xAA64) => "ARM64",
        _ => return None,
    })
}

/// Shannon entropy in bits per byte (0 = one repeated byte, 8 = no visible pattern).
fn entropy(bytes: &[u8]) -> f64 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for b in bytes {
        counts[*b as usize] += 1;
    }
    let n = bytes.len() as f64;
    counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = *c as f64 / n;
            -p * p.log2()
        })
        .sum()
}

/// Whether the examined bytes are text: valid UTF-8 (allowing a character cut at the end of the
/// sample), no NUL, and almost nothing but printable characters and ordinary whitespace.
fn looks_like_text(head: &[u8], whole: bool) -> bool {
    let s = match std::str::from_utf8(head) {
        Ok(s) => s,
        Err(e) if !whole && e.error_len().is_none() => {
            std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return false,
    };
    if s.is_empty() || s.contains('\0') {
        return false;
    }
    let odd = s
        .chars()
        .filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        .count();
    odd * 100 <= s.chars().count()
}

fn levels(reaches: Option<CapabilityLevel>, format: &str) -> Vec<LevelClaim> {
    CapabilityLevel::ALL
        .iter()
        .map(|l| {
            let reached = reaches.is_some_and(|r| *l <= r);
            let note = match (l, reached) {
                (CapabilityLevel::Identify, true) => format!("Recognized as {format} from its own bytes."),
                (CapabilityLevel::Identify, false) => {
                    "Not recognized. The facts below are all that is known.".to_string()
                }
                (CapabilityLevel::Read, true) => {
                    "Its text can be extracted, searched and quoted once imported.".to_string()
                }
                (CapabilityLevel::Read, false) => "Folio cannot read inside this format yet.".to_string(),
                (CapabilityLevel::Interpret, _) => "Not built yet: understanding its structure.".to_string(),
                (CapabilityLevel::Analyze, _) => "Not built yet: measuring and comparing.".to_string(),
                (CapabilityLevel::Transform, _) => "Not built yet: converting to another form.".to_string(),
                (CapabilityLevel::Create, _) => "Not built yet: making new files of this kind.".to_string(),
                (CapabilityLevel::Modify, _) => {
                    "Not built yet. A change would always be a new file; the original is never altered."
                        .to_string()
                }
            };
            LevelClaim {
                level: *l,
                reached,
                note,
            }
        })
        .collect()
}

/// Identify a file from its name, its size and its first bytes (`head`, at most [`HEAD`]).
/// Pure: the same inputs always give the same report. `sha256` is passed through when known.
pub fn identify(name: &str, size: u64, head: &[u8], sha256: Option<String>) -> FileIdentity {
    let head = &head[..head.len().min(HEAD)];
    let whole = head.len() as u64 == size;
    let ext = ext_of(name);
    let mut facts = vec![fact(
        "Size",
        format!("{size} bytes"),
        EvidenceGrade::Derived,
        "counted",
    )];
    if let Some(h) = &sha256 {
        facts.push(fact(
            "SHA-256",
            h.clone(),
            EvidenceGrade::Derived,
            "computed over the whole file",
        ));
    }
    let mut warnings = Vec::new();
    let sample = if whole {
        "the whole file".to_string()
    } else {
        format!("the first {} bytes", head.len())
    };

    let (format_id, format_name, family, grade, reaches): (
        Option<&str>,
        String,
        &str,
        EvidenceGrade,
        Option<CapabilityLevel>,
    );
    if size == 0 {
        warnings.push("The file is empty.".to_string());
        (format_id, format_name, family, grade, reaches) = (
            None,
            "Empty file".into(),
            "unknown",
            EvidenceGrade::Confirmed,
            None,
        );
    } else if let Some(f) = FORMATS.iter().find(|f| matches(head, f)) {
        let span = f
            .magic
            .iter()
            .map(|(at, b)| format!("bytes {}–{}", at, at + b.len() - 1))
            .collect::<Vec<_>>()
            .join(" and ");
        facts.push(fact(
            "Format",
            f.name,
            EvidenceGrade::Confirmed,
            format!("signature at {span}"),
        ));
        match f.id {
            "pdf" => {
                if let Some(v) = head
                    .get(5..8)
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .filter(|v| v.as_bytes()[1] == b'.')
                {
                    facts.push(fact("PDF version", v, EvidenceGrade::Confirmed, "bytes 5–7"));
                }
            }
            "png" => {
                if head.get(12..16) == Some(b"IHDR") {
                    if let (Some(w), Some(h)) = (head.get(16..20), head.get(20..24)) {
                        let n = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
                        facts.push(fact(
                            "Dimensions",
                            format!("{} × {} pixels", n(w), n(h)),
                            EvidenceGrade::Confirmed,
                            "IHDR header, bytes 16–23",
                        ));
                    }
                }
            }
            "elf" => {
                let little = head.get(5) != Some(&2);
                match head.get(4) {
                    Some(1) => facts.push(fact("Word size", "32-bit", EvidenceGrade::Confirmed, "byte 4")),
                    Some(2) => facts.push(fact("Word size", "64-bit", EvidenceGrade::Confirmed, "byte 4")),
                    _ => {}
                }
                facts.push(fact(
                    "Byte order",
                    if little { "little-endian" } else { "big-endian" },
                    EvidenceGrade::Confirmed,
                    "byte 5",
                ));
                if let Some(m) = u16_at(head, 18, little) {
                    match machine_name(true, m) {
                        Some(n) => facts.push(fact(
                            "Built for",
                            n,
                            EvidenceGrade::Confirmed,
                            "machine field, bytes 18–19",
                        )),
                        None => facts.push(fact(
                            "Built for",
                            format!("machine code 0x{m:04X} (not in Folio's table)"),
                            EvidenceGrade::Unknown,
                            "machine field, bytes 18–19",
                        )),
                    }
                }
            }
            "gguf" => {
                if let Some(v) = u32_le(head, 4) {
                    facts.push(fact(
                        "GGUF version",
                        v.to_string(),
                        EvidenceGrade::Confirmed,
                        "bytes 4–7",
                    ));
                }
            }
            "zip" => {
                if let Some((_, kind)) = ZIP_KINDS.iter().find(|(e, _)| *e == ext) {
                    facts.push(fact(
                        "Probably holds",
                        *kind,
                        EvidenceGrade::Inferred,
                        format!("the name ends in .{ext}; the archive was not opened"),
                    ));
                }
            }
            "gif" => {
                if let (Some(w), Some(h)) = (u16_at(head, 6, true), u16_at(head, 8, true)) {
                    facts.push(fact(
                        "Dimensions",
                        format!("{w} × {h} pixels"),
                        EvidenceGrade::Confirmed,
                        "bytes 6–9",
                    ));
                }
            }
            _ => {}
        }
        let zip_alias = f.id == "zip" && ZIP_KINDS.iter().any(|(e, _)| *e == ext);
        if !ext.is_empty() && !f.exts.contains(&ext.as_str()) && !zip_alias {
            warnings.push(format!(
                "The name ends in .{ext}, but the bytes are a {}. The bytes are what it is.",
                f.name
            ));
        }
        (format_id, format_name, family, grade, reaches) = (
            Some(f.id),
            f.name.into(),
            f.family,
            EvidenceGrade::Confirmed,
            Some(f.reaches),
        );
    } else if head.starts_with(b"MZ") {
        // A PE file names where its real header is; it is PE only if that header is there.
        let pe = u32_le(head, 0x3C)
            .map(|o| o as usize)
            .filter(|o| head.get(*o..*o + 4) == Some(b"PE\0\0"));
        match pe {
            Some(o) => {
                facts.push(fact(
                    "Format",
                    "Windows executable or library (PE)",
                    EvidenceGrade::Confirmed,
                    format!("\"MZ\" at bytes 0–1 and \"PE\" at bytes {}–{}", o, o + 3),
                ));
                if let Some(m) = u16_at(head, o + 4, true) {
                    match machine_name(false, m) {
                        Some(n) => facts.push(fact(
                            "Built for",
                            n,
                            EvidenceGrade::Confirmed,
                            format!("machine field, bytes {}–{}", o + 4, o + 5),
                        )),
                        None => facts.push(fact(
                            "Built for",
                            format!("machine code 0x{m:04X} (not in Folio's table)"),
                            EvidenceGrade::Unknown,
                            "machine field",
                        )),
                    }
                }
                if let Some(c) = u16_at(head, o + 22, true) {
                    facts.push(fact(
                        "Kind",
                        if c & 0x2000 != 0 {
                            "library (DLL)"
                        } else {
                            "program"
                        },
                        EvidenceGrade::Confirmed,
                        "characteristics field",
                    ));
                }
                if !ext.is_empty() && !["exe", "dll", "sys", "ocx", "scr", "efi"].contains(&ext.as_str()) {
                    warnings.push(format!("The name ends in .{ext}, but the bytes are a Windows executable. The bytes are what it is."));
                }
                (format_id, format_name, family, grade, reaches) = (
                    Some("pe"),
                    "Windows executable or library (PE)".into(),
                    "executable",
                    EvidenceGrade::Confirmed,
                    Some(Identify),
                );
            }
            None => {
                facts.push(fact(
                    "Format",
                    "Starts like a DOS or Windows program",
                    EvidenceGrade::Inferred,
                    format!("\"MZ\" at bytes 0–1, but no PE header was found in {sample}"),
                ));
                (format_id, format_name, family, grade, reaches) = (
                    None,
                    "Possibly a DOS or Windows program".into(),
                    "executable",
                    EvidenceGrade::Inferred,
                    None,
                );
            }
        }
    } else if head.starts_with(b"\xCA\xFE\xBA\xBE") {
        // Two formats share these four bytes; four bytes are not enough to say which.
        facts.push(fact(
            "Format",
            "Java class file or Mach-O universal binary",
            EvidenceGrade::Inferred,
            "bytes 0–3 are shared by both formats",
        ));
        (format_id, format_name, family, grade, reaches) = (
            None,
            "Java class file or Mach-O universal binary".into(),
            "executable",
            EvidenceGrade::Inferred,
            None,
        );
    } else if head.starts_with(b"\xFF\xFE") || head.starts_with(b"\xFE\xFF") {
        facts.push(fact(
            "Format",
            "Text, UTF-16",
            EvidenceGrade::Confirmed,
            "byte-order mark at bytes 0–1",
        ));
        (format_id, format_name, family, grade, reaches) = (
            Some("text-utf16"),
            "Text (UTF-16)".into(),
            "text",
            EvidenceGrade::Confirmed,
            Some(Identify),
        );
    } else if looks_like_text(head, whole) {
        let body = std::str::from_utf8(head).unwrap_or_default();
        facts.push(fact(
            "Format",
            "Text, UTF-8",
            EvidenceGrade::Derived,
            format!("{sample} decoded as UTF-8 with no binary bytes"),
        ));
        if whole {
            facts.push(fact(
                "Lines",
                body.lines().count().to_string(),
                EvidenceGrade::Derived,
                "counted",
            ));
        }
        let json = whole
            && matches!(body.trim_start().chars().next(), Some('{' | '['))
            && serde_json::from_str::<serde_json::Value>(body).is_ok();
        let (id, name, reaches_text) = if json {
            facts.push(fact(
                "Holds",
                "JSON data",
                EvidenceGrade::Derived,
                "the whole file parses as JSON",
            ));
            ("json", "JSON text".to_string(), Identify)
        } else {
            match ext.as_str() {
                "md" | "markdown" => {
                    facts.push(fact(
                        "Written as",
                        "Markdown",
                        EvidenceGrade::Inferred,
                        format!("the name ends in .{ext}"),
                    ));
                    ("markdown", "Markdown text".to_string(), ReadLevel)
                }
                "txt" | "" => ("text", "Plain text".to_string(), ReadLevel),
                other => {
                    facts.push(fact(
                        "Written as",
                        format!(".{other} text"),
                        EvidenceGrade::Inferred,
                        "the name; the content was only checked to be text",
                    ));
                    ("text", "Plain text".to_string(), Identify)
                }
            }
        };
        (format_id, format_name, family, grade, reaches) =
            (Some(id), name, "text", EvidenceGrade::Derived, Some(reaches_text));
    } else {
        let shown: String = head
            .iter()
            .take(16)
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        facts.push(fact(
            "Format",
            "Not recognized",
            EvidenceGrade::Unknown,
            format!("no known signature in {sample}"),
        ));
        facts.push(fact("First bytes", shown, EvidenceGrade::Confirmed, "bytes 0–15"));
        if !ext.is_empty() {
            facts.push(fact(
                "Name suggests",
                format!(".{ext}"),
                EvidenceGrade::Inferred,
                "the name only; nothing in the bytes confirms it",
            ));
        }
        (format_id, format_name, family, grade, reaches) = (
            None,
            "Not recognized".into(),
            "unknown",
            EvidenceGrade::Unknown,
            None,
        );
    }

    if size > 0 {
        let e = entropy(head);
        facts.push(fact(
            "Byte variety",
            format!("{e:.2} of 8 bits per byte"),
            EvidenceGrade::Derived,
            format!("Shannon entropy of {sample}"),
        ));
        if e > 7.5
            && family != "archive"
            && family != "image"
            && family != "audio"
            && family != "video"
            && family != "model"
        {
            warnings
                .push("The bytes show almost no pattern, as compressed or encrypted data does.".to_string());
        }
    }
    let levels = levels(reaches, &format_name);
    FileIdentity {
        name: name.to_string(),
        size,
        sha256,
        format_id: format_id.map(str::to_string),
        format_name,
        family: family.to_string(),
        grade,
        facts,
        levels,
        warnings,
        examined: head.len() as u64,
    }
}

/// Identify the file at `path`: reads it once from start to end to hash it, keeps only the first
/// [`HEAD`] bytes, and never interprets anything else. The name reported is the file's name only.
pub fn identify_path(path: &Path) -> std::io::Result<FileIdentity> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    identify_path_as(path, &name)
}

/// As [`identify_path`], for a file stored under another name (a stored source is kept under its
/// hash): `name` is the name it is known by, and is what any "the name suggests" fact refers to.
pub fn identify_path_as(path: &Path, name: &str) -> std::io::Result<FileIdentity> {
    let mut f = std::fs::File::open(path)?;
    let mut head = Vec::with_capacity(HEAD);
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if head.len() < HEAD {
            let take = (HEAD - head.len()).min(n);
            head.extend_from_slice(&buf[..take]);
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok(identify(name, size, &head, Some(hex::encode(hasher.finalize()))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use EvidenceGrade::{Confirmed, Derived, Inferred, Unknown};

    /// The smallest bytes that carry a format's signature, padded so nothing else matches.
    fn sample(f: &Format) -> Vec<u8> {
        let end = f.magic.iter().map(|(at, b)| at + b.len()).max().unwrap_or(0);
        let mut v = vec![0xAAu8; end.max(64)];
        for (at, b) in f.magic {
            v[*at..*at + b.len()].copy_from_slice(b);
        }
        v
    }
    fn grade_of<'a>(id: &'a FileIdentity, label: &str) -> Option<(&'a str, EvidenceGrade)> {
        id.facts
            .iter()
            .find(|f| f.label == label)
            .map(|f| (f.value.as_str(), f.grade))
    }
    fn reached(id: &FileIdentity) -> Vec<CapabilityLevel> {
        id.levels.iter().filter(|l| l.reached).map(|l| l.level).collect()
    }

    #[test]
    fn every_format_in_the_registry_is_recognized_from_its_signature_alone() {
        // This is the proof behind each format's "Identify" claim: the name gives no help.
        for f in FORMATS {
            let head = sample(f);
            let id = identify("unnamed", head.len() as u64 + 1000, &head, None);
            assert_eq!(id.format_id.as_deref(), Some(f.id), "{}", f.name);
            assert_eq!(id.grade, Confirmed, "{}", f.name);
            assert_eq!(grade_of(&id, "Format"), Some((f.name, Confirmed)), "{}", f.name);
            assert_eq!(id.levels.len(), 7);
            assert!(reached(&id).contains(&CapabilityLevel::Identify));
            // Nothing above what the registry says is ever claimed.
            assert!(reached(&id).iter().all(|l| *l <= f.reaches), "{}", f.name);
        }
    }

    #[test]
    fn only_formats_whose_text_folio_extracts_claim_read() {
        let pdf = identify("a.pdf", 2000, b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n", None);
        assert_eq!(reached(&pdf), [CapabilityLevel::Identify, CapabilityLevel::Read]);
        assert_eq!(grade_of(&pdf, "PDF version"), Some(("1.7", Confirmed)));
        let md = identify("notes.md", 9, b"# Title\n\n", None);
        assert_eq!(
            (md.format_id.as_deref(), reached(&md).len()),
            (Some("markdown"), 2)
        );
        // Markdown is said by the name, so that part is Inferred; that it is text is Derived.
        assert_eq!(grade_of(&md, "Written as"), Some(("Markdown", Inferred)));
        assert_eq!(md.grade, Derived);
        assert_eq!(reached(&identify("a.txt", 5, b"hello", None)).len(), 2);
        // Text of another kind is recognized as text, but reading it as that kind is not claimed.
        let rs = identify("main.rs", 12, b"fn main() {}", None);
        assert_eq!(reached(&rs), [CapabilityLevel::Identify]);
        assert_eq!(
            reached(&identify("x.png", 100, &sample(&FORMATS[1]), None)),
            [CapabilityLevel::Identify]
        );
    }

    #[test]
    fn the_bytes_decide_and_a_name_that_disagrees_is_called_out() {
        let png = sample(FORMATS.iter().find(|f| f.id == "png").expect("png"));
        let id = identify("invoice.pdf", 5000, &png, None);
        assert_eq!(id.format_id.as_deref(), Some("png"));
        assert_eq!(
            id.warnings,
            ["The name ends in .pdf, but the bytes are a PNG image. The bytes are what it is."]
        );
        assert!(identify("photo.png", 5000, &png, None).warnings.is_empty());
        // A Word file is a ZIP: that is not a disagreement, and what it holds is only suggested.
        let docx = identify(
            "report.docx",
            5000,
            b"PK\x03\x04rest of the archive.............................................",
            None,
        );
        assert_eq!(docx.format_id.as_deref(), Some("zip"));
        assert!(docx.warnings.is_empty(), "{:?}", docx.warnings);
        assert_eq!(
            grade_of(&docx, "Probably holds"),
            Some(("Word document", Inferred))
        );
    }

    #[test]
    fn executables_report_what_their_headers_state() {
        let mut elf = vec![0u8; 64];
        elf[..4].copy_from_slice(b"\x7FELF");
        elf[4] = 2; // 64-bit
        elf[5] = 1; // little-endian
        elf[18] = 0xB7; // ARM64
        let id = identify("tool", 9000, &elf, None);
        assert_eq!(grade_of(&id, "Word size"), Some(("64-bit", Confirmed)));
        assert_eq!(grade_of(&id, "Byte order"), Some(("little-endian", Confirmed)));
        assert_eq!(grade_of(&id, "Built for"), Some(("ARM64", Confirmed)));
        // A machine code outside the table is said to be unknown, not guessed.
        elf[18] = 0x99;
        assert_eq!(
            grade_of(&identify("tool", 9000, &elf, None), "Built for").map(|f| f.1),
            Some(Unknown)
        );

        let mut pe = vec![0u8; 256];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[0x96..0x98].copy_from_slice(&0x2000u16.to_le_bytes());
        let id = identify("thing.dll", 9000, &pe, None);
        assert_eq!((id.format_id.as_deref(), id.grade), (Some("pe"), Confirmed));
        assert_eq!(grade_of(&id, "Built for"), Some(("x86-64", Confirmed)));
        assert_eq!(grade_of(&id, "Kind"), Some(("library (DLL)", Confirmed)));
        assert!(identify("holiday.jpg", 9000, &pe, None).warnings[0].contains("Windows executable"));
        // "MZ" without the PE header where it points is only a suggestion.
        pe[0x80] = b'X';
        let id = identify("thing.exe", 9000, &pe, None);
        assert_eq!((id.format_id.clone(), id.grade), (None, Inferred));
        assert!(reached(&id).is_empty());
    }

    #[test]
    fn what_cannot_be_told_is_said_to_be_unknown() {
        let noise: Vec<u8> = (0..4096u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect();
        let id = identify("data.bin", 1 << 20, &noise, None);
        assert_eq!(
            (id.format_id.clone(), id.grade, id.family.as_str()),
            (None, Unknown, "unknown")
        );
        assert_eq!(grade_of(&id, "Format"), Some(("Not recognized", Unknown)));
        assert_eq!(grade_of(&id, "Name suggests"), Some((".bin", Inferred)));
        assert!(reached(&id).is_empty());
        assert_eq!(id.examined, 4096);
        assert!(
            id.warnings.iter().any(|w| w.contains("almost no pattern")),
            "{:?}",
            id.warnings
        );
        // Four bytes shared by two formats are not enough to choose one.
        let both = identify(
            "Main.class",
            900,
            b"\xCA\xFE\xBA\xBE\x00\x00\x00\x34 and more bytes follow here..........",
            None,
        );
        assert_eq!((both.format_id, both.grade), (None, Inferred));
        // An empty file is exactly that.
        let empty = identify("nothing.pdf", 0, b"", None);
        assert_eq!(
            (empty.format_name.as_str(), empty.warnings.as_slice()),
            ("Empty file", &["The file is empty.".to_string()][..])
        );
        assert!(grade_of(&empty, "Byte variety").is_none());
    }

    #[test]
    fn text_is_told_from_binary_by_its_bytes() {
        let json = identify("settings.conf", 13, br#"{"a": [1, 2]}"#, None);
        assert_eq!(json.format_id.as_deref(), Some("json"));
        assert_eq!(grade_of(&json, "Holds"), Some(("JSON data", Derived)));
        assert_eq!(grade_of(&json, "Lines"), Some(("1", Derived)));
        // Looks like JSON but does not parse: it is text, and nothing more is claimed.
        assert_eq!(
            identify("x.json", 6, b"{\"a\": ", None).format_id.as_deref(),
            Some("text")
        );
        // A NUL makes it binary, whatever the name says.
        assert_eq!(identify("x.txt", 8, b"abc\0defg", None).grade, Unknown);
        let mut long = vec![b'a'; 2000];
        long[1000] = 0;
        assert_eq!(
            identify("x.txt", 2000, &long, None).family,
            "unknown",
            "one NUL in a long file"
        );
        // A sample that ends in the middle of a character is still text; a broken one is not.
        let cut = "é".repeat(40).into_bytes();
        assert_eq!(identify("a.txt", 5000, &cut[..79], None).family, "text");
        assert_eq!(identify("a.txt", 79, &cut[..79], None).family, "unknown");
        assert_eq!(
            identify("a.txt", 4, b"\xFF\xFEa\0", None).format_id.as_deref(),
            Some("text-utf16")
        );
    }

    #[test]
    fn a_file_on_disk_is_hashed_whole_and_named_without_its_folder() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("big.bin");
        let mut bytes = b"%PDF-1.4\n".to_vec();
        bytes.resize((1 << 20) + HEAD * 2 + 17, b'x'); // more than one read
        std::fs::write(&path, &bytes).expect("write");
        let id = identify_path(&path).expect("identify");
        assert_eq!(
            (id.name.as_str(), id.size, id.examined),
            ("big.bin", bytes.len() as u64, HEAD as u64)
        );
        assert_eq!(
            id.sha256.as_deref(),
            Some(hex::encode(Sha256::digest(&bytes)).as_str())
        );
        assert_eq!(id.format_id.as_deref(), Some("pdf"));
        assert!(id.warnings[0].starts_with("The name ends in .bin"));
        assert!(identify_path(&dir.path().join("missing")).is_err());
    }
}
