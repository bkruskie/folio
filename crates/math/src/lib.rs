//! # math — equations for Folio's paper
//!
//! The paper stores every equation as the LaTeX the student typed (the editor previews it with
//! KaTeX). Exports need it in other forms: Word wants Office Math (OMML), the web wants MathML
//! and the PDF needs it drawn. This crate reads the LaTeX **once** into a tree ([`parse`]) and
//! writes that tree three ways:
//!
//! * [`mathml`]: Presentation MathML, with the LaTeX kept as an annotation.
//! * [`omml`]: Office Math Markup Language, the native equation format of Word.
//! * [`layout`]: boxes of positioned glyphs and rules for the PDF, from the font metrics the
//!   caller supplies (the PDF writer uses the KaTeX fonts, SIL OFL 1.1).
//!
//! The subset is what students write in papers: letters and numbers, Greek, operators and
//! relations, fractions, roots, sub- and superscripts, sums, integrals and limits, `\left…\right`
//! delimiters, accents, font commands (`\mathbf`, `\mathbb`, `\mathcal`, `\text`…), spacing and
//! the matrix family (`matrix`, `pmatrix`, `bmatrix`, `vmatrix`, `cases`, `aligned`, `array`).
//! Chemistry written the mhchem way (`\ce{…}`, [`chem`]) and numbers and SI units written the
//! siunitx way (`\SI`, `\qty`, `\num`, `\si`, `\unit`, `\ang`, [`units`]) are first turned
//! into that subset by [`expand`], so every writer prints them.
//! `\label{…}` and `\tag{…}` are read and returned, not drawn. Anything else is refused with the
//! command named ([`MathError`]), so an export can show the source instead of guessing.

pub mod chem;
mod layout;
mod mathml;
mod omml;
mod symbols;
pub mod units;

pub use layout::{layout, Face, GlyphInfo, Item, MathBox, Metrics};
pub use mathml::mathml;
pub use omml::omml;

/// How an atom is spaced against its neighbours (TeX's classes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Ord,
    /// A large operator or a function name (`\sum`, `\sin`).
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
}

/// The alphabet a letter is drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Letters italic, everything else upright (math's default).
    Normal,
    /// Upright (`\mathrm`, function names, digits).
    Upright,
    Italic,
    Bold,
    BoldItalic,
    DoubleStruck,
    Calligraphic,
    Fraktur,
    SansSerif,
    Monospace,
}

/// Alignment of a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColAlign {
    Left,
    Center,
    Right,
}

/// One part of an equation.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A symbol, letter, number or name: `text` as printed, its class and alphabet.
    Atom {
        text: String,
        class: Class,
        variant: Variant,
    },
    /// A sequence.
    Row(Vec<Node>),
    /// A fraction; `rule` is false for `\binom` (which is also wrapped in parentheses).
    Frac {
        num: Box<Node>,
        den: Box<Node>,
        rule: bool,
        style: Option<bool>,
    },
    Sqrt {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    /// Sub- and superscripts. `limits`: placed under and over (sums and limits in display).
    Scripts {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
        limits: bool,
    },
    /// A large operator (`∑`, `∫`). `limits`: its scripts go under and over in display style.
    BigOp { text: String, limits: bool },
    /// `\left( … \right)`: the delimiters grow with the body. Empty string = `\left.`.
    Delimited {
        open: String,
        close: String,
        body: Box<Node>,
    },
    /// A fixed-size delimiter (`\big(`): scale 1 to 4.
    BigDelim { text: String, size: u8, class: Class },
    /// An accent over (or a line under) the body: `\hat`, `\vec`, `\overline`, `\underline`.
    Accent { accent: Accent, body: Box<Node> },
    /// Upright text (`\text{…}`).
    Text(String),
    /// Horizontal space in em (negative for `\!`).
    Space(f64),
    /// A matrix or an alignment.
    Table {
        rows: Vec<Vec<Node>>,
        align: Vec<ColAlign>,
        open: String,
        close: String,
        kind: TableKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableKind {
    Matrix,
    Cases,
    Aligned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    Hat,
    WideHat,
    Bar,
    Overline,
    Underline,
    Vec,
    Dot,
    Ddot,
    Tilde,
    WideTilde,
    Check,
    Breve,
    Acute,
    Grave,
}

impl Accent {
    /// The spacing accent character (MathML, PDF).
    pub fn spacing(self) -> &'static str {
        match self {
            Accent::Hat | Accent::WideHat => "^",
            Accent::Bar | Accent::Overline => "\u{AF}",
            Accent::Underline => "_",
            Accent::Vec => "\u{20D7}",
            Accent::Dot => "\u{2D9}",
            Accent::Ddot => "\u{A8}",
            Accent::Tilde | Accent::WideTilde => "~",
            Accent::Check => "\u{2C7}",
            Accent::Breve => "\u{2D8}",
            Accent::Acute => "\u{B4}",
            Accent::Grave => "`",
        }
    }
    /// The combining character (OMML `m:chr`).
    pub fn combining(self) -> &'static str {
        match self {
            Accent::Hat | Accent::WideHat => "\u{302}",
            Accent::Bar | Accent::Overline => "\u{305}",
            Accent::Underline => "\u{332}",
            Accent::Vec => "\u{20D7}",
            Accent::Dot => "\u{307}",
            Accent::Ddot => "\u{308}",
            Accent::Tilde | Accent::WideTilde => "\u{303}",
            Accent::Check => "\u{30C}",
            Accent::Breve => "\u{306}",
            Accent::Acute => "\u{301}",
            Accent::Grave => "\u{300}",
        }
    }
}

