#!/usr/bin/env python3
"""Build Folio's synthetic grammar evaluation sets (ADR-0050, "Measured on injected errors").

The rules were never tuned on this text. Clean, permissively licensed prose is split into
sentences; each error type is injected programmatically at a known position; the untouched
sentences are kept as the must-not-flag clean copy. Fixed seed: the same inputs always give the
same files.

Usage (inputs are git clones made by hand, never at build time; see SOURCES for the URLs):

    python3 -I build_eval.py --cache /tmp/evaldata --lexicon ../data/lexicon.tsv \
        --out ../tests/data/eval [--local-out /tmp/folio-eval-local]

Committed output (``--out``), from permissively licensed sources only:
    clean_tune.tsv / clean_test.tsv    source <TAB> paragraph-id <TAB> sentence
    errors_tune.tsv / errors_test.tsv  category <TAB> start <TAB> end <TAB> source <TAB> text
(start/end are UTF-16 offsets of the injected error in the text). ``tune`` may be looked at
while improving the engine; ``test`` is for reporting. Documents, not sentences, are split, so
no paragraph is in both.

``--local-out`` also builds a third set from OpenStax books under CC BY-NC-SA 4.0. Those may be
used on this computer for measuring only and are never committed (ADR-0050 rule on data
licences); the file is written outside the repository.
"""
import argparse
import hashlib
import os
import random
import re
import sys
import xml.etree.ElementTree as ET

SEED = 20261202

