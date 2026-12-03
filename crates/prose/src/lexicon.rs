//! Folio's own English lexicon: every word form of SCOWL's American and British (size 60) Hunspell
//! dictionaries, with WordNet's parts of speech and a coarse frequency score, built offline by
//! `data/build_lexicon.py` (licences in `data/`). Lookups, US/UK marks, word forms (lemmas,
//! participles) and spelling suggestions ranked by edit distance and frequency.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Part-of-speech bits a word form can have (from the lexicon).
pub mod tag {
    pub const NOUN: u16 = 1;
    pub const PLURAL: u16 = 1 << 1;
    pub const VERB: u16 = 1 << 2;
    pub const VERB_S: u16 = 1 << 3;
    pub const PAST: u16 = 1 << 4;
    pub const PART: u16 = 1 << 5;
    pub const ING: u16 = 1 << 6;
    pub const ADJ: u16 = 1 << 7;
    pub const COMPAR: u16 = 1 << 8;
    pub const SUPER: u16 = 1 << 9;
    pub const ADV: u16 = 1 << 10;
    pub const US: u16 = 1 << 12;
    pub const UK: u16 = 1 << 13;
    pub const RARE: u16 = 1 << 14;
    pub const NOMINAL: u16 = NOUN | PLURAL;
    pub const VERBAL: u16 = VERB | VERB_S | PAST | PART | ING;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Entry {
    /// Zipf frequency × 10 (0 = unknown).
    pub freq: u8,
    pub bits: u16,
}

impl Entry {
    pub fn has(&self, b: u16) -> bool {
        self.bits & b != 0
    }
}

pub struct Lexicon {
    forms: Vec<(Box<str>, Entry)>,
    exact: HashMap<Box<str>, u32>,
    /// Lower-case key → forms (for "The" at a sentence start, "NASA" written "Nasa"…).
    lower: HashMap<Box<str>, Vec<u32>>,
    /// Lower-case forms grouped by first letter (for suggestions): (form index, letters).
    by_initial: HashMap<char, Vec<Lowered>>,
}

/// A form's index and its lower-case letters.
type Lowered = (u32, Box<[char]>);

const DATA: &str = include_str!("../data/lexicon.tsv");

static LEXICON: OnceLock<Lexicon> = OnceLock::new();

pub fn get() -> &'static Lexicon {
    LEXICON.get_or_init(Lexicon::load)
}

fn parse_flags(s: &str) -> u16 {
    let mut b = 0;
    for c in s.chars() {
        b |= match c {
            'N' => tag::NOUN,
            'P' => tag::PLURAL,
            'V' => tag::VERB,
            'Z' => tag::VERB_S,
            'D' => tag::PAST,
            'E' => tag::PART,
            'G' => tag::ING,
            'J' => tag::ADJ,
            'C' => tag::COMPAR,
            'S' => tag::SUPER,
            'R' => tag::ADV,
            'u' => tag::US,
            'b' => tag::UK,
            'w' => tag::RARE,
            _ => 0,
        };
    }
    b
}