/// An equation read from LaTeX.
#[derive(Debug, Clone, PartialEq)]
pub struct Equation {
    pub root: Node,
    /// `\label{…}` written inside the equation, if any.
    pub label: Option<String>,
    /// `\tag{…}`: a number the student chose instead of the automatic one.
    pub tag: Option<String>,
}

/// Why LaTeX could not be read. `summary` names the problem in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathError {
    pub summary: String,
}

impl std::fmt::Display for MathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.summary)
    }
}
impl std::error::Error for MathError {}

fn err<T>(s: impl Into<String>) -> Result<T, MathError> {
    Err(MathError { summary: s.into() })
}

/// Longest LaTeX source read (an equation in a paper, not a book).
pub const MAX_SOURCE: usize = 8_000;
const MAX_DEPTH: usize = 60;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Cmd(String),
    Open,
    Close,
    Sup,
    Sub,
    Amp,
    Tilde,
    Prime,
    Char(char),
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                match it.peek() {
                    Some(n) if n.is_ascii_alphabetic() => {
                        while let Some(n) = it.peek() {
                            if n.is_ascii_alphabetic() {
                                name.push(*n);
                                it.next();
                            } else {
                                break;
                            }
                        }
                        // `\operatorname*` and friends.
                        if it.peek() == Some(&'*') {
                            name.push('*');
                            it.next();
                        }
                    }
                    Some(n) => {
                        name.push(*n);
                        it.next();
                    }
                    None => name.push('\\'),
                }
                out.push(Tok::Cmd(name));
            }
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '^' => out.push(Tok::Sup),
            '_' => out.push(Tok::Sub),
            '&' => out.push(Tok::Amp),
            '~' => out.push(Tok::Tilde),
            '\'' => out.push(Tok::Prime),
            '%' => {
                // A comment runs to the end of the line.
                for n in it.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
            }
            c => out.push(Tok::Char(c)),
        }
    }
    out
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
    label: Option<String>,
    tag: Option<String>,
}

/// Where a row stops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    End,
    Group,
    Right,
    Env,
}

/// Read LaTeX math (without the surrounding `$`) into an [`Equation`].
pub fn parse(latex: &str) -> Result<Equation, MathError> {
    if latex.len() > MAX_SOURCE {
        return err("The equation is longer than 8,000 characters.");
    }
    let expanded = expand(latex)?;
    let mut p = Parser {
        toks: tokenize(&expanded),
        at: 0,
        depth: 0,
        label: None,
        tag: None,
    };
    let (root, _) = p.row(Stop::End)?;
    Ok(Equation {
        root,
        label: p.label,
        tag: p.tag,
    })
}

/// Longest LaTeX after chemistry and units are expanded.
const MAX_EXPANDED: usize = 32_000;

