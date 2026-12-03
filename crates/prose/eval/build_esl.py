#!/usr/bin/env python3
"""Build Folio's English-learner (ESL) evaluation sets (ADR-0050 §10).

Common second-language error patterns are injected, one per sentence at a known position, into
sentences of the same permissively licensed sources as `build_eval.py` (same extraction, same
split by document: a `tune` document never gives a `test` sentence). Fixed seed.

Usage (inputs are the git clones `build_eval.py` uses, made by hand):

    python3 -I build_esl.py --cache /tmp/evaldata --lexicon ../data/lexicon.tsv \
        --irregular ../src/lexicon.rs --out ../tests/data/eval

Output: esl_tune.tsv / esl_test.tsv, ``category <TAB> start <TAB> end <TAB> source <TAB> text``
(UTF-16 offsets of the error), the same format as errors_*.tsv.

Categories (L2 patterns described in learner-English references; the wording is Folio's):
    esl_quantifier       "many studies" -> "many study", "one of the reasons" -> "one of the reason"
    esl_agreement        plural subject, singular verb: "the learners do not" -> "the learners does not"
    esl_agreement_of     a verb agreeing with the noun of an of-phrase: "the effect of these policies is" -> "are"
    esl_uncountable      "information" -> "informations", "evidence" -> "evidences", "research" -> "researches"
    esl_article_extra    "a/an" before an uncountable noun: "a knowledge", "an equipment"
    esl_article_missing  "a/an" dropped before a singular countable noun after a verb or preposition
    esl_idiom            preposition idioms: "in other hand", "discuss about", "depend of", "emphasize on"...
    esl_verb_pattern     "suggest doing" -> "suggest to do", "make them go" -> "make them to go"
    esl_since_for        present instead of present perfect with since/for: "has been ... since" -> "is ... since"
    esl_word_order       question order in an embedded question: "how the policy can work" -> "how can the policy work"

Caveats (also in the ADR): the same agent wrote these injectors and the rules that find them, and
some share word lists (uncountable nouns, idioms), so those categories are optimistic by
construction; real learner writing has several errors per sentence and other patterns.
"""
import argparse
import importlib.util
import os
import random
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("build_eval", os.path.join(HERE, "build_eval.py"))
be = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(be)

SEED = 20261203
PER_CATEGORY = 160

toks, replace, match_case, pick = be.toks, be.replace, be.match_case, be.pick


def f_of(lex, w):
    return lex.get(w.lower(), (0, ""))[1]


def singular_of(lex, w):
    """The singular of a regular plural noun, if the lexicon has it as a noun."""
    cands = []
    if w.endswith("ies"):
        cands.append(w[:-3] + "y")
    if w.endswith(("ches", "shes", "sses", "xes", "zes")):
        cands.append(w[:-2])
    if w.endswith("s") and not w.endswith("ss"):
        cands.append(w[:-1])
    for c in cands:
        if "N" in f_of(lex, c):
            return c
    return None


def plural_noun(lex, w):
    f = f_of(lex, w)
    return w.isalpha() and w.islower() and "P" in f and "N" not in f and "J" not in f and len(w) > 3