impl Lexicon {
    fn load() -> Lexicon {
        let mut forms = Vec::with_capacity(100_000);
        for line in DATA.lines() {
            let mut p = line.split('\t');
            let (Some(w), Some(f), fl) = (p.next(), p.next(), p.next().unwrap_or("")) else {
                continue;
            };
            let freq = f.parse::<u8>().unwrap_or(0);
            forms.push((
                Box::<str>::from(w),
                Entry {
                    freq,
                    bits: parse_flags(fl),
                },
            ));
        }
        let mut exact = HashMap::with_capacity(forms.len());
        let mut lower: HashMap<Box<str>, Vec<u32>> = HashMap::new();
        let mut by_initial: HashMap<char, Vec<Lowered>> = HashMap::new();
        for (i, (w, _)) in forms.iter().enumerate() {
            exact.insert(w.clone(), i as u32);
            if w.chars().any(char::is_uppercase) {
                lower.entry(w.to_lowercase().into()).or_default().push(i as u32);
            }
            let letters: Box<[char]> = w.chars().flat_map(char::to_lowercase).collect();
            if let Some(&c) = letters.first() {
                by_initial.entry(c).or_default().push((i as u32, letters));
            }
        }
        Lexicon {
            forms,
            exact,
            lower,
            by_initial,
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.forms.len()
    }

    /// The entry for exactly this form.
    pub fn exact(&self, w: &str) -> Option<Entry> {
        self.exact.get(w).map(|&i| self.forms[i as usize].1)
    }

    /// The entry as a reader would accept it: exact; a capitalised or upper-case form of a lower
    /// case word; an upper-case form of a name.
    pub fn lookup(&self, w: &str) -> Option<Entry> {
        if let Some(e) = self.exact(w) {
            return Some(e);
        }
        let first_upper = w.chars().next().is_some_and(char::is_uppercase);
        if !first_upper {
            return None;
        }
        let lw = w.to_lowercase();
        if let Some(e) = self.exact(&lw) {
            return Some(e);
        }
        let all_upper = w.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
        if all_upper {
            if let Some(v) = self.lower.get(lw.as_str()) {
                return v.first().map(|&i| self.forms[i as usize].1);
            }
        }
        None
    }

    /// Lower-case lookup: the merged parts of speech of every form spelt this way.
    pub fn bits_lower(&self, lw: &str) -> u16 {
        let mut b = self.exact(lw).map(|e| e.bits).unwrap_or(0);
        if let Some(v) = self.lower.get(lw) {
            for &i in v {
                b |= self.forms[i as usize].1.bits;
            }
        }
        b
    }

    /// Like [`Self::bits_lower`], without the parts of speech of all-capital forms ("LED", "IT"):
    /// for a word written in lower case.
    pub fn bits_lower_word(&self, lw: &str) -> u16 {
        let mut b = self.exact(lw).map(|e| e.bits).unwrap_or(0);
        if let Some(v) = self.lower.get(lw) {
            for &i in v {
                let (form, e) = &self.forms[i as usize];
                let acronym = form.chars().count() > 1
                    && form.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
                if !acronym {
                    b |= e.bits;
                }
            }
        }
        b
    }

    /// A capitalised form for a word typed in lower case ("bolivia" → "Bolivia").
    pub fn capitalised(&self, lw: &str) -> Option<&str> {
        self.lower
            .get(lw)
            .and_then(|v| v.first())
            .map(|&i| &*self.forms[i as usize].0)
    }

    /// Spelling suggestions for an unknown lower-case word: edit distance (insert, delete,
    /// substitute, swap) up to 2, nearest first, then the more frequent word. Rare words and words
    /// of the other variety of English are not offered.
    pub fn suggest(&self, lw: &str, uk: Option<bool>, max: usize) -> Vec<String> {
        let w: Vec<char> = lw.chars().collect();
        if w.len() < 2 || w.len() > 30 {
            return Vec::new();
        }
        let mut cands: HashMap<u32, u32> = HashMap::new();
        let mut consider = |i: u32, d: u32| {
            let e = cands.entry(i).or_insert(d);
            *e = (*e).min(d);
        };
        // Distance 1 by generating edits (also catches a wrong first letter).
        for e in edits1(&w) {
            if let Some(&i) = self.exact.get(e.as_str()) {
                consider(i, 1);
            }
            if let Some(v) = self.lower.get(e.as_str()) {
                for &i in v {
                    consider(i, 1);
                }
            }
        }
        // Distance up to 2 among words with the same first letter and a similar length.
        if let Some(list) = self.by_initial.get(&w[0]) {
            let mut rows = Rows::default();
            for (i, f) in list {
                if f.len() + 2 < w.len() || f.len() > w.len() + 2 {
                    continue;
                }
                if let Some(d) = rows.distance(&w, f, 2) {
                    if d > 0 {
                        consider(*i, d);
                    }
                }
            }
        }
        let mut ranked: Vec<(u32, i32, &str)> = cands
            .into_iter()
            .filter_map(|(i, d)| {
                let (f, e) = &self.forms[i as usize];
                if e.has(tag::RARE) || f.chars().count() < 2 {
                    return None;
                }
                match uk {
                    Some(true) if e.has(tag::US) => return None,
                    Some(false) if e.has(tag::UK) => return None,
                    _ => {}
                }
                // Same letters in another order, or one keyboard slip, reads as the closest.
                let sorted_same = {
                    let mut a: Vec<char> = f.to_lowercase().chars().collect();
                    let mut b = w.clone();
                    a.sort_unstable();
                    b.sort_unstable();
                    a == b
                };
                let score = i32::from(e.freq) + if sorted_same { 15 } else { 0 };
                Some((d, -score, &**f))
            })
            .collect();
        ranked.sort();
        let mut out: Vec<String> = Vec::new();
        for (_, _, f) in ranked {
            let s = f.to_string();
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&s)) {
                out.push(s);
            }
            if out.len() >= max {
                break;
            }
        }
        out
    }

    /// The base form of a verb form ("studied" → "study", "went" → "go"), if the lexicon knows it.
    pub fn verb_base(&self, lw: &str) -> Option<String> {
        if let Some((b, _, _)) = IRREGULAR
            .iter()
            .find(|(b, p, pp)| *p == lw || *pp == lw || *b == lw)
        {
            return Some(b.to_string());
        }
        let is_verb = |s: &str| self.exact(s).is_some_and(|e| e.has(tag::VERB));
        if is_verb(lw) {
            return Some(lw.to_string());
        }
        let mut cands: Vec<String> = Vec::new();
        for (suf, rep) in [
            ("ies", "y"),
            ("es", ""),
            ("s", ""),
            ("ied", "y"),
            ("ed", ""),
            ("ed", "e"),
            ("d", ""),
            ("ing", ""),
            ("ing", "e"),
        ] {
            if let Some(stem) = lw.strip_suffix(suf) {
                cands.push(format!("{stem}{rep}"));
                // "stopped" → "stop", "planning" → "plan"
                let c: Vec<char> = stem.chars().collect();
                if rep.is_empty() && c.len() >= 3 && c[c.len() - 1] == c[c.len() - 2] {
                    cands.push(c[..c.len() - 1].iter().collect());
                }
            }
        }
        cands.into_iter().find(|c| c.len() >= 2 && is_verb(c))
    }

    /// The plural of a singular noun, if the lexicon lists one ("study" → "studies",
    /// "analysis" → "analyses", "child" → "children").
    pub fn plural_of(&self, sg: &str) -> Option<String> {
        const IRREGULAR_PLURALS: &[(&str, &str)] = &[
            ("child", "children"),
            ("person", "people"),
            ("man", "men"),
            ("woman", "women"),
            ("foot", "feet"),
            ("tooth", "teeth"),
            ("mouse", "mice"),
            ("criterion", "criteria"),
            ("phenomenon", "phenomena"),
            ("analysis", "analyses"),
            ("hypothesis", "hypotheses"),
            ("thesis", "theses"),
            ("basis", "bases"),
            ("crisis", "crises"),
            ("axis", "axes"),
            ("diagnosis", "diagnoses"),
            ("appendix", "appendices"),
            ("index", "indices"),
            ("matrix", "matrices"),
            ("vertex", "vertices"),
            ("stimulus", "stimuli"),
            ("nucleus", "nuclei"),
            ("radius", "radii"),
            ("curriculum", "curricula"),
            ("medium", "media"),
            ("datum", "data"),
            ("life", "lives"),
            ("wife", "wives"),
            ("knife", "knives"),
            ("half", "halves"),
            ("leaf", "leaves"),
            ("shelf", "shelves"),
            ("self", "selves"),
            ("thief", "thieves"),
        ];
        if let Some((_, p)) = IRREGULAR_PLURALS.iter().find(|(s, _)| *s == sg) {
            return Some((*p).to_string());
        }
        let c: Vec<char> = sg.chars().collect();
        let n = c.len();
        let mut cands = Vec::new();
        if n >= 2 && c[n - 1] == 'y' && !"aeiou".contains(c[n - 2]) {
            cands.push(format!("{}ies", &sg[..sg.len() - 1]));
        }
        if sg.ends_with(['s', 'x', 'z', 'o']) || sg.ends_with("ch") || sg.ends_with("sh") {
            cands.push(format!("{sg}es"));
        }
        cands.push(format!("{sg}s"));
        cands
            .into_iter()
            .find(|p| self.exact(p).is_some_and(|e| e.has(tag::PLURAL)))
    }

    /// The singular of a plural noun, if the lexicon lists it as a noun.
    pub fn singular_of(&self, pl: &str) -> Option<String> {
        let mut cands: Vec<String> = Vec::new();
        if let Some(st) = pl.strip_suffix("ies") {
            cands.push(format!("{st}y"));
        }
        if let Some(st) = pl.strip_suffix("es") {
            cands.push(st.to_string());
        }
        if let Some(st) = pl.strip_suffix('s') {
            if !st.ends_with('s') || pl.ends_with("ses") {
                cands.push(st.to_string());
            }
        }
        cands.into_iter().find(|c| {
            c.len() >= 2
                && self.exact(c).is_some_and(|e| e.has(tag::NOUN))
                && self.plural_of(c).as_deref() == Some(pl)
        })
    }

    /// Whether a singular noun is countable, from the word list: a noun counts as countable when
    /// its plural is listed and is used at least about a twelfth as often as the singular (the
    /// frequency score is Zipf × 10, so 11 points is a factor of about 12). "Study"/"studies"
    /// (47/44) is countable; "information" (no plural) and "research"/"researches" (49/25) are
    /// not. Folio's list of uncountable nouns (`grammar::MASS`) wins over this. ADR-0050 §11.
    pub fn countable(&self, sg: &str) -> bool {
        let Some(e) = self.exact(sg) else { return false };
        if !e.has(tag::NOUN) {
            return false;
        }
        let Some(p) = self.plural_of(sg) else { return false };
        let pf = self.exact(&p).map_or(0, |e| e.freq);
        e.freq > 0 && pf > 0 && i32::from(pf) + 11 >= i32::from(e.freq)
    }

    /// The -ing form of a base verb, if the lexicon lists it ("organize" → "organizing").
    pub fn ing_of(&self, base: &str) -> Option<String> {
        let c: Vec<char> = base.chars().collect();
        let n = c.len();
        let mut cands = vec![format!("{base}ing")];
        if let Some(stem) = base.strip_suffix('e') {
            if !stem.ends_with(['e', 'y', 'o']) {
                cands.insert(0, format!("{stem}ing"));
            }
        }
        if let Some(stem) = base.strip_suffix("ie") {
            cands.insert(0, format!("{stem}ying"));
        }
        if n >= 3
            && !"aeiouwxy".contains(c[n - 1])
            && "aeiou".contains(c[n - 2])
            && !"aeiou".contains(c[n - 3])
        {
            cands.push(format!("{base}{}ing", c[n - 1]));
        }
        cands
            .into_iter()
            .find(|g| self.exact(g).is_some_and(|e| e.has(tag::ING)))
    }

    /// The past participle of a base verb ("increase" → "increased", "grow" → "grown").
    pub fn participle_of(&self, base: &str) -> Option<String> {
        if let Some((_, _, pp)) = IRREGULAR.iter().find(|(b, _, _)| *b == base) {
            return pp.split('|').next().map(str::to_string);
        }
        let c: Vec<char> = base.chars().collect();
        let n = c.len();
        let mut cands = Vec::new();
        if base.ends_with('e') {
            cands.push(format!("{base}d"));
        } else if n >= 2 && c[n - 1] == 'y' && !"aeiou".contains(c[n - 2]) {
            cands.push(format!("{}ied", &base[..base.len() - 1]));
        } else {
            cands.push(format!("{base}ed"));
            if n >= 3
                && !"aeiouwxy".contains(c[n - 1])
                && "aeiou".contains(c[n - 2])
                && !"aeiou".contains(c[n - 3])
            {
                cands.push(format!("{base}{}ed", c[n - 1]));
            }
        }
        cands.into_iter().find(|g| {
            self.exact(g)
                .is_some_and(|e| e.has(tag::PART) || e.has(tag::PAST))
        })
    }

    /// The third-person singular of a base verb.
    pub fn third_person(&self, base: &str) -> String {
        match base {
            "be" => return "is".into(),
            "have" => return "has".into(),
            "do" => return "does".into(),
            "go" => return "goes".into(),
            _ => {}
        }
        let c: Vec<char> = base.chars().collect();
        let n = c.len();
        if n >= 2 && c[n - 1] == 'y' && !"aeiou".contains(c[n - 2]) {
            return format!("{}ies", &base[..base.len() - 1]);
        }
        if base.ends_with('s')
            || base.ends_with('x')
            || base.ends_with('z')
            || base.ends_with("ch")
            || base.ends_with("sh")
        {
            return format!("{base}es");
        }
        format!("{base}s")
    }
}

