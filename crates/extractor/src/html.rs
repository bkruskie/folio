//! HTML read without a browser: a lenient tag scanner for untrusted pages (saved web pages,
//! Folio Capture pages, EPUB chapters). Nothing is fetched, run or styled; scripts are skipped
//! (JSON-LD blocks are kept as data for detection only). Limits: input size, tag count and the
//! length of any one value.

/// Largest HTML read (bytes).
pub const MAX_HTML_BYTES: usize = 32 * 1024 * 1024;
/// Most tags read from one page.
pub const MAX_TAGS: usize = 1_000_000;
/// Longest attribute or meta value kept (characters).
pub const MAX_VALUE: usize = 4_000;
/// Most JSON-LD blocks kept, and their largest size.
const MAX_JSONLD: usize = 32;
const MAX_JSONLD_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Open {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Close {
        name: String,
    },
    Text(String),
    /// The content of `<script type="application/ld+json">`.
    JsonLd(String),
}

/// Named entities common in pages; anything else is kept as written.
fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "eacute" => "é",
        "egrave" => "è",
        "aacute" => "á",
        "agrave" => "à",
        "iacute" => "í",
        "oacute" => "ó",
        "uacute" => "ú",
        "ouml" => "ö",
        "uuml" => "ü",
        "auml" => "ä",
        "szlig" => "ß",
        "ntilde" => "ñ",
        "ccedil" => "ç",
        "middot" => "·",
        "shy" => "",
        _ => return None,
    })
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[..rest.len().min(12)].find(';');
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            named(name)
                .map(str::to_string)
                .or_else(|| crate::xml::numeric_ref(name).map(String::from))
                .map(|d| (d, e))
        });
        match decoded {
            Some((d, e)) => {
                out.push_str(&d);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn clip(s: String) -> String {
    if s.chars().count() > MAX_VALUE {
        s.chars().take(MAX_VALUE).collect()
    } else {
        s
    }
}

/// Split a page into tokens. Comments, doctype, `<style>` and scripts (apart from JSON-LD) are
/// dropped.
pub fn tokens(src: &str) -> Result<Vec<Token>, String> {
    if src.len() > MAX_HTML_BYTES {
        return Err("This page is larger than Folio reads.".into());
    }
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut tags = 0usize;
    let mut jsonld = 0usize;
    while i < b.len() {
        if b[i] != b'<' {
            let end = src[i..].find('<').map_or(b.len(), |n| i + n);
            out.push(Token::Text(decode_entities(&src[i..end])));
            i = end;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").map_or(rest.len(), |n| n + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            i += rest.find('>').map_or(rest.len(), |n| n + 1);
            continue;
        }
        let closing = rest.starts_with("</");
        let ns = if closing { 2 } else { 1 };
        let name_end = rest[ns..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .map_or(rest.len(), |n| ns + n);
        let name = rest[ns..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push(Token::Text("<".into()));
            i += 1;
            continue;
        }
        tags += 1;
        if tags > MAX_TAGS {
            return Err("This page has more tags than Folio reads.".into());
        }
        let (attrs, used) = attributes(&rest[name_end..]);
        i += name_end + used;
        if closing {
            out.push(Token::Close { name });
            continue;
        }
        // Raw-text elements: their content is never parsed as markup.
        if matches!(
            name.as_str(),
            "script" | "style" | "noscript" | "template" | "textarea" | "title"
        ) {
            let close = format!("</{name}");
            let end = find_ci(&src[i..], &close).map_or(src.len(), |n| i + n);
            let inner = &src[i..end];
            let is_ld = name == "script"
                && attrs
                    .iter()
                    .any(|(k, v)| k == "type" && v.trim().eq_ignore_ascii_case("application/ld+json"));
            match name.as_str() {
                "title" | "textarea" => {
                    out.push(Token::Open {
                        name: name.clone(),
                        attrs,
                    });
                    out.push(Token::Text(decode_entities(inner)));
                    out.push(Token::Close { name: name.clone() });
                }
                _ if is_ld && jsonld < MAX_JSONLD && inner.len() <= MAX_JSONLD_BYTES => {
                    jsonld += 1;
                    out.push(Token::JsonLd(inner.to_string()));
                }
                _ => {}
            }
            i = src[end..].find('>').map_or(src.len(), |n| end + n + 1);
            continue;
        }
        out.push(Token::Open { name, attrs });
    }
    Ok(out)
}

/// Where `needle` (ASCII, lowercase) first appears in `hay`, ignoring ASCII case.
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Attributes up to the end of a tag; returns them and the bytes used (through `>`).
fn attributes(s: &str) -> (Vec<(String, String)>, usize) {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() {
            return (out, b.len());
        }
        if b[i] == b'>' {
            return (out, i + 1);
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let key = s[ks..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i] as char;
                let vs = i + 1;
                let ve = s[vs..].find(q).map_or(b.len(), |n| vs + n);
                value = s[vs..ve].to_string();
                i = (ve + 1).min(b.len());
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = s[vs..i].to_string();
            }
        }
        if !key.is_empty() && out.len() < 200 {
            out.push((key, clip(decode_entities(&value))));
        }
    }
}

const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "section",
    "article",
    "header",
    "footer",
    "blockquote",
    "pre",
    "dt",
    "dd",
    "dl",
    "figcaption",
    "figure",
    "hr",
    "main",
    "nav",
    "aside",
    "address",
    "caption",
    "td",
    "th",
];
const SKIP: &[&str] = &["head", "svg", "math", "nav", "button", "select", "form"];

