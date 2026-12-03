//! Rich Text Format (`.rtf`): Folio's own reader, in the limited child (ADR-0055). Text only:
//! paragraphs, line breaks, tabs, table cells, Unicode (`\uN` with its fallback skipped) and
//! 8-bit characters (`\'hh`, Windows-1252 unless the file names another code page, which is then
//! read as Latin-1 and said in a note), symbols such as dashes and quotation marks, and a field's
//! shown result. Font, colour and style tables, pictures, objects, headers, footers, footnotes,
//! field instructions and any `\*` destination Folio does not know are skipped. The document
//! information group (`\info`: title, author, subject, keywords, creation time, company) is read
//! for source details.
//!
//! Untrusted input: group depth, output length and `\bin` lengths are limited; nothing is run.

/// Deepest group nesting read.
pub const MAX_DEPTH: usize = 512;
/// Most characters of text kept.
pub const MAX_CHARS: usize = 50_000_000;

/// What an RTF file holds: its text (paragraphs separated by a blank line), its information
/// group, and notes about what was not read exactly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rtf {
    pub text: String,
    pub info: Vec<(String, String)>,
    pub notes: Vec<String>,
}

/// Destinations whose content is not the document's text.
const SKIP: &[&str] = &[
    "fonttbl",
    "colortbl",
    "stylesheet",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "pict",
    "object",
    "objdata",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "footnote",
    "fldinst",
    "themedata",
    "colorschememapping",
    "datastore",
    "latentstyles",
    "xmlnstbl",
    "mmathPr",
    "pgdsctbl",
    "filetbl",
    "revtbl",
    "listtext",
    "pntext",
    "pntxta",
    "pntxtb",
    "bkmkstart",
    "bkmkend",
    "atnid",
    "atnauthor",
    "annotation",
    "shppict",
    "nonshppict",
    "blipuid",
    "panose",
    "falt",
    "comment",
    "docvar",
    "template",
    "operator",
    "userprops",
    "xe",
    "tc",
    "sp",
    "sn",
    "sv",
];

/// Information-group fields Folio reads (RTF name → Folio's name).
const INFO: &[(&str, &str)] = &[
    ("title", "title"),
    ("author", "author"),
    ("subject", "subject"),
    ("keywords", "keywords"),
    ("doccomm", "description"),
    ("company", "company"),
    ("creatim", "created"),
];

#[derive(Clone)]
struct Group {
    skip: bool,
    /// Characters to skip after a `\uN` (its `\ucN`).
    uc: usize,
    /// Inside `\info`, and which field.
    info: Option<Option<&'static str>>,
}

/// Windows-1252 for 0x80–0x9F (the rest of the high half is Latin-1).
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}',
    '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn byte_char(b: u8, cp1252: bool) -> char {
    if cp1252 && (0x80..0xA0).contains(&b) {
        CP1252[(b - 0x80) as usize]
    } else {
        b as char
    }
}