const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz'-";

fn edits1(w: &[char]) -> Vec<String> {
    let n = w.len();
    let mut out = Vec::with_capacity(60 * n + 30);
    for i in 0..n {
        // delete
        out.push(w[..i].iter().chain(&w[i + 1..]).collect());
        // swap
        if i + 1 < n {
            let mut v = w.to_vec();
            v.swap(i, i + 1);
            out.push(v.into_iter().collect());
        }
        // substitute
        for c in ALPHABET.chars() {
            if c != w[i] {
                let mut v = w.to_vec();
                v[i] = c;
                out.push(v.into_iter().collect());
            }
        }
    }
    for i in 0..=n {
        for c in ALPHABET.chars() {
            let mut v = w.to_vec();
            v.insert(i, c);
            out.push(v.into_iter().collect());
        }
    }
    out
}

/// Optimal string alignment distance, or None above `max`.
pub fn distance(a: &[char], b: &[char], max: u32) -> Option<u32> {
    Rows::default().distance(a, b, max)
}

/// Reusable rows for [`Rows::distance`] (no allocation per comparison).
#[derive(Default)]
struct Rows {
    prev2: Vec<u32>,
    prev: Vec<u32>,
    cur: Vec<u32>,
}

impl Rows {
    fn distance(&mut self, a: &[char], b: &[char], max: u32) -> Option<u32> {
        let (n, m) = (a.len(), b.len());
        if n.abs_diff(m) as u32 > max {
            return None;
        }
        let Rows { prev2, prev, cur } = self;
        prev2.clear();
        prev2.resize(m + 1, 0);
        prev.clear();
        prev.extend(0..=m as u32);
        cur.clear();
        cur.resize(m + 1, 0);
        for i in 1..=n {
            cur[0] = i as u32;
            let mut row_min = cur[0];
            for j in 1..=m {
                let cost = u32::from(a[i - 1] != b[j - 1]);
                let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(prev2[j - 2] + 1);
                }
                cur[j] = v;
                row_min = row_min.min(v);
            }
            if row_min > max {
                return None;
            }
            std::mem::swap(prev2, prev);
            std::mem::swap(prev, cur);
        }
        (prev[m] <= max).then_some(prev[m])
    }
}

