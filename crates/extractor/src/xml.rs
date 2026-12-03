//! A small, strict-enough XML reader for metadata parts (OOXML properties, EPUB packages, XMP).
//!
//! Written for untrusted input: it never fetches or expands anything. A DOCTYPE is skipped
//! whole, so no external entity or entity definition is ever used; only the five predefined
//! entities and numeric character references are decoded, and any other `&name;` is kept as
//! written. Size, depth and node count are limited; past a limit the reader stops with an error
//! rather than allocating more. Namespace prefixes are resolved to Folio's canonical prefixes
//! for the namespaces it knows (`dc`, `dcterms`, `cp`, `prism`, `xmp`, `pdf`, `pdfx`,
//! `photoshop`, `opf`, …), so `<x:title xmlns:x="http://purl.org/dc/elements/1.1/">` reads as
//! `dc:title` whatever prefix the file chose.

/// Largest XML text parsed (bytes).
pub const MAX_XML_BYTES: usize = 16 * 1024 * 1024;
/// Deepest element nesting accepted.
pub const MAX_DEPTH: usize = 64;
/// Most elements in one document.
pub const MAX_NODES: usize = 400_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    /// Canonical qualified name (`dc:title`), or the name as written when its namespace is unknown.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    /// The element's own text (character data directly inside it, CDATA included).
    pub text: String,
    /// The part of `text` before the first child element (mixed content in order).
    pub lead: String,
    /// The character data after this element's end, before its next sibling (in its parent).
    pub tail: String,
}

impl Node {
    /// The part of the name after any prefix.
    pub fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    /// An attribute by its local name, whatever its prefix.
    pub fn attr_local(&self, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.rsplit(':').next() == Some(local))
            .map(|(_, v)| v.as_str())
    }
    /// All text inside this element, children included, in order.
    pub fn all_text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }
    fn collect_text(&self, out: &mut String) {
        out.push_str(&self.text);
        for c in &self.children {
            c.collect_text(out);
        }
    }
    /// All text inside this element in document order (mixed content such as
    /// `a <b>b</b> c` reads "a b c"); `skip` names elements whose content is left out (their
    /// tail is kept).
    pub fn ordered_text(&self, skip: &[&str]) -> String {
        let mut s = String::new();
        self.ordered_into(&mut s, skip);
        s
    }
    fn ordered_into(&self, out: &mut String, skip: &[&str]) {
        if skip.contains(&self.name.as_str()) {
            return;
        }
        out.push_str(&self.lead);
        for c in &self.children {
            c.ordered_into(out, skip);
            out.push_str(&c.tail);
        }
    }
    /// Every descendant (depth first, this node included) whose name matches.
    pub fn find_all<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        if self.name == name {
            out.push(self);
        }
        for c in &self.children {
            c.find_all(name, out);
        }
    }
    pub fn first(&self, name: &str) -> Option<&Node> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.first(name))
    }
    /// Visit every node depth first.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }
}

/// Namespaces Folio reads, by URI, and the prefix it gives them.
const KNOWN: &[(&str, &str)] = &[
    ("http://purl.org/dc/elements/1.1/", "dc"),
    // OpenDocument (ODF 1.0–1.3 keep the 1.0 namespace names).
    ("urn:oasis:names:tc:opendocument:xmlns:office:1.0", "office"),
    ("urn:oasis:names:tc:opendocument:xmlns:text:1.0", "text"),
    ("urn:oasis:names:tc:opendocument:xmlns:meta:1.0", "meta"),
    ("urn:oasis:names:tc:opendocument:xmlns:drawing:1.0", "draw"),
    ("urn:oasis:names:tc:opendocument:xmlns:table:1.0", "table"),
    ("http://purl.org/dc/terms/", "dcterms"),
    (
        "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
        "cp",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
        "ep",
    ),
    ("http://prismstandard.org/namespaces/basic/2.0/", "prism"),
    ("http://prismstandard.org/namespaces/basic/2.1/", "prism"),
    ("http://prismstandard.org/namespaces/basic/3.0/", "prism"),
    ("http://prismstandard.org/namespaces/basic/1.2/", "prism"),
    ("http://ns.adobe.com/xap/1.0/", "xmp"),
    ("http://ns.adobe.com/xap/1.0/rights/", "xmpRights"),
    ("http://ns.adobe.com/pdf/1.3/", "pdf"),
    ("http://ns.adobe.com/pdfx/1.3/", "pdfx"),
    ("http://ns.adobe.com/photoshop/1.0/", "photoshop"),
    ("http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/", "Iptc4xmpCore"),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf"),
    ("adobe:ns:meta/", "x"),
    ("http://www.idpf.org/2007/opf", "opf"),
    ("urn:oasis:names:tc:opendocument:xmlns:container", "ctr"),
    ("http://www.w3.org/1999/xhtml", "xhtml"),
    (
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "w",
    ),
    ("http://schemas.openxmlformats.org/drawingml/2006/main", "a"),
    ("http://schemas.openxmlformats.org/presentationml/2006/main", "p"),
    ("http://schemas.openxmlformats.org/spreadsheetml/2006/main", "s"),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "r",
    ),
    ("http://www.w3.org/XML/1998/namespace", "xml"),
];