# id, directory under --cache, kind, licence, origin. Only `permissive` sources are committed.
SOURCES = [
    ("llph", "osbooks-life-liberty-and-pursuit-happiness", "cnxml", "CC BY 4.0",
     "OpenStax, Life, Liberty, and the Pursuit of Happiness, https://github.com/openstax/osbooks-life-liberty-and-pursuit-happiness", True),
    ("stats", "osbooks-statistics", "cnxml", "CC BY 4.0",
     "OpenStax, Statistics, https://github.com/openstax/osbooks-statistics", True),
    ("nist", "nist80063", "markdown", "US Government work (public domain in the US; NIST grants worldwide reuse)",
     "NIST SP 800-63-3/A/B/C, https://github.com/usnistgov/800-63-3 (branch nist-pages)", True),
    ("plain", "plainlanguage", "markdown", "CC0 1.0 (US Government work)",
     "GSA, plainlanguage.gov, https://github.com/GSA/plainlanguage.gov", True),
    # Evaluation only, never committed (CC BY-NC-SA 4.0):
    ("psy", "ncsa/osbooks-psychology", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, Psychology 2e", False),
    ("soc", "ncsa/osbooks-introduction-sociology", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, Introduction to Sociology 3e", False),
    ("gov", "ncsa/osbooks-american-government", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, American Government 3e", False),
    ("phil", "ncsa/osbooks-introduction-philosophy", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, Introduction to Philosophy", False),
    ("anth", "ncsa/osbooks-introduction-anthropology", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, Introduction to Anthropology", False),
    ("wri", "ncsa/osbooks-writing-guide", "cnxml", "CC BY-NC-SA 4.0", "OpenStax, Writing Guide with Handbook", False),
]

# Sentences in the clean sources that contain a real slip (found while reviewing flags on the
# clean copy). They are left out of the clean copy, so they neither count against Folio nor
# for it; the count is printed.
ATTESTED = [
    "The type of relationship and its requirements is outside of the scope",  # agreement
    "Plain language writing helps maintain faith in public institutions, it surely",  # comma splice
    "we have received this evidence, therefore, we have disallowed",  # comma splice (an example of poor writing)
    "would be to not proof at all, therefore the agency",  # comma splice
    "if a RP needs",  # a/an: "an RP" (letter by letter)
    "freedom from sexual harassment remain relevant",  # agreement ("The drive ... remains")
    "Research shows that that they",  # repeated word
    "Effective design and implementation of authentication makes",  # agreement (compound subject)
]

PER_CATEGORY = 160  # error sentences per category and split (fewer where the text has fewer sites)
CLEAN_PER_SPLIT = 1800

# ------------------------------------------------------------------------------------------------
# Extraction

CNX = "{http://cnx.rice.edu/cnxml}"
SKIP_CNX = {"exercise", "solution", "problem", "table", "figure", "code", "equation", "quote",
            "media", "footnote", "glossary", "definition", "preformat"}


def cnx_text(el):
    """Text of an element, or None when it holds math or something that is not prose."""
    out = []

    def walk(e):
        tag = e.tag.split("}")[-1]
        if e.tag.startswith("{http://www.w3.org/1998/Math/MathML}") or tag in SKIP_CNX or tag in ("sub", "sup", "newline", "list"):
            raise ValueError(tag)
        if e.text:
            out.append(e.text)
        for c in e:
            walk(c)
            if c.tail:
                out.append(c.tail)

    try:
        walk(el)
    except ValueError:
        return None
    return " ".join("".join(out).split())


def cnx_paragraphs(path):
    try:
        root = ET.parse(path).getroot()
    except ET.ParseError:
        return []
    out = []

    def walk(e, skip):
        tag = e.tag.split("}")[-1]
        skip = skip or tag in SKIP_CNX or (tag == "note" and "os-teacher" not in (e.get("class") or "") and False)
        if tag == "para" and not skip:
            t = cnx_text(e)
            if t:
                out.append(t)
            return
        for c in e:
            walk(c, skip)

    walk(root, False)
    return out


MD_LINK = re.compile(r"\[([^\]]*)\]\([^)]*\)")


def md_paragraphs(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        raw = f.read()
    if raw.startswith("---"):
        end = raw.find("\n---", 3)
        raw = raw[end + 4:] if end > 0 else raw
    out = []
    in_code = False
    for block in re.split(r"\n\s*\n", raw):
        if block.count("```") % 2 == 1:
            in_code = not in_code
            continue
        if in_code or "```" in block:
            continue
        lines = [ln for ln in block.strip().splitlines()]
        if not lines:
            continue
        first = lines[0].lstrip()
        if first.startswith(("#", ">", "|", "<", "-", "*", "+", "{%", "{{", "1.", "2.", "3.", "4.", "5.", "6.", "7.", "8.", "9.")):
            continue
        t = " ".join(ln.strip() for ln in lines)
        t = MD_LINK.sub(r"\1", t)
        t = t.replace("&mdash;", "—").replace("&ndash;", "–").replace("&nbsp;", " ")
        t = t.replace("&amp;", "&").replace("&rsquo;", "’").replace("&ldquo;", "“").replace("&rdquo;", "”")
        t = re.sub(r"\*\*([^*]+)\*\*", r"\1", t)
        t = re.sub(r"(?<!\w)\*([^*]+)\*(?!\w)", r"\1", t)
        t = re.sub(r"(?<!\w)_([^_]+)_(?!\w)", r"\1", t)
        if re.search(r"[<>`|{}\\#\[\]*_]", t) or "&" in t and re.search(r"&\w+;", t):
            continue
        out.append(" ".join(t.split()))
    return out


def documents(cache, src):
    sid, d, kind, _lic, _origin, _perm = src
    base = os.path.join(cache, d)
    docs = []
    if kind == "cnxml":
        mod = os.path.join(base, "modules")
        for m in sorted(os.listdir(mod)):
            p = os.path.join(mod, m, "index.cnxml")
            if os.path.exists(p):
                docs.append((f"{sid}:{m}", cnx_paragraphs(p)))
    else:
        for dirpath, dirnames, files in sorted(os.walk(base)):
            dirnames.sort()
            if "/." in dirpath or "node_modules" in dirpath:
                continue
            for fn in sorted(files):
                if fn.endswith(".md") and fn.upper() not in ("LICENSE.MD", "README.MD", "CONTRIBUTING.MD", "SECURITY.MD", "ISSUE_TEMPLATE.MD", "ERRATA.MD"):
                    p = os.path.join(dirpath, fn)
                    docs.append((f"{sid}:{os.path.relpath(p, base)}", md_paragraphs(p)))
    return docs


ABBR = {"e.g.", "i.e.", "etc.", "U.S.", "Dr.", "Mr.", "Mrs.", "Ms.", "St.", "vs.", "al.", "No.", "Fig.", "Jr.", "Sr.", "Inc.", "Co.", "Gen.", "Gov.", "Sen.", "Rep.", "Pres.", "Lt.", "Col.", "Capt.", "Rev.", "approx.", "p.", "pp.", "Vol.", "Ch.", "Sec."}


def split_sentences(p):
    out, start = [], 0
    for m in re.finditer(r"[.!?][\"”’)]?\s+(?=[\"“(]?[A-Z])", p):
        cand = p[start:m.end()].strip()
        last = re.split(r"[\u2014\u2013(]", cand.split()[-1])[-1] if cand.split() else ""
        if last in ABBR or re.fullmatch(r"[A-Z]\.", last) or re.fullmatch(r"(?:[A-Z]\.){2,}", last):
            continue
        out.append(cand)
        start = m.end()
    tail = p[start:].strip()
    if tail:
        out.append(tail)
    return out


def good_sentence(s):
    words = s.split()
    if not (6 <= len(words) <= 45):
        return False
    if not s[0].isupper() or s[-1] != ".":
        return False
    if re.search(r"[<>`|{}\\#\[\]*_=@^~$]|https?:|www\.|\.\.", s):
        return False
    # extraction leftovers: an empty link "()", a space before punctuation, a title run into
    # the next word ("SamplePick"), a bibliography entry
    if re.search(r"\(\s*\)| [.,;:]|[a-z][A-Z][a-z]|[a-z]:[A-Z]|\(n\.d\.\)|\bpp?\. ?\d", s):
        return False
    if s.count("\"") % 2 or s.count("(") != s.count(")") or s.count("“") != s.count("”"):
        return False
    if sum(c.isdigit() for c in s) > 12 or sum(c.isupper() for c in s) > len(words):
        return False
    if s.startswith(("Figure", "Table", "Note", "Source", "Click", "See ", "Read ")):
        return False
    # bibliography entries ("Hays, Samuel P. The Response...") and titles in title case
    if re.match(r"[A-Z][a-zA-Z'\u2019-]+, [A-Z][a-z]+(?: [A-Z]\.)*[ .,]", s):
        return False
    caps = sum(1 for w in words[1:] if w[:1].isupper())
    if caps > 0.6 * (len(words) - 1):
        return False
    letters = sum(c.isalpha() for c in s)
    return letters > 0.7 * len(s.replace(" ", ""))


def split_of(doc_id):
    h = int(hashlib.sha256(doc_id.encode()).hexdigest()[:8], 16)
    return "test" if h % 2 else "tune"


# ------------------------------------------------------------------------------------------------
# Lexicon (Folio's own word list: used to keep injected misspellings out of the dictionary and to
# find verb forms)


NAMES = set()  # words the lexicon lists only with a capital (names)


def load_lexicon(path):
    lex = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            w, freq, flags = (line.rstrip("\n").split("\t") + ["", ""])[:3]
            lex[w] = (int(freq or 0), flags)
    for w in lex:
        if w[:1].isupper() and w.lower() not in lex:
            NAMES.add(w)
    lower = {}
    for w, v in lex.items():
        lw = w.lower()
        if lw not in lower or w == lw:
            lower[lw] = v
    return lower


# ------------------------------------------------------------------------------------------------
# Injection. Each injector takes (sentence, rng) and returns (new text, start, end) in Python
# string offsets of the error, or None. Offsets are converted to UTF-16 when written.

TOKEN = re.compile(r"[A-Za-z]+(?:['’][A-Za-z]+)*|\d+(?:[.,]\d+)*|\S")


def toks(s):
    return [(m.group(0), m.start(), m.end()) for m in TOKEN.finditer(s)]


def replace(s, a, b, new):
    return s[:a] + new + s[b:], a, a + len(new)


def match_case(model, w):
    if model.isupper() and len(model) > 1:
        return w.upper()
    if model[:1].isupper():
        return w[:1].upper() + w[1:]
    return w


def pick(rng, sites):
    return rng.choice(sites) if sites else None


KEYBOARD = {
    "q": "wa", "w": "qes", "e": "wrd", "r": "etf", "t": "ryg", "y": "tuh", "u": "yij", "i": "uok",
    "o": "ipl", "p": "ol", "a": "qsz", "s": "awdz", "d": "sefx", "f": "drgc", "g": "fthv",
    "h": "gyjb", "j": "hukn", "k": "jilm", "l": "kop", "z": "asx", "x": "zsdc", "c": "xdfv",
    "v": "cfgb", "b": "vghn", "n": "bhjm", "m": "njk",
}
PHONETIC = [("ie", "ei"), ("ei", "ie"), ("ance", "ence"), ("ence", "ance"), ("ant", "ent"),
            ("ent", "ant"), ("able", "ible"), ("ible", "able"), ("ary", "ery"), ("ery", "ary"),
            ("tion", "sion"), ("ph", "f"), ("ce", "se"), ("cc", "c"), ("ss", "s"), ("mm", "m"),
            ("rr", "r"), ("ll", "l"), ("tt", "t"), ("pp", "p"), ("ate", "ite"), ("ise", "ize"),
            ("our", "or"), ("ous", "us"), ("ment", "mant"), ("ly", "ley"), ("cie", "cei"),
            ("ui", "iu"), ("ea", "ee"), ("au", "ua"), ("ght", "gth"), ("ain", "ian"), ("sc", "s")]


def known(lex, w):
    return w.lower() in lex


def spell_sites(s, lex):
    out = []
    for w, a, b in toks(s):
        if len(w) >= 5 and w.isalpha() and w.islower() and lex.get(w, (0, ""))[0] >= 30:
            out.append((w, a, b))
    return out


def inject_keyboard(s, rng, lex):
    site = pick(rng, spell_sites(s, lex))
    if not site:
        return None
    w, a, b = site
    for _ in range(12):
        i = rng.randrange(1, len(w))
        op = rng.choice(["sub", "del", "ins", "swap", "double"])
        if op == "sub" and w[i] in KEYBOARD:
            new = w[:i] + rng.choice(KEYBOARD[w[i]]) + w[i + 1:]
        elif op == "del":
            new = w[:i] + w[i + 1:]
        elif op == "ins" and w[i] in KEYBOARD:
            new = w[:i] + rng.choice(KEYBOARD[w[i]]) + w[i:]
        elif op == "swap" and i + 1 < len(w) and w[i] != w[i + 1]:
            new = w[:i] + w[i + 1] + w[i] + w[i + 2:]
        elif op == "double" and w[i].isalpha():
            new = w[:i] + w[i] + w[i:]
        else:
            continue
        if new != w and not known(lex, new) and "'" not in new:
            return replace(s, a, b, new)
    return None


def inject_phonetic(s, rng, lex):
    sites = spell_sites(s, lex)
    rng.shuffle(sites)
    for w, a, b in sites:
        opts = [(x, y) for x, y in PHONETIC if x in w[1:]]
        rng.shuffle(opts)
        for x, y in opts:
            i = w.index(x, 1)
            new = w[:i] + y + w[i + len(x):]
            if new != w and not known(lex, new):
                return replace(s, a, b, new)
    return None


AGREE_SWAP = {"is": "are", "are": "is", "was": "were", "were": "was", "has": "have", "have": "has",
              "does": "do", "do": "does", "doesn't": "don't", "don't": "doesn't", "isn't": "aren't",
              "aren't": "isn't", "wasn't": "weren't", "weren't": "wasn't"}
EITHER_NEAR = {"data", "none", "number", "majority", "minority", "either", "neither", "or", "nor",
               "staff", "team", "government", "committee", "family", "public", "police", "media",
               "percent", "percentage", "proportion", "half", "rest", "all", "some", "most", "series",
               "species", "total", "set", "group", "couple", "variety", "range", "lot", "kind", "type",
               "what", "who", "which", "that", "there", "here", "where", "as", "than", "you", "i",
               "congress", "jury", "class", "board", "crew", "audience", "faculty", "personnel",
               "plus", "and", "like", "including", "such", "statistics", "politics", "economics",
               "news", "means", "each", "every", "any", "one", "if", "whether", "wish", "how", "why"}
MODALS = {"can", "could", "may", "might", "must", "shall", "should", "will", "would", "to",
          "cannot", "not", "did", "does", "do", "never", "also", "only", "often"}


def inject_agreement(s, rng, lex):
    t = toks(s)
    sites = []
    for i, (w, a, b) in enumerate(t):
        lw = w.lower()
        if i < 2:
            continue
        near = {x[0].lower() for x in t[max(0, i - 7):i]}
        if near & EITHER_NEAR:
            continue
        prev = t[i - 1][0]
        if not prev.isalpha() or prev.lower() in MODALS:
            continue
        if lw in AGREE_SWAP and lw.replace("n't", "") not in ("have", "do") or lw in ("have", "do"):
            if lw in ("have", "do", "has", "does") and i + 1 < len(t) and t[i + 1][0].lower() in ("to",):
                continue
            if lw in AGREE_SWAP:
                sites.append((a, b, match_case(w, AGREE_SWAP[lw])))
            continue
        f = lex.get(lw, (0, ""))[1]
        pf = lex.get(prev.lower(), (0, ""))[1]
        # "the study shows" -> "the study show"; "the results show" -> "the results shows"
        if "Z" in f and "P" not in f and "N" not in f and lw.endswith("s") and "N" in pf and "P" not in pf and "V" not in pf and t[i - 2][0].lower() in ("the", "this", "a", "an", "each", "every", "that"):
            base = lw[:-2] if lw.endswith(("ches", "shes", "sses", "xes")) else (lw[:-3] + "y" if lw.endswith("ies") else lw[:-1])
            if "V" in lex.get(base, (0, ""))[1]:
                sites.append((a, b, match_case(w, base)))
        elif "V" in f and "N" not in f and "J" not in f and "D" not in f and "P" in pf and "N" not in pf and prev[:1].islower() and t[i - 2][0].lower() in ("the", "these", "those", "many", "most", "some", "both", "several"):
            z = lw + "es" if lw.endswith(("ch", "sh", "ss", "x", "o")) else (lw[:-1] + "ies" if lw.endswith("y") and lw[-2:-1] not in "aeiou" else lw + "s")
            if "Z" in lex.get(z, (0, ""))[1]:
                sites.append((a, b, match_case(w, z)))
    site = pick(rng, sites)
    if not site:
        return None
    a, b, new = site
    return replace(s, a, b, new)


CLEAR_CONSONANT = set("bcdfgjklmnpqrstvwz")
CLEAR_VOWEL = set("aio")


def inject_a_an(s, rng, lex):
    t = toks(s)
    sites = []
    for i, (w, a, b) in enumerate(t[:-1]):
        nxt = t[i + 1][0]
        if not nxt.isalpha() or not nxt.islower() or nxt in ("one", "once", "eu"):
            continue
        if w not in ("a", "an") and i > 0:
            continue  # "Model A was": a letter, not an article
        if w.lower() == "a" and nxt[0] in CLEAR_VOWEL:
            continue
        if w.lower() == "a" and nxt[0] in CLEAR_CONSONANT:
            sites.append((a, b, match_case(w, "an")))
        elif w.lower() == "an" and nxt[0] in CLEAR_VOWEL:
            sites.append((a, b, match_case(w, "a")))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


def pair_injector(pairs, extra_ok=None):
    """Swap any occurrence of one word of a pair for the other."""
    table = {}
    for x, y in pairs:
        table.setdefault(x, []).append(y)

    def inject(s, rng, lex):
        t = toks(s)
        sites = []
        for i, (w, a, b) in enumerate(t):
            lw = w.lower().replace("’", "'")
            if lw in table and (extra_ok is None or extra_ok(t, i)):
                sites.append((a, b, match_case(w, rng.choice(table[lw]))))
        site = pick(rng, sites)
        return replace(s, *site) if site else None

    return inject


def two_word_injector(first, second, new):
    """"it is" -> "its", "you are" -> "your"."""

    def inject(s, rng, lex):
        t = toks(s)
        sites = []
        for i in range(len(t) - 1):
            if t[i][0].lower() == first and t[i + 1][0].lower() == second and s[t[i][2]:t[i + 1][1]] == " ":
                sites.append((t[i][1], t[i + 1][2], match_case(t[i][0], new)))
        site = pick(rng, sites)
        return replace(s, *site) if site else None

    return inject


def either(*injectors):
    def inject(s, rng, lex):
        order = list(injectors)
        rng.shuffle(order)
        for f in order:
            r = f(s, rng, lex)
            if r:
                return r
        return None

    return inject


inject_its = either(pair_injector([("its", "it's")]), two_word_injector("it", "is", "its"))
inject_your = either(pair_injector([("your", "you're")]), two_word_injector("you", "are", "your"))
inject_then = pair_injector([("then", "than"), ("than", "then")])
inject_there = pair_injector([("their", "there"), ("there", "their"), ("they're", "their"), ("their", "they're")])
inject_affect = pair_injector([("affect", "effect"), ("effect", "affect"), ("affects", "effects"),
                               ("effects", "affects"), ("affected", "effected"), ("affecting", "effecting")])
inject_confusable = pair_injector([
    ("lose", "loose"), ("loose", "lose"), ("accept", "except"), ("except", "accept"),
    ("principle", "principal"), ("principal", "principle"), ("principles", "principals"),
    ("complement", "compliment"), ("complements", "compliments"), ("whether", "weather"),
    ("whose", "who's"), ("passed", "past"), ("cite", "site"), ("cited", "sited"),
    ("discrete", "discreet"), ("elicit", "illicit"), ("proceed", "precede"), ("adverse", "averse"),
    ("advice", "advise"), ("advise", "advice"), ("breathe", "breath"), ("quite", "quiet"),
    ("quiet", "quite"), ("counsel", "council"), ("too", "to"),
])


inject_realword = pair_injector([("from", "form"), ("form", "from"), ("were", "where"),
                                 ("where", "were"), ("of", "off"), ("off", "of"), ("now", "know"),
                                 ("know", "now"), ("which", "witch"), ("though", "through"),
                                 ("through", "though"), ("an", "and"), ("and", "an"),
                                 ("are", "our"), ("our", "are"), ("weather", "whether")])

IRREG = {}  # base -> (past, participle)


def load_irregular(rs_path):
    """The irregular verbs Folio lists in `lexicon.rs` (base, past, participle)."""
    with open(rs_path, encoding="utf-8") as f:
        src = f.read()
    for b, p, pp in re.findall(r'\("([a-z]+)",\s*"([a-z|]+)",\s*"([a-z|]+)"\)', src):
        IRREG[b] = (p.split("|")[0], pp.split("|")[0])


def inflect(lex, base):
    z = base + "es" if base.endswith(("ch", "sh", "ss", "x", "o")) else (base[:-1] + "ies" if base.endswith("y") and base[-2:-1] not in "aeiou" else base + "s")
    if base in IRREG:
        d, e = IRREG[base]
    else:
        d = base + "d" if base.endswith("e") else (base[:-1] + "ied" if base.endswith("y") and base[-2:-1] not in "aeiou" else base + "ed")
        e = d
    g = (base[:-1] + "ing") if base.endswith("e") and not base.endswith(("ee", "ye", "oe")) else base + "ing"
    out = {}
    if "Z" in lex.get(z, (0, ""))[1]:
        out["z"] = z
    if "D" in lex.get(d, (0, ""))[1]:
        out["d"] = d
    if "E" in lex.get(e, (0, ""))[1]:
        out["e"] = e
    if "G" in lex.get(g, (0, ""))[1]:
        out["g"] = g
    return out


VF_MODALS = {"can", "could", "may", "might", "must", "should", "will", "would", "cannot"}


def inject_verb_form(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(1, len(t)):
        w, a, b = t[i]
        lw, pw = w.lower(), t[i - 1][0].lower()
        f = lex.get(lw, (0, ""))[1]
        if pw in VF_MODALS or pw in ("not",) and i >= 2 and t[i - 2][0].lower() in ("do", "does", "did", "can", "could", "may", "might", "must", "should", "will", "would"):
            if "V" in f and lw not in ("be", "have", "do"):
                forms = inflect(lex, lw)
                for k in ("z", "d", "g"):
                    if k in forms and forms[k] != lw:
                        sites.append((a, b, forms[k]))
        elif pw in ("has", "have", "had", "was", "were", "been", "is", "are", "be"):
            # "has written" -> "has wrote", "was given" -> "was gave"
            for base, (p, pp) in IRREG.items():
                if lw == pp and p != pp and base not in ("be", "have", "do", "lie", "lay", "hang", "get"):
                    sites.append((a, b, p))
                    break
    site = pick(rng, sites)
    if not site:
        return None
    a, b, new = site
    return replace(s, a, b, match_case(s[a:b], new))


MASS_NOUNS = {"information", "evidence", "research", "advice", "feedback", "equipment", "furniture",
              "homework", "software", "progress"}
DETERMINERS = {"a", "an", "the", "this", "that", "these", "those", "any", "some", "no", "much", "more",
               "most", "less", "all", "such", "their", "its", "our", "your", "my", "his", "her", "own",
               "of", "additional", "further", "new", "other", "little", "enough", "relevant"}


def inject_article(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(1, len(t)):
        w, a, b = t[i]
        if w.lower() in MASS_NOUNS and w.islower() and t[i - 1][0].lower() not in DETERMINERS and t[i - 1][0].isalpha():
            nxt = t[i + 1][0].lower() if i + 1 < len(t) else "."
            if nxt.isalpha() and "N" in lex.get(nxt, (0, ""))[1] and nxt not in ("about", "on", "from", "to", "that", "for", "in", "of", "and", "or"):
                continue  # "research project"
            art = "an" if w[0] in "aeiou" else "a"
            sites.append((a, a, art + " "))
    site = pick(rng, sites)
    if not site:
        return None
    a, _, ins = site
    new = s[:a] + ins + s[a:]
    j = a + len(ins)
    while j < len(new) and new[j].isalpha():
        j += 1
    return new, a, j


COUNTABLE_LIST = {"is", "was", "as", "become", "became", "becomes", "provides", "provide", "provided",
                  "create", "creates", "created", "make", "makes", "made", "has", "have", "had", "with",
                  "for", "in", "by", "from", "of", "on", "into", "without", "use", "uses", "used"}
MASSY = ("ness", "ity", "tion", "sion", "ment", "ance", "ence", "ism", "ship", "ure", "ing", "cy", "ty", "ics", "dom", "hood", "age")


def inject_missing_article(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(1, len(t) - 2):
        w, a, b = t[i]
        if w.lower() not in ("a", "an") or t[i - 1][0].lower() not in COUNTABLE_LIST:
            continue
        n = t[i + 1][0]
        nf = lex.get(n.lower(), (0, ""))[1]
        if not n.islower() or "N" not in nf or "J" in nf or "V" in nf or n.endswith(MASSY):
            continue
        plural = n + "s"
        if "P" not in lex.get(plural, (0, ""))[1]:
            continue
        if t[i + 2][0] in (",", ".", ";") or t[i + 2][0].lower() in ("of", "for", "in", "to", "that", "with", "and", "on", "at", "who", "which", "from", "by"):
            sites.append((a, t[i + 1][1], t[i + 1][2]))
    site = pick(rng, sites)
    if not site:
        return None
    a, na, nb = site
    new = s[:a] + s[na:]
    return new, a, a + (nb - na)


def inject_repeated(s, rng, lex):
    t = [x for x in toks(s) if x[0].isalpha()]
    if len(t) < 4:
        return None
    w, a, b = t[rng.randrange(1, len(t) - 1)]
    new = s[:b] + " " + w.lower() + s[b:]
    return new, b + 1, b + 1 + len(w)


COLLOCATIONS = {
    # word: (correct preposition, wrong ones)
    "depend": ("on", ["of", "from"]), "depends": ("on", ["of", "from"]), "dependent": ("on", ["of", "from"]),
    "rely": ("on", ["in", "of"]), "relies": ("on", ["in", "of"]), "focus": ("on", ["in", "at"]),
    "focuses": ("on", ["in", "at"]), "focused": ("on", ["in", "at"]), "consistent": ("with", ["to"]),
    "compared": ("to", ["than"]), "similar": ("to", ["with", "as"]), "different": ("from", ["of", "than"]),
    "responsible": ("for", ["of"]), "capable": ("of", ["to", "for"]), "interested": ("in", ["on", "for"]),
    "associated": ("with", ["to"]), "contribute": ("to", ["for", "on"]), "contributes": ("to", ["for", "on"]),
    "contributed": ("to", ["for", "on"]), "result": ("in", ["on"]), "resulted": ("in", ["on"]),
    "results": ("in", ["on"]), "based": ("on", ["in", "of"]), "aware": ("of", ["about", "on"]),
    "familiar": ("with", ["to"]), "lack": ("of", ["in"]), "comply": ("with", ["to"]),
    "participate": ("in", ["on", "at"]), "participated": ("in", ["on", "at"]), "access": ("to", ["for"]),
    "consist": ("of", ["in", "on"]), "consists": ("of", ["in", "on"]), "emphasis": ("on", ["in"]),
    "impact": ("on", ["to"]), "influence": ("on", ["to"]), "increase": ("in", ["of"]),
    "prior": ("to", ["than", "of"]), "according": ("to", ["with"]), "approach": ("to", ["for"]),
    "required": ("to", ["for"]), "suitable": ("for", ["to"]), "relevant": ("to", ["for"]),
    "independent": ("of", ["from"]), "succeed": ("in", ["on"]), "insist": ("on", ["in"]),
    "agree": ("with", ["to"]), "differ": ("from", ["than"]), "attention": ("to", ["on"]),
}


def inject_preposition(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(len(t) - 1):
        w = t[i][0].lower()
        if w in COLLOCATIONS and t[i + 1][0] == COLLOCATIONS[w][0]:
            if w in ("required",) and i + 2 < len(t) and lex.get(t[i + 2][0].lower(), (0, ""))[1].find("V") < 0:
                continue
            if w in ("increase", "result", "results", "access", "influence", "impact", "approach") and i > 0 and t[i - 1][0].lower() in ("to", "will", "can", "may", "could", "would", "should", "might", "must"):
                continue  # a verb: "to influence to" would be a different slip
            sites.append((t[i + 1][1], t[i + 1][2], rng.choice(COLLOCATIONS[w][1])))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


def inject_countable(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(len(t) - 1):
        w = t[i][0].lower()
        n = t[i + 1][0]
        nf = lex.get(n.lower(), (0, ""))[1]
        plural = n.islower() and "P" in nf and "N" not in nf and n.endswith("s")
        if w == "fewer" and plural:
            sites.append((t[i][1], t[i][2], match_case(t[i][0], "less")))
        elif w == "many" and plural and (i == 0 or t[i - 1][0].lower() not in ("how", "as", "so", "too", "very")):
            sites.append((t[i][1], t[i][2], match_case(t[i][0], "much")))
        elif w == "number" and n == "of" and i + 2 < len(t):
            n2 = t[i + 2][0]
            f2 = lex.get(n2.lower(), (0, ""))[1]
            if n2.islower() and "P" in f2 and "N" not in f2:
                sites.append((t[i][1], t[i][2], "amount"))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


SUB_START = ("Although ", "Because ", "While ", "If ", "When ", "Since ", "Whereas ", "Unless ", "Once ", "Though ")


def inject_fragment(s, rng, lex):
    opts = []
    if s.startswith(SUB_START) and ", " in s:
        cut = s.index(", ")
        if len(s[:cut].split()) >= 4 and s[:cut].count("(") == s[:cut].count(")"):
            opts.append(s[:cut] + ".")
    for marker in (", which ", ", including ", ", such as ", ", especially "):
        if marker in s:
            k = s.index(marker)
            head, tail = s[:k], s[k + 2:]
            if len(head.split()) >= 5 and len(tail.split()) >= 4 and "," not in tail and head.count("(") == head.count(")"):
                opts.append((head + ". " + tail[0].upper() + tail[1:], len(head) + 2))
    if not opts:
        return None
    o = rng.choice(opts)
    if isinstance(o, tuple):
        new, at = o
        return new, at, len(new) - 1
    return o, 0, len(o) - 1


NO_SPLICE_START = {"and", "but", "or", "so", "yet", "for", "nor", "although", "though", "because",
                   "since", "while", "whereas", "if", "when", "unless", "which", "who", "as", "after",
                   "before", "until", "whether", "where", "including", "such", "especially", "from",
                   "with", "without", "by", "to", "than", "that", "then", "once", "even", "rather",
                   "not", "only", "both", "either", "neither", "like", "unlike", "what", "how", "why"}


def join_pair(s1, s2, rng, lex, kind):
    t2 = toks(s2)
    if not t2 or not t2[0][0].isalpha() or t2[0][0].lower() in NO_SPLICE_START:
        return None
    if len(s1.split()) < 5 or len(s2.split()) < 5 or not s1.endswith("."):
        return None
    if s1.endswith((" al.", " etc.", "U.S.")):
        return None
    first = t2[0][0]
    # Lower-case only a common word ("The", "This", "Many"); a name keeps its capital, as it
    # would in a student's run-on ("...in 1620 Gates had...").
    keep_case = first == "I" or first in NAMES or first.lower() not in lex or (len(first) > 1 and first[1:].isupper())
    s2c = s2 if keep_case else s2[0].lower() + s2[1:]
    if kind == "comma_splice":
        new = s1[:-1] + ", " + s2c
        a = len(s1) - 1
        return new, a, a + 2 + len(first)
    new = s1[:-1] + " " + s2c
    t1 = toks(s1[:-1])
    a = t1[-1][1] if t1 else 0
    return new, a, len(s1) + len(first)


INJECT = [
    ("spelling_keyboard", inject_keyboard),
    ("spelling_phonetic", inject_phonetic),
    ("agreement", inject_agreement),
    ("a_an", inject_a_an),
    ("its_its", inject_its),
    ("your_youre", inject_your),
    ("then_than", inject_then),
    ("there_their", inject_there),
    ("affect_effect", inject_affect),
    ("confusable", inject_confusable),
    ("realword_other", inject_realword),
    ("verb_form", inject_verb_form),
    ("article_mass", inject_article),
    ("article_missing", inject_missing_article),
    ("repeated_word", inject_repeated),
    ("preposition", inject_preposition),
    ("countable", inject_countable),
    ("fragment", inject_fragment),
]
PAIRS = [("comma_splice", "comma_splice"), ("run_on", "run_on")]


def utf16(s, i):
    return len(s[:i].encode("utf-16-le")) // 2


def clean_field(s):
    return s.replace("\t", " ").replace("\n", " ")


def build(cache, lexicon, srcs, rng_seed, per_cat, clean_n):
    """Returns {split: (clean rows, error rows)}."""
    rng = random.Random(rng_seed)
    paras = {"tune": [], "test": []}
    attested = 0
    for src in srcs:
        for doc_id, ps in documents(cache, src):
            sp = split_of(doc_id)
            for k, p in enumerate(ps):
                sents = []
                for x in split_sentences(p):
                    if any(a in x for a in ATTESTED):
                        attested += 1
                        sents.append(None)
                        continue
                    sents.append(x if good_sentence(x) else None)
                paras[sp].append((src[0], f"{doc_id}#{k}", sents))
    out = {}
    for sp in ("tune", "test"):
        allsents = [(sid, pid, x) for sid, pid, ss in paras[sp] for x in ss if x]
        # balance sources: at most half of the clean copy from one source
        by_src = {}
        for row in allsents:
            by_src.setdefault(row[0], []).append(row)
        for v in by_src.values():
            rng.shuffle(v)
        clean = []
        cap = max(clean_n // max(1, len(by_src)), 1)
        for sid in sorted(by_src):
            clean.extend(by_src[sid][:cap])
        rest = [r for sid in sorted(by_src) for r in by_src[sid][cap:]]
        rng.shuffle(rest)
        clean.extend(rest[: max(0, clean_n - len(clean))])
        clean.sort(key=lambda r: (r[0], r[1]))
        errors = []
        pool = list(allsents)
        rng.shuffle(pool)
        for cat, f in INJECT:
            n = 0
            for sid, pid, x in pool:
                if n >= per_cat:
                    break
                r = f(x, rng, lexicon)
                if not r:
                    continue
                new, a, b = r
                if new == x or a >= b:
                    continue
                errors.append((cat, utf16(new, a), utf16(new, b), sid, new))
                n += 1
        pairs = [(sid, pid, ss[i], ss[i + 1]) for sid, pid, ss in paras[sp] for i in range(len(ss) - 1) if ss[i] and ss[i + 1]]
        rng.shuffle(pairs)
        for cat, kind in PAIRS:
            n = 0
            for sid, pid, s1, s2 in pairs:
                if n >= per_cat:
                    break
                if len(s1.split()) + len(s2.split()) > 50:
                    continue
                r = join_pair(s1, s2, rng, lexicon, kind)
                if not r:
                    continue
                new, a, b = r
                errors.append((cat, utf16(new, a), utf16(new, b), sid, new))
                n += 1
        out[sp] = (clean, errors)
    return out, attested


def write(out_dir, name, header, rows):
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, name), "w", encoding="utf-8", newline="\n") as f:
        f.write(header)
        for r in rows:
            f.write("\t".join(clean_field(str(x)) for x in r) + "\n")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", required=True)
    ap.add_argument("--lexicon", required=True)
    ap.add_argument("--irregular", required=True, help="crates/prose/src/lexicon.rs")
    ap.add_argument("--out", required=True)
    ap.add_argument("--local-out")
    a = ap.parse_args()
    lex = load_lexicon(a.lexicon)
    load_irregular(a.irregular)
    licences = "".join(f"#   {s[0]}: {s[4]} ({s[3]})\n" for s in SOURCES if s[5])
    head = ("# Generated by crates/prose/eval/build_eval.py (seed %d); do not edit by hand.\n"
            "# Sources (sentences adapted: errors injected, see ADR-0050):\n%s" % (SEED, licences))
    perm = [s for s in SOURCES if s[5] and os.path.isdir(os.path.join(a.cache, s[1]))]
    res, attested = build(a.cache, lex, perm, SEED, PER_CATEGORY, CLEAN_PER_SPLIT)
    for sp, (clean, errors) in res.items():
        write(a.out, f"clean_{sp}.tsv", head + "# source\tparagraph\tsentence\n", clean)
        write(a.out, f"errors_{sp}.tsv", head + "# category\tstart\tend\tsource\ttext (UTF-16 offsets)\n", errors)
        cats = {}
        for e in errors:
            cats[e[0]] = cats.get(e[0], 0) + 1
        print(sp, "clean", len(clean), "words", sum(len(c[2].split()) for c in clean), "errors", len(errors), cats, file=sys.stderr)
    print("attested slips left out of the clean copy:", attested, file=sys.stderr)
    if a.local_out:
        local = [s for s in SOURCES if not s[5] and os.path.isdir(os.path.join(a.cache, s[1]))]
        if local:
            lh = ("# LOCAL ONLY - CC BY-NC-SA 4.0 sources, for measuring on this computer; never commit.\n"
                  + "".join(f"#   {s[0]}: {s[4]} ({s[3]})\n" for s in local))
            res, _ = build(a.cache, lex, local, SEED + 1, PER_CATEGORY, CLEAN_PER_SPLIT)
            clean = res["tune"][0] + res["test"][0]
            errors = res["tune"][1] + res["test"][1]
            write(a.local_out, "clean_local.tsv", lh, clean)
            write(a.local_out, "errors_local.tsv", lh, errors)
            print("local clean", len(clean), "errors", len(errors), file=sys.stderr)


if __name__ == "__main__":
    main()
