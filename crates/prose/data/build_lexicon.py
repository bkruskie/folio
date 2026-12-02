#!/usr/bin/env python3
"""Build Folio's English lexicon (crates/prose/data/lexicon.tsv) from permissively licensed data.

Run offline, once, when the word list is updated. Inputs (downloaded by hand, never at build time):

  --us DIR      npm package `dictionary-en` 4.0.0: SCOWL en_US Hunspell dictionary (size 60),
                licence "(MIT AND BSD)" -- the SCOWL licence, see data/LICENSE-SCOWL.txt.
  --gb DIR      npm package `dictionary-en-gb` 3.0.0: SCOWL en_GB-ise Hunspell dictionary, same licence.
  --spacy DIR   PyPI package `spacy-lookups-data` 1.0.5 (MIT), its `data/` folder:
                en_lemma_index / en_lemma_exc (WordNet 3.0 lemmas by part of speech, WordNet licence,
                see data/LICENSE-WordNet.txt) and en_lexeme_prob (word log-probabilities, used only to
                derive a coarse 0-99 frequency score per word: a statistic, not the source text).

Output, one word form per line:  word <TAB> freq <TAB> flags
  freq  : round(10 * Zipf frequency), 0-99 (0 = unknown)
  flags : u = American only, b = British only (neither = both varieties)
          N noun singular, P noun plural, V verb base, Z verb 3rd singular, D verb past,
          E past participle, G -ing form, J adjective, C comparative, S superlative, R adverb,
          w = rare (WordNet only: accepted, never offered as a suggestion)
"""
import argparse, gzip, json, math, os, re, sys

def parse_aff(path):
    rules = {}
    cross = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            p = line.split()
            if len(p) >= 4 and p[0] in ("SFX", "PFX") and p[2] in ("Y", "N") and len(p) == 4:
                cross[p[1]] = (p[0], p[2] == "Y")
                rules.setdefault(p[1], [])
            elif len(p) >= 5 and p[0] in ("SFX", "PFX"):
                kind, flag, strip, add, cond = p[0], p[1], p[2], p[3], p[4]
                strip = "" if strip == "0" else strip
                add = "" if add == "0" else add.split("/")[0]
                rx = re.compile((cond + "$") if kind == "SFX" else ("^" + cond))
                rules.setdefault(flag, []).append((kind, strip, add, rx))
    return rules, cross

def apply(word, flag, rules):
    out = []
    for kind, strip, add, rx in rules.get(flag, []):
        if kind == "SFX":
            if rx.search(word) and word.endswith(strip):
                out.append(word[: len(word) - len(strip)] + add)
        else:
            if rx.search(word) and word.startswith(strip):
                out.append(add + word[len(strip):])
    return out