fn canonical(uri: &str) -> Option<&'static str> {
    KNOWN.iter().find(|(u, _)| *u == uri).map(|(_, p)| *p)
}

/// Decode the predefined entities and numeric references; anything else stays as written.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => numeric_ref(name),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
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

pub(crate) fn numeric_ref(name: &str) -> Option<char> {
    let n = if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        u32::from_str_radix(h, 16).ok()?
    } else {
        name.strip_prefix('#')?.parse().ok()?
    };
    char::from_u32(n).filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\r'))
}

struct Open {
    node: Node,
    raw_name: String,
    scope: Vec<(String, String)>,
}

/// Parse a document into its root element. Errors are short sentences; nothing is repaired
/// beyond tolerating unclosed elements at the end of input.
pub fn parse(src: &str) -> Result<Node, String> {
    if src.len() > MAX_XML_BYTES {
        return Err("This XML part is larger than Folio reads.".into());
    }
    let b = src.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<Open> = vec![Open {
        node: Node::default(),
        raw_name: String::new(),
        scope: vec![("xml".into(), "http://www.w3.org/XML/1998/namespace".into())],
    }];
    let mut nodes = 0usize;
    while i < b.len() {
        if b[i] != b'<' {
            let end = src[i..].find('<').map_or(b.len(), |n| i + n);
            let text = unescape(&src[i..end]);
            if let Some(top) = stack.last_mut() {
                top.node.text.push_str(&text);
                match top.node.children.last_mut() {
                    Some(c) => c.tail.push_str(&text),
                    None => top.node.lead.push_str(&text),
                }
            }
            i = end;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").map_or(rest.len(), |n| n + 3);
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").unwrap_or(rest.len());
            if let Some(top) = stack.last_mut() {
                let cdata = &rest[9..end.max(9)];
                top.node.text.push_str(cdata);
                match top.node.children.last_mut() {
                    Some(c) => c.tail.push_str(cdata),
                    None => top.node.lead.push_str(cdata),
                }
            }
            i += (end + 3).min(rest.len());
        } else if rest.starts_with("<!") {
            // DOCTYPE (with any internal subset) and other declarations: skipped, never used.
            i += skip_declaration(rest);
        } else if rest.starts_with("<?") {
            i += rest.find("?>").map_or(rest.len(), |n| n + 2);
        } else if rest.starts_with("</") {
            let end = rest.find('>').unwrap_or(rest.len());
            let name = rest[2..end].trim();
            i += (end + 1).min(rest.len());
            // Close up to the matching element (tolerating unclosed children).
            if let Some(pos) = stack.iter().rposition(|o| o.raw_name == name) {
                if pos == 0 {
                    continue;
                }
                while stack.len() > pos {
                    close(&mut stack);
                }
            }
        } else {
            let (raw_name, attrs, self_closing, used) = read_tag(rest)?;
            i += used;
            nodes += 1;
            if nodes > MAX_NODES {
                return Err("This XML part has more elements than Folio reads.".into());
            }
            if stack.len() > MAX_DEPTH {
                return Err("This XML part is nested more deeply than Folio reads.".into());
            }
            let mut scope = stack.last().map(|o| o.scope.clone()).unwrap_or_default();
            for (k, v) in &attrs {
                if k == "xmlns" {
                    scope.push((String::new(), v.clone()));
                } else if let Some(p) = k.strip_prefix("xmlns:") {
                    scope.push((p.to_string(), v.clone()));
                }
            }
            let resolve = |q: &str, is_attr: bool| -> String {
                let (prefix, local) = match q.split_once(':') {
                    Some((p, l)) => (p, l),
                    None if is_attr => return q.to_string(),
                    None => ("", q),
                };
                let uri = scope
                    .iter()
                    .rev()
                    .find(|(p, _)| p == prefix)
                    .map(|(_, u)| u.as_str());
                match uri.and_then(canonical) {
                    Some(c) => format!("{c}:{local}"),
                    None => q.to_string(),
                }
            };
            let node = Node {
                name: resolve(&raw_name, false),
                attrs: attrs
                    .iter()
                    .filter(|(k, _)| k != "xmlns" && !k.starts_with("xmlns:"))
                    .map(|(k, v)| (resolve(k, true), v.clone()))
                    .collect(),
                children: Vec::new(),
                text: String::new(),
                lead: String::new(),
                tail: String::new(),
            };
            stack.push(Open {
                node,
                raw_name,
                scope,
            });
            if self_closing {
                close(&mut stack);
            }
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    let root = stack.pop().map(|o| o.node).unwrap_or_default();
    root.children
        .into_iter()
        .next()
        .ok_or_else(|| "This XML part has no elements.".to_string())
}

fn close(stack: &mut Vec<Open>) {
    if let Some(done) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.node.children.push(done.node);
        }
    }
}

