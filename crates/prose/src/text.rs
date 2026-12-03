//! Reading a passage: tokens, sentences, quotations and UTF-16 offsets. Deterministic and
//! dependency-free; every rule works on what this module finds.

/// A citation in the editor (one character in the passage text).
pub const CITE: char = '\u{E000}';
/// A footnote in the editor (one character in the passage text).
pub const NOTE: char = '\u{E001}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tk {
    Word,
    Number,
    Punct(char),
    Space,
    Break,
    Cite,
    Note,
    /// A web address, e-mail address or DOI (never checked for spelling).
    Link,
}

#[derive(Debug, Clone, Copy)]
pub struct Tok {
    pub kind: Tk,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct Sentence {
    pub start: usize,
    pub end: usize,
    /// Token index range.
    pub t0: usize,
    pub t1: usize,
    pub words: usize,
    /// A citation or footnote in the sentence.
    pub cited: bool,
}

/// A quotation: `start`/`end` are the marks themselves (end exclusive, after the closing mark).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quote {
    pub start: usize,
    pub end: usize,
    pub open_char: char,
    pub close_char: char,
}

impl Quote {
    pub fn inner(&self) -> (usize, usize) {
        (self.start + 1, self.end.saturating_sub(1))
    }
}

pub struct Text {
    pub chars: Vec<char>,
    pub lower: Vec<char>,
    pub toks: Vec<Tok>,
    pub sentences: Vec<Sentence>,
    pub quotes: Vec<Quote>,
    /// Quotation marks with no partner: (position, mark).
    pub unmatched_quotes: Vec<(usize, char)>,
}

const ABBREVIATIONS: &[&str] = &[
    "e.g", "i.e", "et al", "al", "etc", "dr", "mr", "mrs", "ms", "prof", "vs", "p", "pp", "fig", "figs",
    "no", "nos", "vol", "vols", "ed", "eds", "ch", "cf", "approx", "ca", "st", "jr", "sr", "inc", "ltd",
    "co", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "para", "sec",
    "n.d", "u.s", "u.k", "a.m", "p.m", "ph.d", "trans", "rev", "est", "dept", "univ", "avg", "v",
];

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '\u{2019}' || c == '\''
}