/// Commands written the mhchem and siunitx way, replaced by the plain LaTeX they stand for:
/// `\ce{…}` and `\pu{…}` (mhchem), `\SI`/`\qty`, `\num`, `\si`/`\unit`, `\ang`
/// (siunitx; an `[options]` argument is skipped). Everything else is left as written. The
/// editor's preview does exactly this too (`ui/src/app/paper/sciTex.ts`).
pub fn expand(latex: &str) -> Result<String, MathError> {
    if !latex.contains('\\') {
        return Ok(latex.to_string());
    }
    let s: Vec<char> = latex.chars().collect();
    let mut out = String::with_capacity(latex.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] != '\\' {
            out.push(s[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < s.len() && s[j].is_ascii_alphabetic() {
            j += 1;
        }
        if j == i + 1 {
            // `\\`, `\{`…: copied as they are (two characters).
            out.extend(&s[i..(i + 2).min(s.len())]);
            i += 2;
            continue;
        }
        let name: String = s[i + 1..j].iter().collect();
        let args = match name.as_str() {
            "ce" | "pu" | "num" | "si" | "unit" | "ang" => 1,
            "SI" | "qty" => 2,
            _ => 0,
        };
        if args == 0 {
            out.extend(&s[i..j]);
            i = j;
            continue;
        }
        let mut k = skip_spaces_at(&s, j);
        if s.get(k) == Some(&'[') {
            while k < s.len() && s[k] != ']' {
                k += 1;
            }
            k = skip_spaces_at(&s, k + 1);
        }
        let mut got: Vec<String> = Vec::new();
        for _ in 0..args {
            k = skip_spaces_at(&s, k);
            let Some((a, next)) = group_at(&s, k) else {
                return err(format!("\\{name} needs its argument in braces."));
            };
            got.push(a);
            k = next;
        }
        let tex = match name.as_str() {
            "ce" => chem::ce(&got[0]),
            "pu" => {
                // A physical unit in mhchem: "123 kJ/mol".
                let t = got[0].trim();
                match t.split_once(' ') {
                    Some((n, u)) if n.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-') => {
                        units::quantity(n, u)?
                    }
                    _ => units::unit(t)?.tex,
                }
            }
            "num" => units::num(&got[0])?,
            "si" | "unit" => units::unit(&got[0])?.tex,
            "ang" => units::ang(&got[0])?,
            _ => units::quantity(&got[0], &got[1])?,
        };
        // Braced, so a following ^ or _ applies to the whole.
        out.push('{');
        out.push_str(&tex);
        out.push('}');
        if out.len() > MAX_EXPANDED {
            return err("The equation is too long once its chemistry and units are written out.");
        }
        i = k;
    }
    Ok(out)
}

fn skip_spaces_at(s: &[char], mut i: usize) -> usize {
    while i < s.len() && s[i].is_whitespace() {
        i += 1;
    }
    i
}

/// The content of the braced group at `i` (nested braces kept) and the index after it.
fn group_at(s: &[char], i: usize) -> Option<(String, usize)> {
    if s.get(i) != Some(&'{') {
        return None;
    }
    let mut depth = 0;
    let mut j = i;
    while j < s.len() {
        match s[j] {
            '\\' => {
                j += 2;
                continue;
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((s[i + 1..j].iter().collect(), j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Whether the exporter can read this LaTeX; `Err` names what it cannot.
pub fn check(latex: &str) -> Result<(), MathError> {
    parse(latex).map(|_| ())
}

fn row_of(mut v: Vec<Node>) -> Node {
    if v.len() == 1 {
        v.pop().unwrap_or(Node::Row(Vec::new()))
    } else {
        Node::Row(v)
    }
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }
    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(Tok::Char(c)) if c.is_whitespace()) {
            self.at += 1;
        }
    }

    /// Read until the stop; returns the row and, for `Stop::Right`, the closing delimiter.
    fn row(&mut self, stop: Stop) -> Result<(Node, Option<String>), MathError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return err("The equation is nested too deeply.");
        }
        let mut items: Vec<Node> = Vec::new();
        let mut closing = None;
        loop {
            self.skip_spaces();
            let Some(t) = self.peek().cloned() else {
                if stop == Stop::End {
                    break;
                }
                return err(match stop {
                    Stop::Group => "A { has no matching }.",
                    Stop::Right => "A \\left has no matching \\right.",
                    _ => "An environment has no \\end.",
                });
            };
            match t {
                Tok::Close => {
                    if stop == Stop::Group {
                        self.at += 1;
                        break;
                    }
                    return err("A } has no matching {.");
                }
                Tok::Cmd(ref c) if c == "right" => {
                    if stop != Stop::Right {
                        return err("A \\right has no matching \\left.");
                    }
                    self.at += 1;
                    closing = Some(self.delimiter()?);
                    break;
                }
                Tok::Cmd(ref c) if c == "end" || c == "\\" => {
                    if stop == Stop::Env {
                        break;
                    }
                    if c == "\\" {
                        // A line break outside an environment: nothing to break in an equation.
                        self.at += 1;
                        continue;
                    }
                    return err("An \\end has no matching \\begin.");
                }
                Tok::Amp => {
                    if stop == Stop::Env {
                        break;
                    }
                    return err("& is only used inside a matrix or an alignment.");
                }
                Tok::Sup | Tok::Sub | Tok::Prime => {
                    let base = items.pop().unwrap_or(Node::Row(Vec::new()));
                    let s = self.scripts(base)?;
                    items.push(s);
                }
                _ => {
                    if let Some(n) = self.atom()? {
                        items.push(n);
                    }
                }
            }
        }
        self.depth -= 1;
        Ok((row_of(items), closing))
    }

    /// Scripts after a base: `^x`, `_x`, `'`, in any order, once each.
    fn scripts(&mut self, base: Node) -> Result<Node, MathError> {
        let (mut base, mut sub, mut sup, mut limits) = match base {
            Node::Scripts {
                base,
                sub,
                sup,
                limits,
            } => (*base, sub.map(|b| *b), sup.map(|b| *b), limits),
            Node::BigOp { ref text, limits } => (
                Node::BigOp {
                    text: text.clone(),
                    limits,
                },
                None,
                None,
                limits,
            ),
            b => (b, None, None, false),
        };
        let mut primes = 0usize;
        loop {
            self.skip_spaces();
            match self.peek() {
                Some(Tok::Prime) => {
                    self.at += 1;
                    primes += 1;
                }
                Some(Tok::Sup) => {
                    self.at += 1;
                    if sup.is_some() {
                        return err("Double superscript: use braces, as in x^{ab}.");
                    }
                    let arg = self.argument()?;
                    sup = Some(arg);
                }
                Some(Tok::Sub) => {
                    self.at += 1;
                    if sub.is_some() {
                        return err("Double subscript: use braces, as in x_{ab}.");
                    }
                    sub = Some(self.argument()?);
                }
                Some(Tok::Cmd(c)) if c == "limits" || c == "nolimits" => {
                    limits = c == "limits";
                    self.at += 1;
                }
                _ => break,
            }
        }
        if primes > 0 {
            let p = Node::Atom {
                text: "\u{2032}".repeat(primes),
                class: Class::Ord,
                variant: Variant::Upright,
            };
            sup = Some(match sup {
                Some(s) => Node::Row(vec![p, s]),
                None => p,
            });
        }
        if let Node::BigOp { limits: l, .. } = &mut base {
            *l = limits;
        }
        Ok(Node::Scripts {
            base: Box::new(base),
            sub: sub.map(Box::new),
            sup: sup.map(Box::new),
            limits,
        })
    }

    /// One argument: a group `{…}`, a command or a single character.
    fn argument(&mut self) -> Result<Node, MathError> {
        self.skip_spaces();
        match self.peek() {
            None => err("Something is missing after ^, _ or a command."),
            Some(Tok::Open) => {
                self.at += 1;
                Ok(self.row(Stop::Group)?.0)
            }
            Some(Tok::Close) => err("Something is missing before a }."),
            _ => Ok(self.atom()?.unwrap_or(Node::Row(Vec::new()))),
        }
    }

    /// The raw text of a `{…}` group (for `\text`, `\label`, environment names).
    fn raw_group(&mut self) -> Result<String, MathError> {
        self.skip_spaces();
        if self.next() != Some(Tok::Open) {
            return err("A { was expected.");
        }
        let mut s = String::new();
        let mut depth = 1;
        loop {
            match self.next() {
                None => return err("A { has no matching }."),
                Some(Tok::Open) => {
                    depth += 1;
                    s.push('{');
                }
                Some(Tok::Close) => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    s.push('}');
                }
                Some(Tok::Char(c)) => s.push(c),
                Some(Tok::Cmd(c)) => match c.as_str() {
                    "{" | "}" | "$" | "%" | "&" | "#" | "_" => s.push_str(&c),
                    " " => s.push(' '),
                    "," | ";" | ":" | "quad" => s.push(' '),
                    "\\" => s.push(' '),
                    other => {
                        s.push('\\');
                        s.push_str(other);
                    }
                },
                Some(Tok::Sup) => s.push('^'),
                Some(Tok::Sub) => s.push('_'),
                Some(Tok::Amp) => s.push('&'),
                Some(Tok::Tilde) => s.push('\u{A0}'),
                Some(Tok::Prime) => s.push('\''),
            }
        }
        Ok(s)
    }

    /// An optional `[…]` argument.
    fn optional(&mut self) -> Result<Option<Node>, MathError> {
        self.skip_spaces();
        if self.peek() != Some(&Tok::Char('[')) {
            return Ok(None);
        }
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip_spaces();
            match self.peek() {
                None => return err("A [ has no matching ]."),
                Some(Tok::Char(']')) => {
                    self.at += 1;
                    break;
                }
                Some(Tok::Sup | Tok::Sub | Tok::Prime) => {
                    let base = items.pop().unwrap_or(Node::Row(Vec::new()));
                    items.push(self.scripts(base)?);
                }
                _ => {
                    if let Some(n) = self.atom()? {
                        items.push(n);
                    }
                }
            }
        }
        Ok(Some(row_of(items)))
    }

    /// A delimiter after `\left`, `\right` or `\big`: "" for `.`.
    fn delimiter(&mut self) -> Result<String, MathError> {
        self.skip_spaces();
        match self.next() {
            Some(Tok::Char('.')) => Ok(String::new()),
            Some(Tok::Char(c)) if "()[]|/<>".contains(c) => Ok(match c {
                '<' => "\u{27E8}".into(),
                '>' => "\u{27E9}".into(),
                c => c.to_string(),
            }),
            Some(Tok::Cmd(c)) => match symbols::delimiter(&c) {
                Some(d) => Ok(d.to_string()),
                None => err(format!("\\{c} cannot be used as a delimiter.")),
            },
            _ => err("A delimiter such as ( or \\{ was expected."),
        }
    }

    fn font_group(&mut self, v: Variant) -> Result<Node, MathError> {
        let n = self.argument()?;
        Ok(with_variant(n, v))
    }

    /// One atom (or structure). `None` for things that print nothing (`\label`).
    fn atom(&mut self) -> Result<Option<Node>, MathError> {
        let Some(t) = self.next() else {
            return Ok(None);
        };
        Ok(Some(match t {
            Tok::Open => self.row(Stop::Group)?.0,
            Tok::Tilde => Node::Space(0.333),
            Tok::Char(c) => char_atom(c),
            Tok::Cmd(c) => return self.command(&c),
            Tok::Close | Tok::Sup | Tok::Sub | Tok::Amp | Tok::Prime => {
                return err("Unexpected character.");
            }
        }))
    }

    fn command(&mut self, c: &str) -> Result<Option<Node>, MathError> {
        if let Some((text, class)) = symbols::symbol(c) {
            return Ok(Some(Node::Atom {
                text: text.to_string(),
                class,
                variant: if class == Class::Ord && symbols::is_greek_lower(c) {
                    Variant::Normal
                } else {
                    Variant::Upright
                },
            }));
        }
        if let Some((text, limits)) = symbols::big_op(c) {
            return Ok(Some(Node::BigOp {
                text: text.to_string(),
                limits,
            }));
        }
        if let Some(limits) = symbols::function(c) {
            let atom = Node::Atom {
                text: c.to_string(),
                class: Class::Op,
                variant: Variant::Upright,
            };
            return Ok(Some(if limits {
                Node::Scripts {
                    base: Box::new(atom),
                    sub: None,
                    sup: None,
                    limits: true,
                }
            } else {
                atom
            }));
        }
        if let Some(em) = symbols::space(c) {
            return Ok(Some(Node::Space(em)));
        }
        if let Some(a) = symbols::accent(c) {
            let body = self.argument()?;
            return Ok(Some(Node::Accent {
                accent: a,
                body: Box::new(body),
            }));
        }
        if let Some(v) = symbols::font(c) {
            return Ok(Some(self.font_group(v)?));
        }
        Ok(Some(match c {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let num = self.argument()?;
                let den = self.argument()?;
                Node::Frac {
                    num: Box::new(num),
                    den: Box::new(den),
                    rule: true,
                    style: match c {
                        "dfrac" | "cfrac" => Some(true),
                        "tfrac" => Some(false),
                        _ => None,
                    },
                }
            }
            "binom" | "dbinom" | "tbinom" => {
                let num = self.argument()?;
                let den = self.argument()?;
                Node::Delimited {
                    open: "(".into(),
                    close: ")".into(),
                    body: Box::new(Node::Frac {
                        num: Box::new(num),
                        den: Box::new(den),
                        rule: false,
                        style: match c {
                            "dbinom" => Some(true),
                            "tbinom" => Some(false),
                            _ => None,
                        },
                    }),
                }
            }
            "sqrt" => {
                let index = self.optional()?;
                let body = self.argument()?;
                Node::Sqrt {
                    index: index.map(Box::new),
                    body: Box::new(body),
                }
            }
            "left" => {
                let open = self.delimiter()?;
                let (body, close) = self.row(Stop::Right)?;
                Node::Delimited {
                    open,
                    close: close.unwrap_or_default(),
                    body: Box::new(body),
                }
            }
            "middle" => {
                let d = self.delimiter()?;
                Node::Atom {
                    text: d,
                    class: Class::Rel,
                    variant: Variant::Upright,
                }
            }
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "Bigl" | "biggl" | "Biggl" | "bigr" | "Bigr"
            | "biggr" | "Biggr" | "bigm" | "Bigm" | "biggm" | "Biggm" => {
                let size = match c.trim_end_matches(['l', 'r', 'm']) {
                    "big" => 1,
                    "Big" => 2,
                    "bigg" => 3,
                    _ => 4,
                };
                let text = self.delimiter()?;
                let class = if c.ends_with('l') {
                    Class::Open
                } else if c.ends_with('r') {
                    Class::Close
                } else if c.ends_with('m') {
                    Class::Rel
                } else {
                    Class::Ord
                };
                Node::BigDelim { text, size, class }
            }
            "text" | "textrm" | "textup" | "mbox" | "textnormal" => Node::Text(self.raw_group()?),
            "textbf" => with_variant(Node::Text(self.raw_group()?), Variant::Bold),
            "textit" | "emph" => with_variant(Node::Text(self.raw_group()?), Variant::Italic),
            "texttt" => with_variant(Node::Text(self.raw_group()?), Variant::Monospace),
            "textsf" => with_variant(Node::Text(self.raw_group()?), Variant::SansSerif),
            "operatorname" | "operatorname*" => {
                let name = self.raw_group()?;
                let atom = Node::Atom {
                    text: name,
                    class: Class::Op,
                    variant: Variant::Upright,
                };
                if c.ends_with('*') {
                    Node::Scripts {
                        base: Box::new(atom),
                        sub: None,
                        sup: None,
                        limits: true,
                    }
                } else {
                    atom
                }
            }
            "label" => {
                let l = self.raw_group()?;
                if self.label.is_some() {
                    return err("An equation can have one \\label.");
                }
                self.label = Some(l.trim().to_string());
                return Ok(None);
            }
            "tag" | "tag*" => {
                self.tag = Some(self.raw_group()?.trim().to_string());
                return Ok(None);
            }
            "nonumber" | "notag" | "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" => {
                return Ok(None);
            }
            "overset" | "stackrel" | "underset" => {
                let over = self.argument()?;
                let base = self.argument()?;
                let (sub, sup) = if c == "underset" {
                    (Some(Box::new(over)), None)
                } else {
                    (None, Some(Box::new(over)))
                };
                Node::Scripts {
                    base: Box::new(base),
                    sub,
                    sup,
                    limits: true,
                }
            }
            "overbrace" | "underbrace" => {
                let body = self.argument()?;
                Node::Accent {
                    accent: if c == "overbrace" {
                        Accent::Overline
                    } else {
                        Accent::Underline
                    },
                    body: Box::new(body),
                }
            }
            "not" => {
                // `\not=` and `\not\in`: the negated relation where Unicode has one.
                let n = self.atom()?;
                match n {
                    Some(Node::Atom { text, .. }) => Node::Atom {
                        text: symbols::negate(&text),
                        class: Class::Rel,
                        variant: Variant::Upright,
                    },
                    _ => return err("\\not must be followed by a relation such as = or \\in."),
                }
            }
            "begin" => self.environment()?,
            "{" | "}" | "|" | "#" | "%" | "$" | "&" | "_" => Node::Atom {
                text: match c {
                    "|" => "\u{2016}".into(),
                    o => o.into(),
                },
                class: match c {
                    "{" => Class::Open,
                    "}" => Class::Close,
                    _ => Class::Ord,
                },
                variant: Variant::Upright,
            },
            "\\" => return Ok(None),
            other => return err(format!("\\{other} is not supported in exports.")),
        }))
    }

    fn environment(&mut self) -> Result<Node, MathError> {
        let name = self.raw_group()?;
        let name = name.trim().to_string();
        let (open, close, kind) = match name.as_str() {
            "matrix" | "smallmatrix" | "array" => ("", "", TableKind::Matrix),
            "pmatrix" => ("(", ")", TableKind::Matrix),
            "bmatrix" => ("[", "]", TableKind::Matrix),
            "Bmatrix" => ("{", "}", TableKind::Matrix),
            "vmatrix" => ("|", "|", TableKind::Matrix),
            "Vmatrix" => ("\u{2016}", "\u{2016}", TableKind::Matrix),
            "cases" => ("{", "", TableKind::Cases),
            "aligned" | "align" | "align*" | "alignat" | "alignat*" | "split" | "gathered" | "gather"
            | "gather*" | "eqnarray" | "eqnarray*" => ("", "", TableKind::Aligned),
            other => return err(format!("The {other} environment is not supported in exports.")),
        };
        let mut spec: Option<Vec<ColAlign>> = None;
        if name == "array" {
            let s = self.raw_group()?;
            spec = Some(
                s.chars()
                    .filter_map(|c| match c {
                        'l' => Some(ColAlign::Left),
                        'c' => Some(ColAlign::Center),
                        'r' => Some(ColAlign::Right),
                        _ => None,
                    })
                    .collect(),
            );
        }
        if name.starts_with("alignat") {
            let _ = self.raw_group()?;
        }
        let mut rows: Vec<Vec<Node>> = Vec::new();
        let mut cur: Vec<Node> = Vec::new();
        loop {
            let (cell, _) = self.row(Stop::Env)?;
            cur.push(cell);
            match self.next() {
                Some(Tok::Amp) => {}
                Some(Tok::Cmd(c)) if c == "\\" => {
                    // An optional spacing argument after \\ is ignored.
                    rows.push(std::mem::take(&mut cur));
                    self.skip_spaces();
                    if self.peek() == Some(&Tok::Char('[')) {
                        while let Some(t) = self.next() {
                            if t == Tok::Char(']') {
                                break;
                            }
                        }
                    }
                }
                Some(Tok::Cmd(c)) if c == "end" => {
                    let end = self.raw_group()?;
                    if end.trim() != name {
                        return err(format!("\\begin{{{name}}} ends with \\end{{{}}}.", end.trim()));
                    }
                    rows.push(std::mem::take(&mut cur));
                    break;
                }
                _ => return err(format!("\\begin{{{name}}} has no \\end.")),
            }
        }
        // A trailing \\ leaves an empty last row.
        if rows.len() > 1
            && rows
                .last()
                .is_some_and(|r| r.len() == 1 && r[0] == Node::Row(Vec::new()))
        {
            rows.pop();
        }
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        let align = match (spec, kind) {
            (Some(s), _) => (0..cols)
                .map(|i| s.get(i).copied().unwrap_or(ColAlign::Center))
                .collect(),
            (None, TableKind::Cases) => vec![ColAlign::Left; cols],
            (None, TableKind::Aligned) => (0..cols)
                .map(|i| {
                    if name.starts_with("gather") {
                        ColAlign::Center
                    } else if i % 2 == 0 {
                        ColAlign::Right
                    } else {
                        ColAlign::Left
                    }
                })
                .collect(),
            (None, TableKind::Matrix) => vec![ColAlign::Center; cols],
        };
        Ok(Node::Table {
            rows,
            align,
            open: open.into(),
            close: close.into(),
            kind,
        })
    }
}