pub fn parse(bytes: &[u8]) -> Result<Rtf, String> {
    if !bytes.starts_with(b"{\\rtf") {
        return Err("This is not a Rich Text file.".into());
    }
    let mut out = Rtf::default();
    let mut text = String::new();
    let mut chars = 0usize;
    let mut stack: Vec<Group> = Vec::new();
    let mut g = Group {
        skip: false,
        uc: 1,
        info: None,
    };
    let mut cp1252 = true;
    let mut pending_skip = 0usize; // fallback characters still to skip after \u
    let mut info_val = String::new();
    // A `\*` just seen: the next control word names an optional destination.
    let mut star = false;
    let mut first_in_group = false;
    let mut i = 0usize;
    let push = |text: &mut String, chars: &mut usize, s: &str| -> Result<(), String> {
        *chars += s.chars().count();
        if *chars > MAX_CHARS {
            return Err("This file holds more text than Folio reads.".into());
        }
        text.push_str(s);
        Ok(())
    };
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'{' => {
                if stack.len() >= MAX_DEPTH {
                    return Err("This Rich Text file is nested more deeply than Folio reads.".into());
                }
                stack.push(g.clone());
                first_in_group = true;
                star = false;
                i += 1;
                continue;
            }
            b'}' => {
                if let Some(Some(field)) = g.info {
                    let v = info_val.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !v.is_empty() && out.info.len() < 64 {
                        out.info.push((field.to_string(), v));
                    }
                    info_val.clear();
                }
                match stack.pop() {
                    Some(prev) => g = prev,
                    None => break,
                }
                pending_skip = 0;
                star = false;
                first_in_group = false;
                i += 1;
                continue;
            }
            b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            b'\\' => {
                let next = *bytes.get(i + 1).unwrap_or(&b' ');
                if next.is_ascii_alphabetic() {
                    let start = i + 1;
                    let mut j = start;
                    while j < bytes.len() && bytes[j].is_ascii_alphabetic() && j - start < 32 {
                        j += 1;
                    }
                    let word = std::str::from_utf8(&bytes[start..j]).unwrap_or("");
                    let mut k = j;
                    let neg = bytes.get(k) == Some(&b'-');
                    if neg {
                        k += 1;
                    }
                    let ds = k;
                    while k < bytes.len() && bytes[k].is_ascii_digit() && k - ds < 10 {
                        k += 1;
                    }
                    let num: Option<i64> = (k > ds)
                        .then(|| std::str::from_utf8(&bytes[ds..k]).ok()?.parse::<i64>().ok())
                        .flatten()
                        .map(|n| if neg { -n } else { n });
                    if bytes.get(k) == Some(&b' ') {
                        k += 1;
                    }
                    i = k;
                    let at_start = first_in_group;
                    first_in_group = false;
                    // Destinations.
                    // A destination Folio skips (or any `\*` one it does not know); a field's
                    // shown result (`fldrslt`) and the information group are read.
                    if at_start && word != "fldrslt" && word != "info" && (star || SKIP.contains(&word)) {
                        g.skip = true;
                        star = false;
                        continue;
                    }
                    star = false;
                    if word == "info" {
                        g.info = Some(None);
                        continue;
                    }
                    if let Some(None) = g.info {
                        if at_start {
                            g.info = Some(INFO.iter().find(|(r, _)| *r == word).map(|(_, f)| *f));
                            if g.info == Some(None) {
                                g.skip = true;
                            }
                            continue;
                        }
                    }
                    if let Some(Some(field)) = g.info {
                        // Creation time: \yr \mo \dy (\hr \min).
                        if field == "created" {
                            if let Some(n) = num {
                                match word {
                                    "yr" => info_val = format!("{n:04}"),
                                    "mo" => info_val.push_str(&format!("-{n:02}")),
                                    "dy" => info_val.push_str(&format!("-{n:02}")),
                                    _ => {}
                                }
                            }
                        }
                        continue;
                    }
                    if g.skip {
                        if word == "bin" {
                            i = i
                                .saturating_add(num.unwrap_or(0).max(0) as usize)
                                .min(bytes.len());
                        }
                        continue;
                    }
                    let lit = match word {
                        "par" | "sect" | "page" => Some("\n\n"),
                        "line" | "row" => Some("\n"),
                        "tab" | "cell" => Some("\t"),
                        "emdash" => Some("—"),
                        "endash" => Some("–"),
                        "lquote" => Some("‘"),
                        "rquote" => Some("’"),
                        "ldblquote" => Some("“"),
                        "rdblquote" => Some("”"),
                        "bullet" => Some("•"),
                        "emspace" | "enspace" | "qmspace" => Some(" "),
                        _ => None,
                    };
                    if let Some(l) = lit {
                        if pending_skip > 0 {
                            pending_skip -= 1;
                        } else {
                            push(&mut text, &mut chars, l)?;
                        }
                        continue;
                    }
                    match (word, num) {
                        ("u", Some(n)) => {
                            let n = if n < 0 { n + 65_536 } else { n };
                            let c = char::from_u32(n as u32).unwrap_or('\u{fffd}');
                            push(&mut text, &mut chars, c.encode_utf8(&mut [0; 4]))?;
                            pending_skip = g.uc;
                        }
                        ("uc", Some(n)) => g.uc = n.clamp(0, 10) as usize,
                        ("ansicpg", Some(n)) => {
                            cp1252 = n == 1252;
                            if n != 1252 && n != 0 && out.notes.len() < 4 {
                                out.notes.push(format!(
                                    "This Rich Text file uses code page {n}; characters outside Unicode escapes were read as Latin-1 and may be wrong."
                                ));
                            }
                        }
                        ("mac", _) | ("pc", _) | ("pca", _) => cp1252 = false,
                        ("bin", Some(n)) => {
                            i = i.saturating_add(n.max(0) as usize).min(bytes.len());
                        }
                        _ => {}
                    }
                    continue;
                }
                // Control symbols.
                i += 2;
                first_in_group = false;
                match next {
                    b'*' => {
                        star = true;
                        first_in_group = true;
                    }
                    b'\'' => {
                        let h = bytes.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok());
                        if let Some(v) = h.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                            i += 2;
                            if pending_skip > 0 {
                                pending_skip -= 1;
                            } else if let Some(Some(_)) = g.info {
                                info_val.push(byte_char(v, cp1252));
                            } else if !g.skip {
                                push(
                                    &mut text,
                                    &mut chars,
                                    byte_char(v, cp1252).encode_utf8(&mut [0; 4]),
                                )?;
                            }
                        }
                    }
                    b'~' if !g.skip => push(&mut text, &mut chars, "\u{a0}")?,
                    b'_' if !g.skip => push(&mut text, &mut chars, "\u{2011}")?,
                    b'\\' | b'{' | b'}' => {
                        if pending_skip > 0 {
                            pending_skip -= 1;
                        } else if let Some(Some(_)) = g.info {
                            info_val.push(next as char);
                        } else if !g.skip {
                            push(&mut text, &mut chars, (next as char).encode_utf8(&mut [0; 4]))?;
                        }
                    }
                    b'\n' | b'\r' if !g.skip => push(&mut text, &mut chars, "\n\n")?,
                    _ => {}
                }
                continue;
            }
            _ => {
                first_in_group = false;
                star = false;
                i += 1;
                if pending_skip > 0 {
                    pending_skip -= 1;
                    continue;
                }
                if let Some(Some(_)) = g.info {
                    info_val.push(byte_char(b, cp1252));
                    continue;
                }
                if g.skip || g.info.is_some() {
                    continue;
                }
                let c = byte_char(b, cp1252);
                if c == '\t' {
                    push(&mut text, &mut chars, "\t")?;
                } else if !c.is_control() {
                    push(&mut text, &mut chars, c.encode_utf8(&mut [0; 4]))?;
                }
            }
        }
    }
    // Paragraphs: trim each line's end, keep one blank line between paragraphs.
    let mut paras: Vec<String> = Vec::new();
    for p in text.split("\n\n") {
        let p = p.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
        let p = p.trim_matches('\n').trim_start_matches(' ');
        if !p.trim().is_empty() {
            paras.push(p.to_string());
        }
    }
    out.text = paras.join("\n\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_unicode_symbols_and_the_information_group_are_read() {
        let rtf = br#"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fswiss Helvetica;}}{\colortbl;\red0\green0\blue0;}
{\info{\title Coral \'e9tude}{\author Ana Lima}{\subject Reefs}{\keywords coral; reef}{\creatim\yr2024\mo3\dy7\hr10\min5}{\company Uni}{\operator someone}}
{\*\generator Riched20;}\pard\f0\fs24 The reef \u8212? a \ldblquote living\rdblquote  wall.\par
Second\tab paragraph \'96 with \{braces\} and a line\line break.\par
{\field{\*\fldinst HYPERLINK "https://x.example"}{\fldrslt the link}}\par
{\*\unknowndest secret}{\pict\pngblip 89504e47}{\footnote A note.}After.\par
\uc2 Two \u20320\'c4\'e3 fallbacks.\par}"#;
        let r = parse(rtf).expect("rtf");
        assert_eq!(
            r.text,
            "The reef — a “living” wall.\n\nSecond\tparagraph – with {braces} and a line\nbreak.\n\nthe link\n\nAfter.\n\nTwo 你 fallbacks."
        );
        let get = |k: &str| r.info.iter().find(|(f, _)| f == k).map(|(_, v)| v.as_str());
        assert_eq!(get("title"), Some("Coral étude"));
        assert_eq!(get("author"), Some("Ana Lima"));
        assert_eq!(get("keywords"), Some("coral; reef"));
        assert_eq!(get("created"), Some("2024-03-07"));
        assert_eq!(get("company"), Some("Uni"));
        assert!(!r.text.contains("Helvetica") && !r.text.contains("secret") && !r.text.contains("note"));
    }

    #[test]
    fn hostile_rtf_is_refused_or_bounded() {
        assert!(parse(b"not rtf").is_err());
        let deep = format!("{{\\rtf1{}", "{".repeat(10_000));
        assert!(parse(deep.as_bytes()).expect_err("deep").contains("nested"));
        // An unterminated file and a huge \bin are read as far as they go.
        let r = parse(br"{\rtf1 Hello {\b world").expect("partial");
        assert_eq!(r.text, "Hello world");
        let r = parse(br"{\rtf1 A{\pict\bin999999999 xyz} B}").expect("bin");
        assert_eq!(r.text, "A");
        // Another code page is said, not guessed silently.
        let r = parse(br"{\rtf1\ansi\ansicpg1251 \'c0\par}").expect("cp");
        assert_eq!(r.notes.len(), 1);
    }
}