/// Irregular verbs: (base, past, past participle). A "|" separates accepted alternatives.
pub const IRREGULAR: &[(&str, &str, &str)] = &[
    ("arise", "arose", "arisen"),
    ("awake", "awoke", "awoken"),
    ("be", "was", "been"),
    ("bear", "bore", "borne"),
    ("beat", "beat", "beaten"),
    ("become", "became", "become"),
    ("begin", "began", "begun"),
    ("bend", "bent", "bent"),
    ("bet", "bet", "bet"),
    ("bind", "bound", "bound"),
    ("bite", "bit", "bitten"),
    ("bleed", "bled", "bled"),
    ("blow", "blew", "blown"),
    ("break", "broke", "broken"),
    ("breed", "bred", "bred"),
    ("bring", "brought", "brought"),
    ("build", "built", "built"),
    ("burst", "burst", "burst"),
    ("buy", "bought", "bought"),
    ("cast", "cast", "cast"),
    ("catch", "caught", "caught"),
    ("choose", "chose", "chosen"),
    ("cling", "clung", "clung"),
    ("come", "came", "come"),
    ("cost", "cost", "cost"),
    ("creep", "crept", "crept"),
    ("cut", "cut", "cut"),
    ("deal", "dealt", "dealt"),
    ("dig", "dug", "dug"),
    ("do", "did", "done"),
    ("draw", "drew", "drawn"),
    ("drink", "drank", "drunk"),
    ("drive", "drove", "driven"),
    ("eat", "ate", "eaten"),
    ("fall", "fell", "fallen"),
    ("feed", "fed", "fed"),
    ("feel", "felt", "felt"),
    ("fight", "fought", "fought"),
    ("find", "found", "found"),
    ("flee", "fled", "fled"),
    ("fly", "flew", "flown"),
    ("forbid", "forbade", "forbidden"),
    ("forget", "forgot", "forgotten"),
    ("forgive", "forgave", "forgiven"),
    ("freeze", "froze", "frozen"),
    ("get", "got", "got|gotten"),
    ("give", "gave", "given"),
    ("go", "went", "gone"),
    ("grind", "ground", "ground"),
    ("grow", "grew", "grown"),
    ("hang", "hung", "hung"),
    ("have", "had", "had"),
    ("hear", "heard", "heard"),
    ("hide", "hid", "hidden"),
    ("hit", "hit", "hit"),
    ("hold", "held", "held"),
    ("hurt", "hurt", "hurt"),
    ("keep", "kept", "kept"),
    ("know", "knew", "known"),
    ("lay", "laid", "laid"),
    ("lead", "led", "led"),
    ("leave", "left", "left"),
    ("lend", "lent", "lent"),
    ("let", "let", "let"),
    ("lie", "lay", "lain"),
    ("lose", "lost", "lost"),
    ("make", "made", "made"),
    ("mean", "meant", "meant"),
    ("meet", "met", "met"),
    ("mistake", "mistook", "mistaken"),
    ("overcome", "overcame", "overcome"),
    ("oversee", "oversaw", "overseen"),
    ("overtake", "overtook", "overtaken"),
    ("pay", "paid", "paid"),
    ("prove", "proved", "proven|proved"),
    ("put", "put", "put"),
    ("quit", "quit", "quit"),
    ("read", "read", "read"),
    ("rid", "rid", "rid"),
    ("ride", "rode", "ridden"),
    ("ring", "rang", "rung"),
    ("rise", "rose", "risen"),
    ("run", "ran", "run"),
    ("say", "said", "said"),
    ("see", "saw", "seen"),
    ("seek", "sought", "sought"),
    ("sell", "sold", "sold"),
    ("send", "sent", "sent"),
    ("set", "set", "set"),
    ("shake", "shook", "shaken"),
    ("shine", "shone", "shone"),
    ("shoot", "shot", "shot"),
    ("show", "showed", "shown|showed"),
    ("shrink", "shrank", "shrunk"),
    ("shut", "shut", "shut"),
    ("sing", "sang", "sung"),
    ("sink", "sank", "sunk"),
    ("sit", "sat", "sat"),
    ("sleep", "slept", "slept"),
    ("slide", "slid", "slid"),
    ("speak", "spoke", "spoken"),
    ("spend", "spent", "spent"),
    ("spin", "spun", "spun"),
    ("split", "split", "split"),
    ("spread", "spread", "spread"),
    ("spring", "sprang", "sprung"),
    ("stand", "stood", "stood"),
    ("steal", "stole", "stolen"),
    ("stick", "stuck", "stuck"),
    ("sting", "stung", "stung"),
    ("strike", "struck", "struck"),
    ("strive", "strove", "striven"),
    ("swear", "swore", "sworn"),
    ("sweep", "swept", "swept"),
    ("swim", "swam", "swum"),
    ("swing", "swung", "swung"),
    ("take", "took", "taken"),
    ("teach", "taught", "taught"),
    ("tear", "tore", "torn"),
    ("tell", "told", "told"),
    ("think", "thought", "thought"),
    ("throw", "threw", "thrown"),
    ("undergo", "underwent", "undergone"),
    ("understand", "understood", "understood"),
    ("undertake", "undertook", "undertaken"),
    ("upset", "upset", "upset"),
    ("wake", "woke", "woken"),
    ("wear", "wore", "worn"),
    ("weave", "wove", "woven"),
    ("win", "won", "won"),
    ("withdraw", "withdrew", "withdrawn"),
    ("write", "wrote", "written"),
];