/// A plain character in math mode.
fn char_atom(c: char) -> Node {
    let (class, variant) = if c.is_ascii_digit() || c == '.' {
        (Class::Ord, Variant::Upright)
    } else if c.is_alphabetic() {
        (Class::Ord, Variant::Normal)
    } else {
        match c {
            '+' | '*' | '\u{2212}' | '\u{B7}' | '\u{D7}' => (Class::Bin, Variant::Upright),
            '-' => {
                return Node::Atom {
                    text: "\u{2212}".into(),
                    class: Class::Bin,
                    variant: Variant::Upright,
                }
            }
            '=' | '<' | '>' | ':' => (Class::Rel, Variant::Upright),
            ',' | ';' => (Class::Punct, Variant::Upright),
            '(' | '[' => (Class::Open, Variant::Upright),
            ')' | ']' => (Class::Close, Variant::Upright),
            '!' | '?' => (Class::Close, Variant::Upright),
            _ => (Class::Ord, Variant::Upright),
        }
    };
    Node::Atom {
        text: c.to_string(),
        class,
        variant,
    }
}

/// Apply an alphabet to every atom and text inside.
fn with_variant(n: Node, v: Variant) -> Node {
    match n {
        Node::Atom { text, class, variant } => Node::Atom {
            text,
            class,
            variant: match (variant, v) {
                // Digits and symbols stay upright under \mathit; letters change.
                (Variant::Upright, Variant::Italic) if class != Class::Ord => Variant::Upright,
                _ => v,
            },
        },
        Node::Row(items) => Node::Row(items.into_iter().map(|i| with_variant(i, v)).collect()),
        Node::Text(t) => match v {
            Variant::Upright | Variant::Normal => Node::Text(t),
            _ => Node::Row(
                // Styled text keeps its spaces: one atom per word, spaces between.
                t.split(' ')
                    .enumerate()
                    .flat_map(|(i, w)| {
                        let mut out = Vec::new();
                        if i > 0 {
                            out.push(Node::Space(0.25));
                        }
                        if !w.is_empty() {
                            out.push(Node::Atom {
                                text: w.into(),
                                class: Class::Ord,
                                variant: v,
                            });
                        }
                        out
                    })
                    .collect(),
            ),
        },
        Node::Frac {
            num,
            den,
            rule,
            style,
        } => Node::Frac {
            num: Box::new(with_variant(*num, v)),
            den: Box::new(with_variant(*den, v)),
            rule,
            style,
        },
        Node::Scripts {
            base,
            sub,
            sup,
            limits,
        } => Node::Scripts {
            base: Box::new(with_variant(*base, v)),
            sub: sub.map(|s| Box::new(with_variant(*s, v))),
            sup: sup.map(|s| Box::new(with_variant(*s, v))),
            limits,
        },
        Node::Accent { accent, body } => Node::Accent {
            accent,
            body: Box::new(with_variant(*body, v)),
        },
        Node::Sqrt { index, body } => Node::Sqrt {
            index,
            body: Box::new(with_variant(*body, v)),
        },
        Node::Delimited { open, close, body } => Node::Delimited {
            open,
            close,
            body: Box::new(with_variant(*body, v)),
        },
        other => other,
    }
}