QUANT = {"many", "several", "various", "numerous", "few", "both", "these", "those", "multiple",
         "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "different"}
NOT_QUANT_NOUN = {"data", "media", "criteria", "people", "series", "species", "means", "news", "others",
                  "years", "percent"}


def inject_quantifier(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(len(t) - 1):
        w = t[i][0].lower()
        # "one of the reasons" -> "one of the reason"
        if w == "one" and i + 3 < len(t) and t[i + 1][0] == "of" and t[i + 2][0].lower() in ("the", "these", "their", "our", "its", "those"):
            n = t[i + 3]
            if plural_noun(lex, n[0]) and n[0] not in NOT_QUANT_NOUN:
                sg = singular_of(lex, n[0])
                if sg:
                    sites.append((n[1], n[2], sg))
            continue
        if w not in QUANT or (w == "few" and i > 0 and t[i - 1][0].lower() != "a"):
            continue
        if w == "different" and (i == 0 or t[i - 1][0].lower() not in ("many", "several", "two", "three")):
            continue
        n = t[i + 1]
        if not plural_noun(lex, n[0]) or n[0] in NOT_QUANT_NOUN:
            continue
        # the noun must end the phrase ("many studies show", not "many studies' results")
        nxt = t[i + 2][0] if i + 2 < len(t) else "."
        if "N" in f_of(lex, nxt) and "V" not in f_of(lex, nxt) and nxt.isalpha():
            continue
        sg = singular_of(lex, n[0])
        if sg:
            sites.append((n[1], n[2], sg))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


TO_SG = {"are": "is", "were": "was", "have": "has", "do": "does", "don't": "doesn't", "aren't": "isn't",
         "weren't": "wasn't", "haven't": "hasn't"}
TO_PL = {v: k for k, v in TO_SG.items()}
SUBJ_DETS = {"the", "these", "those", "many", "most", "some", "both", "several", "our", "their", "such", "all", "other", "few"}
HEAD_BLOCK = {"data", "media", "criteria", "people", "series", "species", "means", "news", "police",
              "statistics", "politics", "economics", "ethics", "physics", "headquarters", "others"}


def third(lex, base):
    z = base + "es" if base.endswith(("ch", "sh", "ss", "x", "o")) else (base[:-1] + "ies" if base.endswith("y") and base[-2:-1] not in "aeiou" else base + "s")
    return z if "Z" in f_of(lex, z) else None


def inject_agreement_plural(s, rng, lex):
    """A plural noun subject followed directly by its verb: make the verb singular."""
    t = toks(s)
    sites = []
    for i in range(1, len(t) - 1):
        n, v = t[i][0], t[i + 1][0]
        if not plural_noun(lex, n) or n in HEAD_BLOCK:
            continue
        p = t[i - 1][0].lower()
        # the subject starts the clause: a determiner, or the noun opens the sentence or follows a comma
        if not (p in SUBJ_DETS or (i == 1 and p not in ("of",)) or p == ","):
            if not ("J" in f_of(lex, p) and i >= 2 and t[i - 2][0].lower() in SUBJ_DETS):
                continue
        if i >= 2 and t[i - 2][0].lower() in ("of", "in", "for", "on", "with", "to", "by", "from", "and", "or", "than"):
            continue
        lv = v.lower()
        if lv in TO_SG:
            if i + 2 < len(t) and t[i + 2][0].lower() == "to" and lv in ("have", "do"):
                continue
            sites.append((t[i + 1][1], t[i + 1][2], match_case(v, TO_SG[lv])))
            continue
        fv = f_of(lex, lv)
        if v.islower() and "V" in fv and "N" not in fv and "J" not in fv and "D" not in fv and "E" not in fv:
            z = third(lex, lv)
            if z:
                sites.append((t[i + 1][1], t[i + 1][2], z))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


def inject_agreement_of(s, rng, lex):
    """"The effect of these policies is" -> "are": the verb agrees with the noun after "of"."""
    t = toks(s)
    sites = []
    for i in range(1, len(t) - 4):
        if t[i - 1][0].lower() not in ("the", "this", "each", "a", "an", "one", "every", "its", "their", "our", "that"):
            continue
        h = t[i][0]
        fh = f_of(lex, h)
        if not (h.islower() and "N" in fh and "P" not in fh and h not in HEAD_BLOCK and h not in ("number", "majority", "lot", "group", "set", "range", "variety", "kind", "type", "percent", "percentage", "proportion", "rest", "half", "total", "part", "couple")):
            continue
        if i >= 2 and t[i - 2][0].lower() in ("of", "in", "for", "on", "with", "to", "by", "from", "and", "or", "than", "at"):
            continue
        if t[i + 1][0] != "of":
            continue
        j = i + 2
        if j < len(t) and t[j][0].lower() in ("the", "these", "those", "many", "their", "our", "its", "such", "all", "both"):
            j += 1
        while j < len(t) - 1 and "J" in f_of(lex, t[j][0]) and "N" not in f_of(lex, t[j][0]):
            j += 1
        if j >= len(t) - 1 or not plural_noun(lex, t[j][0]) or t[j][0] in HEAD_BLOCK:
            continue
        k = j + 1
        if k < len(t) - 1 and "R" in f_of(lex, t[k][0]) and t[k][0].lower() in ("also", "often", "usually", "still", "now", "only", "clearly", "generally"):
            k += 1
        v = t[k][0]
        lv = v.lower()
        fv = f_of(lex, lv)
        if v.islower() and "Z" in fv and "P" not in fv and lv.endswith("s") and lv not in ("is", "was", "has", "does"):
            base = lv[:-2] if lv.endswith(("ches", "shes", "sses", "xes")) else (lv[:-3] + "y" if lv.endswith("ies") else lv[:-1])
            if "V" in f_of(lex, base):
                sites.append((t[k][1], t[k][2], base))
            continue
        if lv in ("is", "was", "has", "does", "doesn't", "isn't", "wasn't", "hasn't"):
            if lv in ("has", "does") and k + 1 < len(t) and t[k + 1][0] == "to":
                continue
            sites.append((t[k][1], t[k][2], match_case(v, TO_PL[lv])))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


UNCOUNTABLE_PLURAL = {"information": "informations", "evidence": "evidences", "research": "researches",
                      "advice": "advices", "feedback": "feedbacks", "knowledge": "knowledges",
                      "equipment": "equipments", "software": "softwares", "furniture": "furnitures",
                      "homework": "homeworks", "vocabulary": "vocabularies", "progress": "progresses",
                      "luggage": "luggages", "traffic": "traffics"}
NOUN_SLOT_BEFORE = {"the", "this", "that", "of", "some", "more", "most", "much", "any", "no", "such",
                    "our", "their", "its", "your", "his", "her", "new", "additional", "further",
                    "relevant", "useful", "important", "scientific", "personal", "enough", "all",
                    "and", "or", "about", "on", "with", "for", "from", "in", "collect", "collected",
                    "provide", "provides", "provided", "gather", "share", "shared", "use", "used"}


def inject_uncountable(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(1, len(t)):
        w = t[i][0]
        if w not in UNCOUNTABLE_PLURAL or t[i - 1][0].lower() not in NOUN_SLOT_BEFORE:
            continue
        nxt = t[i + 1][0] if i + 1 < len(t) else "."
        if nxt.isalpha() and "N" in f_of(lex, nxt) and nxt not in ("about", "on", "from", "to", "that", "for", "in", "of", "and", "or", "is", "was"):
            continue  # "research project", "information system"
        sites.append((t[i][1], t[i][2], UNCOUNTABLE_PLURAL[w]))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


MASS_EXTRA = {"knowledge", "information", "evidence", "research", "advice", "feedback", "equipment",
              "homework", "software", "furniture", "vocabulary", "luggage", "progress", "traffic"}


def inject_article_extra(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(1, len(t)):
        w = t[i][0]
        if w not in MASS_EXTRA or t[i - 1][0].lower() in be.DETERMINERS or not t[i - 1][0].isalpha():
            continue
        pf = f_of(lex, t[i - 1][0])
        prep = t[i - 1][0].lower() in ("with", "for", "about", "on", "provide", "provides", "need", "needs", "without", "into", "as", "from", "by", "gives", "give", "gave", "get", "gets", "contain", "contains", "is", "was", "requires", "require")
        if not prep and ("J" in pf or "N" in pf or "P" in pf):
            continue  # "vital information": the article would go before the adjective
        nxt = t[i + 1][0] if i + 1 < len(t) else "."
        if nxt.isalpha() and "N" in f_of(lex, nxt) and nxt not in ("about", "on", "from", "to", "that", "for", "in", "of", "and", "or"):
            continue
        sites.append(t[i][1])
    if not sites:
        return None
    a = rng.choice(sites)
    word = re.match(r"[A-Za-z]+", s[a:]).group(0)
    art = "an " if word[0] in "aeiou" else "a "
    new = s[:a] + art + s[a:]
    return new, a, a + len(art) + len(word)


# Preposition idioms. (pattern on the clean text, replacement) — the pattern is a regular
# expression on lower-case text with one group: the span replaced; the error span is the new text.
IDIOMS = [
    (r"\b(on the other hand)\b", ["in other hand", "on other hand", "in the other hand"]),
    (r"^(however|in contrast),", ["in other hand,", "on other hand,"]),
    (r"\b(discuss(?:es|ed|ing)?) (?:the|these|this|their|how|what|whether|a|an|its|our|some)\b", None),  # + about
    (r"\b(mention(?:s|ed|ing)?) (?:the|these|this|that|their|a|an|its|our)\b", None),  # + about
    (r"\b(emphasi[sz](?:e|es|ed|ing)) (?:the|that|these|this|their|a|an|its|how)\b", None),  # + on
    (r"\b(depend(?:s|ed|ing)?|dependent) on\b", ["of"]),
    (r"\b(according) to\b", ["according with"]),
    (r"\b(consist(?:s|ed)?) of\b", ["consist in"]),
    (r"\b(interested) in\b", ["interested about", "interested on"]),
    (r"\b(focus(?:es|ed|ing)?) on\b", ["in"]),
    (r"\b(aware) of\b", ["aware about"]),
    (r"\b(responsible) for\b", ["responsible of"]),
    (r"\b(similar) to\b", ["similar with"]),
    (r"\b(reach(?:es|ed)?) (?:the|a|an|their|its|our|this|these)\b", None),  # + to
    (r"\b(explain(?:s|ed)?) (?:the|how|why|what|their|its|this|these)\b", None),  # + about
    (r"\b(lack(?:s|ed)?) (?:the|a|an|any|sufficient|enough|adequate)\b", None),  # + of (verb)
    (r"\b(contact(?:s|ed)?) (?:the|their|your|a|an)\b", None),  # + with (verb)
    (r"\b(related) to\b", ["related with"]),
    (r"\b(married) to\b", ["married with"]),
    (r"\b(listen(?:s|ed)?) to\b", ["listen"]),
    (r"\b(succeed(?:s|ed)?) in\b", ["on"]),
]
INSERT_PREP = {"discuss": "about", "mention": "about", "emphasi": "on", "reach": "to", "explain": "about",
               "lack": "of", "contact": "with"}


def inject_idiom(s, rng, lex):
    low = s.lower()
    sites = []
    for pat, repl in IDIOMS:
        for m in re.finditer(pat, low):
            a, b = m.span(1)
            orig = s[a:b]
            if repl is None:
                # insert a preposition after the verb
                key = next(k for k in INSERT_PREP if orig.lower().startswith(k))
                if key == "lack" and re.search(r"\b(the|a|of|no|any|this|their|its)\s+$", low[:a]):
                    continue  # "the lack of": a noun
                if key == "contact" and re.search(r"\b(the|a|in|of|no|into)\s+$", low[:a]):
                    continue
                if key == "reach" and re.search(r"\b(the|a|of|within|out of)\s+$", low[:a]):
                    continue
                sites.append((a, b, orig + " " + INSERT_PREP[key]))
                continue
            new = rng.choice(repl)
            if pat.startswith("^"):
                # "However," -> "In other hand,"
                sites.append((0, b + 1, new[0].upper() + new[1:]))
            elif new in ("of", "in", "on"):
                # replace the preposition only
                pa = m.end(0) - len(m.group(0).split()[-1])
                sites.append((pa, m.end(0), new))
            elif new == "listen":
                sites.append((a, m.end(0), orig))
            else:
                sites.append((a, m.end(0), match_case(orig, new)))
    site = pick(rng, sites)
    if not site:
        return None
    return replace(s, *site)


ING_VERBS = {"suggest": "suggest", "suggests": "suggests", "suggested": "suggested", "recommend": "recommend",
             "recommends": "recommends", "recommended": "recommended", "avoid": "avoid", "avoids": "avoids",
             "avoided": "avoided", "consider": "consider", "considered": "considered", "enjoy": "enjoy",
             "finish": "finish", "keep": "keep", "keeps": "keeps", "kept": "kept",
             "involve": "involve", "involves": "involves", "mind": "mind",
             "prevent": None}
OBJ = {"them", "him", "her", "us", "me", "people", "students", "users", "agencies", "readers", "it",
       "voters", "members", "citizens", "children", "workers", "learners", "writers", "subscribers"}


def base_of_ing(lex, g):
    if not g.endswith("ing"):
        return None
    stem = g[:-3]
    cands = [stem[:-1]] if len(stem) > 2 and stem[-1] == stem[-2] and stem[-1] not in "ls" else []
    for c in cands + [stem, stem + "e"]:
        if c and "V" in f_of(lex, c):
            return c
    return None


def inject_verb_pattern(s, rng, lex):
    t = toks(s)
    sites = []
    for i in range(len(t) - 2):
        w = t[i][0].lower()
        if w in ING_VERBS and ING_VERBS[w] and t[i + 1][0].endswith("ing") and t[i + 1][0].islower():
            base = base_of_ing(lex, t[i + 1][0])
            if base and "G" in f_of(lex, t[i + 1][0]) and base not in ("be",) and t[i + 2][0].lower() not in ("of", ",", "."):
                sites.append((t[i + 1][1], t[i + 1][2], "to " + base))
        if w in ("make", "makes", "made", "let", "lets") and t[i + 1][0].lower() in OBJ and i + 2 < len(t):
            v = t[i + 2][0]
            fv = f_of(lex, v)
            if v.islower() and "V" in fv and "N" not in fv and "J" not in fv and "D" not in fv and "E" not in fv and v not in ("be",):
                if w == "made" and i > 0 and t[i - 1][0].lower() in ("is", "was", "are", "were", "be", "been"):
                    continue
                sites.append((t[i + 2][1], t[i + 2][2], "to " + v))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


SINCE_OBJ = re.compile(r"\b(?:(?:ever )?since (?:then|at least|its|their|the|\d|early|late|mid)|for (?:the (?:past|last)|decades|centuries|generations|years|many years|several|a long time|\d+ (?:years|decades|months)))\b", re.I)


def inject_since_for(s, rng, lex):
    m = SINCE_OBJ.search(s)
    if not m:
        return None
    head = s[:m.start()]
    sites = []
    for mm in re.finditer(r"\b(has|have) been\b", head):
        subj_pl = mm.group(1) == "have"
        sites.append((mm.start(), mm.end(), "are" if subj_pl else "is"))
    for mm in re.finditer(r"\b(has|have) ([a-z]+ed)\b", head):
        base = None
        p = mm.group(2)
        for c in (p[:-2], p[:-1], p[:-3] + "y" if p.endswith("ied") else None, p[:-3] if len(p) > 4 and p[-3] == p[-4] else None):
            if c and "V" in f_of(lex, c) and "D" not in f_of(lex, c):
                base = c
                break
        if not base:
            continue
        sing = mm.group(1) == "has"
        new = third(lex, base) if sing else base
        if new:
            sites.append((mm.start(), mm.end(), new))
    # only the main clause before since/for, at most 12 words before
    sites = [x for x in sites if len(s[x[1]:m.start()].split()) <= 12]
    site = pick(rng, sites)
    return replace(s, *site) if site else None


EMBED_VERBS = r"(?:know|knows|knew|understand|understood|explain|explains|explained|ask|asks|asked|wonder|wondered|determine|determines|determined|show|shows|showed|describe|describes|described|examine|examined|consider|decide|decided|discuss|discussed|learn|learned|see|tell|tells|told|unclear|clear|sure|question|about|on|of)"
EMBED = re.compile(r"\b" + EMBED_VERBS + r" (how|what|why|where|when|whether) ((?:the|a|an|this|these|those|their|its|our|they|we|it|he|she|people|students|voters|agencies)(?: [a-z]+){0,2}?) (can|could|will|would|should|must|may|might|is|are|was|were|has|have) ([a-z]+)\b")


def inject_word_order(s, rng, lex):
    sites = []
    for m in EMBED.finditer(s):
        wh, subj, aux, nxt = m.group(1), m.group(2), m.group(3), m.group(4)
        if wh == "whether":
            continue
        words = subj.split()
        if any(x in words for x in ("and", "or", "of", "that", "which", "who")):
            continue
        if words[0] in ("they", "we", "it", "he", "she", "people", "students", "voters", "agencies"):
            if len(words) > 1:
                continue
        elif any(("V" in f_of(lex, x) or "D" in f_of(lex, x)) and "N" not in f_of(lex, x) for x in words[1:]):
            continue
        if aux in ("is", "are", "was", "were", "has", "have") and nxt in ("the", "a", "an"):
            continue  # "what the problem is the..." is ambiguous
        a = m.start(2)
        b = m.end(3)
        # "how the policy can work" -> "how can the policy work"
        sites.append((a, b, aux + " " + subj))
    site = pick(rng, sites)
    return replace(s, *site) if site else None


INJECT = [
    ("esl_quantifier", inject_quantifier),
    ("esl_agreement", inject_agreement_plural),
    ("esl_agreement_of", inject_agreement_of),
    ("esl_uncountable", inject_uncountable),
    ("esl_article_extra", inject_article_extra),
    ("esl_article_missing", be.inject_missing_article),
    ("esl_idiom", inject_idiom),
    ("esl_verb_pattern", inject_verb_pattern),
    ("esl_since_for", inject_since_for),
    ("esl_word_order", inject_word_order),
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", required=True)
    ap.add_argument("--lexicon", required=True)
    ap.add_argument("--irregular", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    lex = be.load_lexicon(a.lexicon)
    be.load_irregular(a.irregular)
    perm = [s for s in be.SOURCES if s[5] and os.path.isdir(os.path.join(a.cache, s[1]))]
    rng = random.Random(SEED)
    pools = {"tune": [], "test": []}
    for src in perm:
        for doc_id, ps in be.documents(a.cache, src):
            sp = be.split_of(doc_id)
            for p in ps:
                for x in be.split_sentences(p):
                    if be.good_sentence(x) and not any(att in x for att in be.ATTESTED):
                        pools[sp].append((src[0], x))
    licences = "".join(f"#   {s[0]}: {s[4]} ({s[3]})\n" for s in be.SOURCES if s[5])
    head = ("# Generated by crates/prose/eval/build_esl.py (seed %d); do not edit by hand.\n"
            "# English-learner error patterns injected into sentences of (see ADR-0050 §10):\n%s"
            "# category\tstart\tend\tsource\ttext (UTF-16 offsets)\n" % (SEED, licences))
    for sp in ("tune", "test"):
        pool = list(pools[sp])
        rng.shuffle(pool)
        rows = []
        used = set()
        for cat, f in INJECT:
            n = 0
            for k, (sid, x) in enumerate(pool):
                if n >= PER_CATEGORY:
                    break
                if k in used:
                    continue
                r = f(x, rng, lex)
                if not r:
                    continue
                new, s0, s1 = r
                if new == x or s0 >= s1:
                    continue
                used.add(k)
                rows.append((cat, be.utf16(new, s0), be.utf16(new, s1), sid, new))
                n += 1
        be.write(a.out, f"esl_{sp}.tsv", head, rows)
        cats = {}
        for r in rows:
            cats[r[0]] = cats.get(r[0], 0) + 1
        print(sp, "sentences in pool", len(pool), "errors", len(rows), cats, file=sys.stderr)


if __name__ == "__main__":
    main()
