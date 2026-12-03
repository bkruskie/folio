#!/usr/bin/env python3
"""Build Folio's context statistics for real-word errors (`confusion.tsv`, ADR-0050 §11).

For each word in a small list of confusion sets (from/form, were/where, of/off, then/than…),
count the words (or word classes) right before and after it, and two before and two after, in
permissively licensed prose. Folio's grammar engine compares the words of a set in a sentence's
context with these counts (naive Bayes) and suggests the other word only when the context
strongly prefers it.

The counts are statistics, not text: no sentence can be rebuilt from them. They are derived from
the **tune** documents only (the same split as `eval/build_eval.py`), so the test split stays
unseen. Sources and licences: `../tests/data/eval/LICENSES.txt`.

Usage (inputs are the git clones `eval/build_eval.py` uses, made by hand):

    python3 -I build_confusion.py --cache /tmp/evaldata --lexicon lexicon.tsv --out confusion.tsv
"""
import argparse
import collections
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("build_eval", os.path.join(HERE, "..", "eval", "build_eval.py"))
be = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(be)

# Each line a confusion set. Keep in step with `grammar/confusion.rs` (it reads the sets from
# the file's header).
SETS = [
    "from form", "were where", "of off", "now know", "though through thorough", "an and",
    "are our", "which witch", "weather whether", "then than", "their there", "affect effect",
    "affects effects", "lose loose", "accept except", "principle principal", "principles principals",
    "complement compliment", "complements compliments", "whose who's", "passed past", "cite site sight",
    "cited sited", "discrete discreet", "elicit illicit", "proceed precede", "adverse averse",
    "advice advise", "breath breathe", "quite quiet", "counsel council", "to too", "its it's",
    "your you're", "lead led", "later latter", "chose choose", "loss lose", "personal personnel",
    "moral morale", "casual causal", "conscience conscious", "ensure insure", "emigrate immigrate",
    "eminent imminent", "if of",
]

TOKEN = re.compile(r"[A-Za-z]+(?:['’][A-Za-z]+)*|\d+(?:[.,]\d+)*|[^\sA-Za-z\d]")
VOCAB_SIZE = 1500
MIN_COUNT = 2


def classes(lexicon_path):
    flags = collections.defaultdict(str)
    with open(lexicon_path, encoding="utf-8") as f:
        for line in f:
            w, _freq, fl = (line.rstrip("\n").split("\t") + ["", ""])[:3]
            flags[w.lower()] += fl
    return flags


def word_class(w, flags):
    """A coarse class for a word outside the vocabulary; the same mapping as `confusion.rs`."""
    if w[0].isdigit():
        return "<NUM>"
    if not w[0].isalpha():
        return "<SYM>"
    f = flags.get(w, "")
    if "P" in f and "N" not in f:
        return "<PL>"
    if "N" in f and ("V" in f or "Z" in f):
        return "<NV>"
    if "N" in f:
        return "<N>"
    if "G" in f:
        return "<ING>"
    if "D" in f or "E" in f:
        return "<ED>"
    if "Z" in f:
        return "<Z>"
    if "V" in f:
        return "<V>"
    if "J" in f:
        return "<J>"
    if "R" in f:
        return "<R>"
    return "<UNK>"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", required=True)
    ap.add_argument("--lexicon", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    flags = classes(a.lexicon)
    sents = []
    for src in be.SOURCES:
        if not src[5] or not os.path.isdir(os.path.join(a.cache, src[1])):
            continue
        for doc_id, ps in be.documents(a.cache, src):
            if be.split_of(doc_id) != "tune":
                continue
            for p in ps:
                for x in be.split_sentences(p):
                    toks = []
                    for k, m in enumerate(TOKEN.finditer(x)):
                        t = m.group(0).replace("’", "'")
                        # A capital at the start of a sentence is not a name.
                        toks.append(t.lower() if k == 0 or not t[0].isupper() else "<CAP>")
                    sents.append(toks)
    freq = collections.Counter(t for s in sents for t in s)
    vocab = {w for w, _ in freq.most_common(VOCAB_SIZE)}
    words = sorted({w for line in SETS for w in line.split()})

    def ctx(t):
        if t in ("<S>", "</S>", "<CAP>"):
            return t
        return t if t in vocab else word_class(t, flags)

    # How often each singular noun stands without a determiner ("bare") — for the missing-article
    # rule: a noun that almost always has "a", "an" or "the" in edited prose needs one.
    dets = {"a", "an", "the", "this", "that", "these", "those", "each", "every", "some", "any", "no",
            "another", "either", "neither", "my", "your", "his", "her", "its", "our", "their", "whose",
            "one", "per", "which", "what", "such", "own", "first", "second", "third", "last", "next",
            "same", "<CAP>", "'s", "s"}
    bare = collections.Counter()
    seen_n = collections.Counter()
    for s in sents:
        for i, t in enumerate(s):
            f = flags.get(t, "")
            if not t.isalpha() or "N" not in f or "P" in f or "V" in f or "J" in f:
                continue
            j = i - 1
            while j >= 0 and i - j <= 4 and s[j] not in dets and s[j].isalpha() and any(c in flags.get(s[j], "") for c in "JNE") and s[j] not in ("of", "and", "or", "to", "in", "for", "with", "as", "is", "was", "by", "on", "from"):
                j -= 1
            prev = s[j] if j >= 0 else "<S>"
            # a noun before another noun is a modifier ("survey data")
            nxt = s[i + 1] if i + 1 < len(s) else "."
            if "N" in flags.get(nxt, "") or "P" in flags.get(nxt, ""):
                continue
            seen_n[t] += 1
            if prev not in dets and not prev[0].isdigit() and not prev.endswith("'s"):
                bare[t] += 1
    counts = collections.defaultdict(collections.Counter)
    uni = collections.Counter()
    for s in sents:
        p = ["<S>", "<S>"] + s + ["</S>", "</S>"]
        for i in range(2, len(p) - 2):
            w = p[i]
            if w not in words:
                continue
            uni[w] += 1
            counts[w]["L1=" + ctx(p[i - 1])] += 1
            counts[w]["R1=" + ctx(p[i + 1])] += 1
            counts[w]["L2=" + ctx(p[i - 2])] += 1
            counts[w]["R2=" + ctx(p[i + 2])] += 1
    with open(a.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("# Generated by crates/prose/data/build_confusion.py; do not edit by hand.\n")
        f.write("# Context counts for confusion sets, from the tune documents of Folio's evaluation sources\n")
        f.write("# (OpenStax CC BY 4.0; NIST and GSA US Government works). Statistics only. ADR-0050 §11.\n")
        f.write("# sentences %d, words %d, vocabulary %d\n" % (len(sents), sum(len(s) for s in sents), len(vocab)))
        for line in SETS:
            f.write("set\t" + line + "\n")
        f.write("vocab\t" + " ".join(sorted(vocab)) + "\n")
        for w in words:
            f.write("word\t%s\t%d\n" % (w, uni[w]))
            for k, c in sorted(counts[w].items()):
                if c >= MIN_COUNT:
                    f.write("%s\t%s\t%d\n" % (w, k, c))
    with open(a.out, "a", encoding="utf-8", newline="\n") as f:
        for t in sorted(seen_n):
            if seen_n[t] >= 3:
                f.write("bare\t%s\t%d\t%d\n" % (t, seen_n[t], bare[t]))
    print("sentences", len(sents), "confusion words seen", sum(1 for w in words if uni[w]), file=sys.stderr)


if __name__ == "__main__":
    main()