/// The letters of an atom in the alphabet asked for, as Unicode (for text extraction and for
/// readers that ignore `mathvariant`): 𝐱 for bold, ℝ for double-struck, 𝑥 is left as x.
pub fn styled_unicode(text: &str, v: Variant) -> String {
    text.chars().map(|c| styled_char(c, v)).collect()
}

fn styled_char(c: char, v: Variant) -> char {
    let (upper, lower, digit): (u32, u32, Option<u32>) = match v {
        Variant::Bold => (0x1D400, 0x1D41A, Some(0x1D7CE)),
        Variant::DoubleStruck => (0x1D538, 0x1D552, Some(0x1D7D8)),
        Variant::Calligraphic => (0x1D49C, 0x1D4B6, None),
        Variant::Fraktur => (0x1D504, 0x1D51E, None),
        _ => return c,
    };
    // Letters that Unicode encoded earlier, in the Letterlike Symbols block.
    let hole = match (v, c) {
        (Variant::DoubleStruck, 'C') => Some('\u{2102}'),
        (Variant::DoubleStruck, 'H') => Some('\u{210D}'),
        (Variant::DoubleStruck, 'N') => Some('\u{2115}'),
        (Variant::DoubleStruck, 'P') => Some('\u{2119}'),
        (Variant::DoubleStruck, 'Q') => Some('\u{211A}'),
        (Variant::DoubleStruck, 'R') => Some('\u{211D}'),
        (Variant::DoubleStruck, 'Z') => Some('\u{2124}'),
        (Variant::Calligraphic, 'B') => Some('\u{212C}'),
        (Variant::Calligraphic, 'E') => Some('\u{2130}'),
        (Variant::Calligraphic, 'F') => Some('\u{2131}'),
        (Variant::Calligraphic, 'H') => Some('\u{210B}'),
        (Variant::Calligraphic, 'I') => Some('\u{2110}'),
        (Variant::Calligraphic, 'L') => Some('\u{2112}'),
        (Variant::Calligraphic, 'M') => Some('\u{2133}'),
        (Variant::Calligraphic, 'R') => Some('\u{211B}'),
        (Variant::Fraktur, 'C') => Some('\u{212D}'),
        (Variant::Fraktur, 'H') => Some('\u{210C}'),
        (Variant::Fraktur, 'I') => Some('\u{2111}'),
        (Variant::Fraktur, 'R') => Some('\u{211C}'),
        (Variant::Fraktur, 'Z') => Some('\u{2128}'),
        _ => None,
    };
    if let Some(h) = hole {
        return h;
    }
    let code = match c {
        'A'..='Z' => upper + (c as u32 - 'A' as u32),
        'a'..='z' => lower + (c as u32 - 'a' as u32),
        '0'..='9' => match digit {
            Some(d) => d + (c as u32 - '0' as u32),
            None => return c,
        },
        _ => return c,
    };
    char::from_u32(code).unwrap_or(c)
}