/// Irregular verb by any of its forms.
pub fn irregular(lw: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    IRREGULAR
        .iter()
        .find(|(b, p, pp)| *b == lw || *p == lw || pp.split('|').any(|x| x == lw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_knows_forms() {
        let l = get();
        assert!(l.len() > 80_000);
        assert!(l.lookup("results").is_some_and(|e| e.has(tag::PLURAL)));
        assert!(l.lookup("The").is_some());
        assert!(l.lookup("colour").is_some_and(|e| e.has(tag::UK)));
        assert!(l.lookup("color").is_some_and(|e| e.has(tag::US)));
        assert!(l.lookup("recieved").is_none());
        assert_eq!(l.verb_base("studied").as_deref(), Some("study"));
        assert_eq!(l.verb_base("went").as_deref(), Some("go"));
        assert_eq!(l.verb_base("stopped").as_deref(), Some("stop"));
        assert_eq!(l.third_person("study"), "studies");
    }

    #[test]
    fn suggestions_rank_near_and_common_words_first() {
        let l = get();
        assert_eq!(
            l.suggest("recieved", Some(false), 3).first().map(String::as_str),
            Some("received")
        );
        assert_eq!(
            l.suggest("enviroment", Some(false), 3)
                .first()
                .map(String::as_str),
            Some("environment")
        );
        assert_eq!(
            l.suggest("teh", Some(false), 3).first().map(String::as_str),
            Some("the")
        );
        assert!(l.suggest("colour", Some(false), 5).iter().all(|s| s != "colour"));
        assert_eq!(distance(&['a', 'b'], &['b', 'a'], 2), Some(1));
    }
}