/// The words a reader sees in the page body, one paragraph per block, joined by blank lines.
pub fn text(tokens: &[Token]) -> String {
    let mut paras: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut skip = 0usize;
    let mut pre = 0usize;
    let flush = |cur: &mut String, paras: &mut Vec<String>| {
        let t = cur.trim();
        if !t.is_empty() {
            paras.push(t.to_string());
        }
        cur.clear();
    };
    for t in tokens {
        match t {
            Token::Open { name, .. } => {
                if SKIP.contains(&name.as_str()) || name == "title" {
                    skip += 1;
                } else if name == "pre" {
                    pre += 1;
                }
                if BLOCKS.contains(&name.as_str()) {
                    if name == "td" || name == "th" {
                        cur.push('\t');
                    } else {
                        flush(&mut cur, &mut paras);
                    }
                }
            }
            Token::Close { name } => {
                if (SKIP.contains(&name.as_str()) || name == "title") && skip > 0 {
                    skip -= 1;
                } else if name == "pre" && pre > 0 {
                    pre -= 1;
                }
                if BLOCKS.contains(&name.as_str()) && name != "td" && name != "th" {
                    flush(&mut cur, &mut paras);
                }
            }
            Token::Text(s) if skip == 0 => {
                if pre > 0 {
                    cur.push_str(s);
                } else {
                    let squashed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !squashed.is_empty() {
                        if s.starts_with(char::is_whitespace) && !cur.is_empty() && !cur.ends_with(' ') {
                            cur.push(' ');
                        }
                        cur.push_str(&squashed);
                        if s.ends_with(char::is_whitespace) {
                            cur.push(' ');
                        }
                    }
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut paras);
    paras
        .into_iter()
        .map(|p| p.replace('\u{a0}', " "))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_text_skips_scripts_and_keeps_paragraphs() {
        let t = tokens(
            "<html><head><title>T &amp; U</title><script>var x='<p>no</p>'</script></head>\
             <body><h1>Heading</h1><p>One <b>bold</b>  word.</p><!-- c --><p>Caf&eacute; &#x263A;</p></body></html>",
        )
        .expect("tokens");
        assert_eq!(text(&t), "Heading\n\nOne bold word.\n\nCafé ☺");
    }
}