/// The equation as linear text for plain-text exports and search: the LaTeX source as typed.
pub fn linear(latex: &str) -> String {
    latex.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atoms(n: &Node, out: &mut Vec<String>) {
        match n {
            Node::Atom { text, .. } | Node::BigOp { text, .. } => out.push(text.clone()),
            Node::Text(t) => out.push(t.clone()),
            Node::Row(v) => v.iter().for_each(|x| atoms(x, out)),
            Node::Frac { num, den, .. } => {
                atoms(num, out);
                atoms(den, out);
            }
            Node::Sqrt { index, body } => {
                if let Some(i) = index {
                    atoms(i, out);
                }
                atoms(body, out);
            }
            Node::Scripts { base, sub, sup, .. } => {
                atoms(base, out);
                if let Some(s) = sub {
                    atoms(s, out);
                }
                if let Some(s) = sup {
                    atoms(s, out);
                }
            }
            Node::Delimited { open, close, body } => {
                out.push(open.clone());
                atoms(body, out);
                out.push(close.clone());
            }
            Node::Accent { body, .. } => atoms(body, out),
            Node::Table { rows, .. } => rows.iter().flatten().for_each(|c| atoms(c, out)),
            Node::BigDelim { text, .. } => out.push(text.clone()),
            Node::Space(_) => {}
        }
    }

    fn flat(s: &str) -> Vec<String> {
        let mut v = Vec::new();
        atoms(&parse(s).expect("parses").root, &mut v);
        v
    }

    #[test]
    fn everyday_equations_parse() {
        assert_eq!(flat("E = mc^2"), ["E", "=", "m", "c", "2"]);
        assert_eq!(flat(r"\frac{a}{b}"), ["a", "b"]);
        assert_eq!(flat(r"\alpha + \beta \leq \Gamma"), ["α", "+", "β", "≤", "Γ"]);
        assert_eq!(flat(r"\sum_{i=1}^{n} i"), ["∑", "i", "=", "1", "n", "i"]);
        assert_eq!(flat(r"\left( x \right]"), ["(", "x", "]"]);
        assert_eq!(flat(r"\mathbb{R}"), ["R"]);
        assert_eq!(flat(r"\text{if } x"), ["if ", "x"]);
        assert_eq!(flat(r"f'(x)"), ["f", "′", "(", "x", ")"]);
        assert_eq!(flat("a - b"), ["a", "−", "b"]);
        let e = parse(r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2} \label{eq:gauss}").expect("ok");
        assert_eq!(e.label.as_deref(), Some("eq:gauss"));
        let e = parse(r"\begin{pmatrix} 1 & 0 \\ 0 & 1 \end{pmatrix}").expect("ok");
        match e.root {
            Node::Table { rows, open, .. } => {
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].len(), 2);
                assert_eq!(open, "(");
            }
            other => panic!("{other:?}"),
        }
        let e = parse(r"f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}").expect("ok");
        assert!(matches!(e.root, Node::Row(_)));
        assert!(parse(r"x \tag{A1}").expect("tag").tag.as_deref() == Some("A1"));
    }

    #[test]
    fn what_cannot_be_read_is_named() {
        assert!(parse(r"\frac{a}").is_err());
        assert!(parse(r"x^2^3")
            .expect_err("double")
            .summary
            .contains("Double superscript"));
        assert!(parse(r"\left( x").is_err());
        assert!(parse("{x").is_err());
        assert!(parse("x}").is_err());
        assert!(parse(r"\foo x").expect_err("unknown").summary.contains("\\foo"));
        assert!(parse(r"\begin{tikzpicture}\end{tikzpicture}").is_err());
        assert!(parse(&"{".repeat(200)).is_err());
        assert!(parse(&"x".repeat(9000)).is_err());
    }

    #[test]
    fn styled_letters_have_their_unicode() {
        assert_eq!(styled_unicode("R", Variant::DoubleStruck), "ℝ");
        assert_eq!(styled_unicode("A", Variant::DoubleStruck), "𝔸");
        assert_eq!(styled_unicode("x", Variant::Bold), "𝐱");
        assert_eq!(styled_unicode("L", Variant::Calligraphic), "ℒ");
        assert_eq!(styled_unicode("x", Variant::Normal), "x");
    }
}