def expand(d):
    """Expand a Hunspell dictionary: {form: set of (stem, suffix flag or '')}."""
    rules, cross = parse_aff(os.path.join(d, "index.aff"))
    forms = {}
    with open(os.path.join(d, "index.dic"), encoding="utf-8") as f:
        next(f)
        for line in f:
            line = line.strip()
            if not line:
                continue
            word, _, flags = line.partition("/")
            if any(c.isdigit() for c in word) or "!" in flags:
                continue
            word = word.replace("’", "'")
            forms.setdefault(word, set()).add((word, ""))
            sfx = [c for c in flags if c in cross and cross[c][0] == "SFX"]
            pfx = [c for c in flags if c in cross and cross[c][0] == "PFX"]
            for s in sfx:
                for w in apply(word, s, rules):
                    forms.setdefault(w, set()).add((word, s))
            for p in pfx:
                for w in apply(word, p, rules):
                    forms.setdefault(w, set()).add((w, ""))
                    for s in sfx:
                        if cross[s][1] and cross[p][1]:
                            for w2 in apply(w, s, rules):
                                forms.setdefault(w2, set()).add((w, s))
    return forms

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--us", required=True)
    ap.add_argument("--gb", required=True)
    ap.add_argument("--spacy", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    us = expand(a.us)
    gb = expand(a.gb)
    sp = a.spacy
    index = json.load(gzip.open(os.path.join(sp, "en_lemma_index.json.gz")))
    exc = json.load(gzip.open(os.path.join(sp, "en_lemma_exc.json.gz")))
    prob = json.load(gzip.open(os.path.join(sp, "en_lexeme_prob.json.gz")))
    pos = {"noun": set(), "verb": set(), "adj": set(), "adv": set()}
    for k, v in index.items():
        for w in v:
            if re.fullmatch(r"[a-z][a-z'-]*", w):
                pos[k].add(w)

    def freq(w):
        lp = max(prob.get(w, -99.0), prob.get(w.lower(), -99.0), prob.get(w.capitalize(), -99.0))
        if lp <= -90:
            return 0
        z = lp / math.log(10) + 9
        return max(1, min(99, round(z * 10)))

    tags = {}
    def tag(w, t):
        tags.setdefault(w, set()).update(t)

    for forms in (us, gb):
        for form, origins in forms.items():
            lw = form.lower()
            for stem, sfx in origins:
                ls = stem.lower()
                isn, isv, isj = ls in pos["noun"], ls in pos["verb"], ls in pos["adj"]
                if sfx == "":
                    t = set()
                    if lw in pos["noun"]: t.add("N")
                    if lw in pos["verb"]: t.add("V")
                    if lw in pos["adj"]: t.add("J")
                    if lw in pos["adv"]: t.add("R")
                    tag(form, t)
                elif sfx == "S":
                    t = set()
                    if isn or not isv: t.add("P")
                    if isv: t.add("Z")
                    tag(form, t)
                elif sfx == "D":
                    tag(form, {"D", "E"})
                elif sfx == "G":
                    tag(form, {"G"})
                elif sfx == "R":
                    tag(form, {"C"} if isj else {"N"})
                elif sfx == "T":
                    tag(form, {"S"})
                elif sfx == "Y":
                    tag(form, {"R"})
                elif sfx in ("Z", "X", "J"):
                    tag(form, {"P"})
                elif sfx in ("P", "L", "H", "N"):
                    tag(form, {"N"})
                elif sfx in ("V", "B"):
                    tag(form, {"J"})
                elif sfx == "M":
                    tag(form, set())
    # Irregular forms from WordNet's exception lists.
    for k, t in (("noun", "P"), ("adj", "C")):
        for form in exc.get(k, {}):
            if form in tags and re.fullmatch(r"[a-z'-]+", form):
                if k == "adj":
                    t = "S" if form.endswith("st") else "C"
                tags[form].add(t)
    for form, bases in exc.get("verb", {}).items():
        if form in tags:
            tags[form].update({"D", "E"} if not form.endswith("ing") else {"G"})

    # Possessive forms are recognised by rule, not stored.
    both = set(us) | set(gb)
    words = {w for w in both if not (w.endswith("'s") and w[:-2] in both)}
    rare = set()
    letters = "abcdefghijklmnopqrstuvwxyz"
    def near_common(w):
        fw = freq(w)
        cands = set()
        for i in range(len(w) + 1):
            if i < len(w):
                cands.add(w[:i] + w[i + 1:])
                if i + 1 < len(w):
                    cands.add(w[:i] + w[i + 1] + w[i] + w[i + 2:])
                for c in letters:
                    cands.add(w[:i] + c + w[i + 1:])
            for c in letters:
                cands.add(w[:i] + c + w[i:])
        # two deletions ("publically" / "publicly")
        for i in range(len(w)):
            d1 = w[:i] + w[i + 1:]
            for j in range(len(d1)):
                cands.add(d1[:j] + d1[j + 1:])
        cands.discard(w)
        return any(c in words and freq(c) > fw for c in cands)
    for k in ("noun", "verb", "adj", "adv"):
        for w in pos[k]:
            if "-" in w or "'" in w or len(w) < 3 or w in words:
                continue
            if w.capitalize() in words or w.upper() in words:
                continue
            # A rare word one slip away from a common word is more likely that slip
            # ("publically" for "publicly"): not accepted.
            if near_common(w):
                continue
            if freq(w) >= 15:
                rare.add(w)
                tags.setdefault(w, set()).add({"noun": "N", "verb": "V", "adj": "J", "adv": "R"}[k])

    # Folio's own supplement: academic terms SCOWL size 60 lacks (written for Folio).
    supplement = {}
    sup_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "academic.txt")
    with open(sup_path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#")[0].strip()
            if line:
                w, _, t = line.partition(" ")
                supplement[w] = t.strip()
    order = "NPVZDEGJCSR"
    with open(a.out, "w", encoding="utf-8") as f:
        for w in sorted(words | rare | supplement.keys()):
            fl = ""
            if w in us and w not in gb: fl += "u"
            if w in gb and w not in us: fl += "b"
            if w in rare: fl += "w"
            t = tags.get(w, set()) | set(supplement.get(w, ""))
            fl += "".join(c for c in order if c in t)
            f.write(f"{w}\t{freq(w)}\t{fl}\n")
    print(f"{len(words | rare)} forms ({len(rare)} rare WordNet lemmas)", file=sys.stderr)

if __name__ == "__main__":
    main()
