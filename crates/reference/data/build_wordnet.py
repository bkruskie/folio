#!/usr/bin/env python3
"""Build Folio's built-in dictionary and thesaurus (crates/reference/data/wordnet.tsv.xz) from
Princeton WordNet 3.1 (WordNet licence, data/LICENSE-WordNet.txt: permissive, attribution kept).

Run offline, once, when the data is updated. Input (downloaded by hand, never at build time): the
WordNet 3.1 database folder (`dict/`, or NLTK's `wordnet31.zip` unpacked), which holds
data.{noun,verb,adj,adv}, index.{noun,verb,adj,adv}, {noun,verb,adj,adv}.exc and lexnames.

    python3 build_wordnet.py --wn /path/to/wordnet31 --out wordnet.tsv
    xz -9e -T1 wordnet.tsv

Output (UTF-8, tab-separated, one record per line):

  L  lexfile-number  lexfile-name                         (noun.animal, verb.motion…)
  S  pos  lexfile  lemmas  definition  examples  pointers  labels
       pos       n, v, a (adjective), s (satellite adjective), r (adverb)
       lemmas    '|'-separated, spaces for underscores, WordNet's own capitalisation, markers
                 such as "(p)" removed
       examples  '|'-separated, without their quotation marks
       pointers  space-separated  symbol:target[:source-word:target-word]  (target = the target
                 synset's line number among S lines, from 0; word numbers from 1, 0 = whole synset)
                 kept: ! @ @i & ^ + \\ = $ * > <   (hyponyms are the reverse of @ and @i)
       labels    space-separated kind:word-number:text with spaces as '_'  (kind u = usage, such as
                 colloquialism or slang; r = region; c = topic). Domain pointers become labels.
  I  lemma  pos  synsets            (lemma in lower case; synsets in WordNet's sense order)
  X  pos  inflected  base[|base]    (WordNet's exception lists: "children" → "child")
"""
import argparse, os, re, sys

POS_FILES = (("noun", "n"), ("verb", "v"), ("adj", "a"), ("adv", "r"))
KEEP = {"!", "@", "@i", "&", "^", "+", "\\", "=", "$", "*", ">", "<"}
DOMAIN = {";u": "u", ";r": "r", ";c": "c"}


def clean_lemma(w):
    w = re.sub(r"\((a|p|ip)\)$", "", w)
    return w.replace("_", " ")


def parse_gloss(g):
    g = g.strip()
    defs, examples = [], []
    for part in re.split(r';\s*(?=")', g):
        part = part.strip()
        if part.startswith('"'):
            # one example per quoted run ("…"; "…" may also be joined by commas)
            for ex in re.findall(r'"([^"]*)"', part):
                if ex.strip():
                    examples.append(ex.strip())
        elif part:
            defs.append(part.rstrip(";").strip())
    return "; ".join(defs), examples


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wn", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    wn = a.wn

    lexnames = []
    with open(os.path.join(wn, "lexnames"), encoding="utf-8") as f:
        for line in f:
            p = line.split()
            if len(p) >= 2:
                lexnames.append((int(p[0]), p[1]))

    # First pass: every synset, keyed by (pos letter of the file, offset).
    synsets = []
    key_index = {}
    for fname, fpos in POS_FILES:
        with open(os.path.join(wn, "data." + fname), encoding="utf-8") as f:
            for line in f:
                if line.startswith(" "):
                    continue  # licence header
                head, _, gloss = line.partition(" | ")
                p = head.split()
                offset, lexfile, ss_type = p[0], int(p[1]), p[2]
                wcnt = int(p[3], 16)
                words = []
                i = 4
                for _ in range(wcnt):
                    words.append(clean_lemma(p[i]))
                    i += 2
                pcnt = int(p[i])
                i += 1
                ptrs = []
                for _ in range(pcnt):
                    sym, toff, tpos, st = p[i], p[i + 1], p[i + 2], p[i + 3]
                    i += 4
                    ptrs.append((sym, toff, tpos, int(st[:2], 16), int(st[2:], 16)))
                definition, examples = parse_gloss(gloss)
                key_index[(fpos, offset)] = len(synsets)
                synsets.append(dict(pos=ss_type, lexfile=lexfile, words=words, definition=definition,
                                    examples=examples, ptrs=ptrs))

    def file_pos(p):
        return "a" if p == "s" else p

    out = open(a.out, "w", encoding="utf-8")
    out.write("# Folio dictionary and thesaurus, derived from Princeton WordNet 3.1 (see LICENSE-WordNet.txt)\n")
    for n, name in lexnames:
        out.write(f"L\t{n}\t{name}\n")
    for s in synsets:
        ptrs, labels = [], []
        for sym, toff, tpos, src, tgt in s["ptrs"]:
            t = key_index.get((file_pos(tpos), toff))
            if t is None:
                continue
            if sym in DOMAIN:
                name = synsets[t]["words"][0].replace(" ", "_")
                labels.append(f"{DOMAIN[sym]}:{src}:{name}")
            elif sym in KEEP:
                ptrs.append(f"{sym}:{t}" + (f":{src}:{tgt}" if src or tgt else ""))
        for field in [s["definition"]] + s["examples"] + s["words"]:
            assert "\t" not in field and "\n" not in field
        examples = "|".join(e.replace("|", "/") for e in s["examples"])
        out.write("\t".join(["S", s["pos"], str(s["lexfile"]), "|".join(s["words"]), s["definition"],
                             examples, " ".join(ptrs), " ".join(labels)]) + "\n")
    for fname, fpos in POS_FILES:
        with open(os.path.join(wn, "index." + fname), encoding="utf-8") as f:
            for line in f:
                if line.startswith(" "):
                    continue
                p = line.split()
                lemma, pos, scnt, pcnt = p[0], p[1], int(p[2]), int(p[3])
                offs = p[4 + pcnt + 2:]
                assert len(offs) == scnt, line
                idx = [str(key_index[(fpos, o)]) for o in offs]
                out.write(f"I\t{lemma.replace('_', ' ')}\t{fpos}\t{' '.join(idx)}\n")
        with open(os.path.join(wn, fname + ".exc"), encoding="utf-8") as f:
            for line in f:
                p = line.split()
                if len(p) >= 2:
                    out.write(f"X\t{fpos}\t{p[0].replace('_', ' ')}\t{'|'.join(x.replace('_', ' ') for x in p[1:])}\n")
    out.close()
    print(f"{len(synsets)} synsets", file=sys.stderr)


if __name__ == "__main__":
    main()