/// Length of a `<!…>` declaration, internal subset (`[ … ]`) included.
fn skip_declaration(rest: &str) -> usize {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (n, c) in rest.char_indices().skip(2) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => depth -= 1,
            (None, '>') if depth <= 0 => return n + 1,
            _ => {}
        }
    }
    rest.len()
}

type Tag = (String, Vec<(String, String)>, bool, usize);

/// Read `<name a="v" …>` or `<name …/>`; returns name, attributes, self-closing and length.
fn read_tag(rest: &str) -> Result<Tag, String> {
    let b = rest.as_bytes();
    let mut i = 1;
    let start = i;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let name = rest[start..i].to_string();
    if name.is_empty() {
        return Err("This XML part is not well formed.".into());
    }
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return Ok((name, attrs, false, b.len()));
        }
        if b[i] == b'>' {
            return Ok((name, attrs, false, i + 1));
        }
        if b[i] == b'/' {
            let close = rest[i..].find('>').map_or(b.len(), |n| i + n + 1);
            return Ok((name, attrs, true, close));
        }
        let ks = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
            i += 1;
        }
        let key = rest[ks..i].to_string();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let vs = i + 1;
                let ve = rest[vs..].find(q as char).map_or(b.len(), |n| vs + n);
                attrs.push((key, unescape(&rest[vs..ve])));
                i = (ve + 1).min(b.len());
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                attrs.push((key, unescape(&rest[vs..i])));
            }
        } else if !key.is_empty() {
            attrs.push((key, String::new()));
        } else {
            i += 1;
        }
        if attrs.len() > 1_000 {
            return Err("This XML element has more attributes than Folio reads.".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve_to_known_namespaces_and_entities_stay_unexpanded() {
        let x = r#"<?xml version="1.0"?>
<!DOCTYPE r [ <!ENTITY xxe SYSTEM "file:///etc/passwd"> <!ENTITY big "aaaa"> ]>
<r xmlns:q="http://purl.org/dc/elements/1.1/"><q:title>A &amp; B &xxe; &big; &#233;</q:title><![CDATA[<raw>]]></r>"#;
        let n = parse(x).expect("parse");
        let t = n.first("dc:title").expect("title");
        assert_eq!(t.text, "A & B &xxe; &big; é");
        assert_eq!(n.text, "<raw>");
    }

    #[test]
    fn deep_and_huge_documents_are_refused() {
        let deep = "<a>".repeat(MAX_DEPTH + 5);
        assert!(parse(&deep).expect_err("deep").contains("nested"));
        let many = format!("<r>{}</r>", "<b/>".repeat(MAX_NODES + 1));
        assert!(parse(&many).expect_err("many").contains("more elements"));
    }
}