impl Text {
    pub fn new(s: &str) -> Text {
        let chars: Vec<char> = s.chars().collect();
        let lower: Vec<char> = chars
            .iter()
            .map(|c| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        let toks = tokenize(&chars);
        let (quotes, unmatched_quotes) = quotes(&chars);
        let mut t = Text {
            chars,
            lower,
            toks,
            sentences: Vec::new(),
            quotes,
            unmatched_quotes,
        };
        t.sentences = sentences(&t);
        t
    }

    pub fn slice(&self, a: usize, b: usize) -> String {
        self.chars[a.min(self.chars.len())..b.min(self.chars.len())]
            .iter()
            .collect()
    }

    pub fn tok_str(&self, i: usize) -> String {
        let t = self.toks[i];
        self.slice(t.start, t.end)
    }

    pub fn tok_lower(&self, i: usize) -> String {
        let t = self.toks[i];
        self.lower[t.start..t.end]
            .iter()
            .map(|c| if *c == '\u{2019}' { '\'' } else { *c })
            .collect()
    }

    /// Index of the next token after `i` that is not a space (None at the end).
    pub fn next_solid(&self, i: usize) -> Option<usize> {
        (i + 1..self.toks.len()).find(|&j| !matches!(self.toks[j].kind, Tk::Space | Tk::Break))
    }

    pub fn prev_solid(&self, i: usize) -> Option<usize> {
        (0..i)
            .rev()
            .find(|&j| !matches!(self.toks[j].kind, Tk::Space | Tk::Break))
    }

    /// Word tokens (indices) of a sentence.
    pub fn words_of(&self, s: &Sentence) -> Vec<usize> {
        (s.t0..s.t1).filter(|&i| self.toks[i].kind == Tk::Word).collect()
    }

    /// Whether position `p` lies inside a quotation (between its marks).
    pub fn in_quote(&self, a: usize, b: usize) -> bool {
        self.quotes.iter().any(|q| {
            let (s, e) = q.inner();
            a < e && b > s
        })
    }

    /// Whether a range touches inline code (`…`) or inline mathematics ($…$, \(…\)) typed in
    /// the prose: neither is checked as English.
    pub fn in_code(&self, a: usize, b: usize) -> bool {
        let c = &self.chars;
        for open in ['`', '$'] {
            let mut start: Option<usize> = None;
            for (i, ch) in c.iter().enumerate() {
                if *ch != open || (open == '$' && i > 0 && c[i - 1] == '\\') {
                    continue;
                }
                match start {
                    None => start = Some(i),
                    Some(s) => {
                        if a < i + 1 && b > s {
                            return true;
                        }
                        start = None;
                    }
                }
            }
        }
        false
    }

    /// Find a lowercase phrase on word boundaries; returns char ranges.
    pub fn find_phrase(&self, phrase: &str) -> Vec<(usize, usize)> {
        let needle: Vec<char> = phrase.chars().collect();
        let mut out = Vec::new();
        if needle.is_empty() || needle.len() > self.lower.len() {
            return out;
        }
        let n = needle.len();
        let mut i = 0;
        while i + n <= self.lower.len() {
            if self.lower[i] == needle[0]
                && self.lower[i..i + n]
                    .iter()
                    .zip(&needle)
                    .all(|(a, b)| a == b || (*a == '\u{2019}' && *b == '\''))
            {
                let before_ok = i == 0 || !is_word_char(self.chars[i - 1]) && !self.chars[i - 1].is_numeric();
                let after_ok =
                    i + n == self.chars.len() || !is_word_char(self.chars[i + n]) && self.chars[i + n] != '-';
                if before_ok && after_ok {
                    out.push((i, i + n));
                    i += n;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    /// Whether token `i` begins its sentence (ignoring opening quotes and brackets).
    pub fn starts_sentence(&self, i: usize) -> bool {
        let Some(s) = self.sentences.iter().find(|s| i >= s.t0 && i < s.t1) else {
            return false;
        };
        (s.t0..i).all(|j| {
            matches!(
                self.toks[j].kind,
                Tk::Space | Tk::Break | Tk::Punct('"' | '\u{201C}' | '(' | '[' | '\u{2018}')
            )
        })
    }
}

fn tokenize(c: &[char]) -> Vec<Tok> {
    let mut out = Vec::new();
    let n = c.len();
    let mut i = 0;
    while i < n {
        let ch = c[i];
        let start = i;
        // Web addresses, DOIs and e-mail addresses are one token.
        if let Some(end) = link_at(c, i) {
            out.push(Tok {
                kind: Tk::Link,
                start,
                end,
            });
            i = end;
            continue;
        }
        let kind = if ch == CITE {
            i += 1;
            Tk::Cite
        } else if ch == NOTE {
            i += 1;
            Tk::Note
        } else if ch == '\n' {
            i += 1;
            Tk::Break
        } else if ch.is_whitespace() {
            while i < n && c[i].is_whitespace() && c[i] != '\n' {
                i += 1;
            }
            Tk::Space
        } else if ch.is_alphabetic() {
            i += 1;
            while i < n {
                let x = c[i];
                if x.is_alphanumeric() {
                    i += 1;
                } else if (x == '\'' || x == '\u{2019}' || x == '-' || x == '\u{2011}')
                    && i + 1 < n
                    && c[i + 1].is_alphanumeric()
                {
                    i += 2;
                } else {
                    break;
                }
            }
            Tk::Word
        } else if ch.is_ascii_digit() {
            i += 1;
            while i < n {
                let x = c[i];
                if x.is_ascii_digit() {
                    i += 1;
                } else if (x == ',' || x == '.') && i + 1 < n && c[i + 1].is_ascii_digit() {
                    i += 2;
                } else {
                    break;
                }
            }
            if i < n && c[i] == '%' {
                i += 1;
            }
            Tk::Number
        } else {
            i += 1;
            Tk::Punct(ch)
        };
        out.push(Tok { kind, start, end: i });
    }
    out
}

fn link_at(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && !c[i - 1].is_whitespace() && !matches!(c[i - 1], '(' | '<' | '[' | '"' | '\u{201C}') {
        return None;
    }
    let rest: String = c[i..c.len().min(i + 12)]
        .iter()
        .collect::<String>()
        .to_lowercase();
    let starts = ["http://", "https://", "ftp://", "www.", "doi:", "10."];
    let mut end = i;
    while end < c.len() && !c[end].is_whitespace() && !matches!(c[end], '<' | '>' | '"' | CITE | NOTE) {
        end += 1;
    }
    let token: String = c[i..end].iter().collect();
    let is_link = starts.iter().any(|s| rest.starts_with(s))
        && (!rest.starts_with("10.") || token.contains('/'))
        || (token.contains('@')
            && token.contains('.')
            && token.chars().next().is_some_and(char::is_alphanumeric));
    if !is_link {
        return None;
    }
    // Trailing sentence punctuation is not part of the address.
    while end > i && matches!(c[end - 1], '.' | ',' | ';' | ':' | ')' | ']' | '!' | '?') {
        end -= 1;
    }
    (end > i).then_some(end)
}

fn quotes(c: &[char]) -> (Vec<Quote>, Vec<(usize, char)>) {
    let mut out = Vec::new();
    let mut unmatched = Vec::new();
    let mut straight: Option<usize> = None;
    let mut curly: Vec<usize> = Vec::new();
    let mut single: Option<usize> = None;
    for (i, &ch) in c.iter().enumerate() {
        match ch {
            '"' => match straight.take() {
                Some(s) => out.push(Quote {
                    start: s,
                    end: i + 1,
                    open_char: '"',
                    close_char: '"',
                }),
                None => straight = Some(i),
            },
            '\u{201C}' => curly.push(i),
            '\u{201D}' => match curly.pop() {
                Some(s) => out.push(Quote {
                    start: s,
                    end: i + 1,
                    open_char: '\u{201C}',
                    close_char: '\u{201D}',
                }),
                None => unmatched.push((i, ch)),
            },
            // A left single quote opens a quotation only where a word could start.
            '\u{2018}'
                if (i == 0 || c[i - 1].is_whitespace() || matches!(c[i - 1], '(' | '\u{201C}' | '"'))
                    && single.is_none() =>
            {
                single = Some(i)
            }
            '\u{2019}' if single.is_some() && !c.get(i + 1).is_some_and(|x| x.is_alphabetic()) => {
                if let Some(s) = single.take() {
                    out.push(Quote {
                        start: s,
                        end: i + 1,
                        open_char: '\u{2018}',
                        close_char: '\u{2019}',
                    })
                }
            }
            _ => {}
        }
    }
    if let Some(s) = straight {
        unmatched.push((s, '"'));
    }
    for s in curly {
        unmatched.push((s, '\u{201C}'));
    }
    if let Some(s) = single {
        // A lone left single quote may be an apostrophe typed oddly; only report it when the text
        // has no other use for it (e.g. ‘90s): left alone.
        let _ = s;
    }
    out.sort_by_key(|q| q.start);
    unmatched.sort();
    (out, unmatched)
}

fn is_abbreviation(t: &Text, word_tok: usize) -> bool {
    let tok = t.toks[word_tok];
    let w: String = t.lower[tok.start..tok.end].iter().collect();
    // A single capital letter is an initial (J. Smith).
    if tok.end - tok.start == 1 && t.chars[tok.start].is_uppercase() {
        return true;
    }
    // Dotted forms: look back over "x.y" chains (e.g., i.e., U.S., Ph.D).
    let mut chain = w.clone();
    let mut j = word_tok;
    while j >= 2 && t.toks[j - 1].kind == Tk::Punct('.') && t.toks[j - 2].kind == Tk::Word {
        chain = format!("{}.{}", t.tok_lower(j - 2), chain);
        j -= 2;
    }
    if ABBREVIATIONS.contains(&chain.as_str()) {
        return true;
    }
    if ABBREVIATIONS.contains(&w.as_str()) {
        // "et al." — also "al." on its own after "et"
        return true;
    }
    false
}

fn sentences(t: &Text) -> Vec<Sentence> {
    let mut out = Vec::new();
    let n = t.toks.len();
    let mut s0 = 0;
    let mut i = 0;
    let close = |k: Tk| {
        matches!(
            k,
            Tk::Punct('"' | '\u{201D}' | '\u{2019}' | ')' | ']') | Tk::Cite | Tk::Note
        )
    };
    while i < n {
        let k = t.toks[i].kind;
        let ends = match k {
            Tk::Punct('.') => {
                let prev_abbrev = i > 0 && t.toks[i - 1].kind == Tk::Word && is_abbreviation(t, i - 1);
                // An ellipsis inside a sentence ("...") is not an end unless followed by a capital.
                !prev_abbrev
            }
            Tk::Punct('!' | '?' | '\u{2026}') => true,
            Tk::Break => true,
            _ => false,
        };
        if ends {
            let mut j = i + 1;
            while j < n && (close(t.toks[j].kind) || matches!(t.toks[j].kind, Tk::Punct('.' | '!' | '?'))) {
                j += 1;
            }
            // A real end is followed by a space and then something that can start a sentence, or the end.
            let at_end = j >= n
                || t.toks[j..]
                    .iter()
                    .all(|x| matches!(x.kind, Tk::Space | Tk::Break));
            let next_ok = at_end
                || k == Tk::Break
                || (t.toks[j].kind == Tk::Space || t.toks[j].kind == Tk::Break)
                    && t.next_solid(j).is_some_and(|m| {
                        let c = t.chars[t.toks[m].start];
                        // "(third column from the right)" after an abbreviation the list does
                        // not know continues the sentence.
                        let bracket_lower =
                            c == '(' && t.chars.get(t.toks[m].start + 1).is_some_and(|d| d.is_lowercase());
                        c.is_uppercase()
                            || c.is_ascii_digit()
                            || matches!(c, '"' | '\u{201C}' | '(' | '[' | '\u{2018}' | CITE) && !bracket_lower
                    });
            if next_ok {
                push_sentence(t, &mut out, s0, j);
                s0 = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if s0 < n {
        push_sentence(t, &mut out, s0, n);
    }
    out
}

fn push_sentence(t: &Text, out: &mut Vec<Sentence>, t0: usize, t1: usize) {
    // Trim spaces at both ends.
    let mut a = t0;
    while a < t1 && matches!(t.toks[a].kind, Tk::Space | Tk::Break) {
        a += 1;
    }
    let mut b = t1;
    while b > a && matches!(t.toks[b - 1].kind, Tk::Space | Tk::Break) {
        b -= 1;
    }
    if a >= b {
        return;
    }
    let words = (a..b)
        .filter(|&i| matches!(t.toks[i].kind, Tk::Word | Tk::Number))
        .count();
    let cited = (a..b).any(|i| matches!(t.toks[i].kind, Tk::Cite | Tk::Note));
    out.push(Sentence {
        start: t.toks[a].start,
        end: t.toks[b - 1].end,
        t0: a,
        t1: b,
        words,
        cited,
    });
}

/// Char index → UTF-16 offset table (length chars+1).
pub fn utf16_offsets(chars: &[char]) -> Vec<u32> {
    let mut v = Vec::with_capacity(chars.len() + 1);
    let mut o = 0u32;
    for c in chars {
        v.push(o);
        o += c.len_utf16() as u32;
    }
    v.push(o);
    v
}

/// Rough syllable count (for the grade level only).
pub fn syllables(word: &str) -> usize {
    let w: Vec<char> = word
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect();
    if w.is_empty() {
        return 0;
    }
    if w.len() <= 3 {
        return 1;
    }
    let vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let mut count = 0;
    let mut prev = false;
    for &c in &w {
        let v = vowel(c);
        if v && !prev {
            count += 1;
        }
        prev = v;
    }
    if w.ends_with(&['e']) && !w.ends_with(&['l', 'e']) && count > 1 {
        count -= 1;
    }
    if (w.ends_with(&['e', 'd']) || w.ends_with(&['e', 's'])) && count > 1 && w.len() > 4 {
        let before = w[w.len() - 3];
        if !matches!(before, 't' | 'd' | 's' | 'x' | 'z' | 'c' | 'g') {
            count -= 1;
        }
    }
    count.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_skip_abbreviations_and_initials() {
        let t = Text::new("Smith et al. found it, e.g., in J. Doe's data. The U.S. economy grew. Next one!");
        let s: Vec<String> = t.sentences.iter().map(|s| t.slice(s.start, s.end)).collect();
        assert_eq!(
            s,
            vec![
                "Smith et al. found it, e.g., in J. Doe's data.",
                "The U.S. economy grew.",
                "Next one!"
            ]
        );
    }

    #[test]
    fn quotes_and_citations() {
        let t =
            Text::new("She wrote \u{201C}a quoted line\u{201D} \u{E000}. Then \"another\" one and \"open");
        assert_eq!(t.quotes.len(), 2);
        assert_eq!(t.unmatched_quotes.len(), 1);
        assert!(t.sentences[0].cited);
        assert!(!t.sentences[1].cited);
    }

    #[test]
    fn links_are_single_tokens() {
        let t = Text::new("See https://doi.org/10.1000/xyz. Mail a.b@uni.edu now.");
        let links: Vec<String> = t
            .toks
            .iter()
            .filter(|k| k.kind == Tk::Link)
            .map(|k| t.slice(k.start, k.end))
            .collect();
        assert_eq!(links, vec!["https://doi.org/10.1000/xyz", "a.b@uni.edu"]);
    }

    #[test]
    fn utf16() {
        let c: Vec<char> = "a😀b".chars().collect();
        assert_eq!(utf16_offsets(&c), vec![0, 1, 3, 4]);
    }
}
