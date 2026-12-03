#!/usr/bin/env python3
"""Build Folio's verb complement table (crates/prose/data/verbframes.tsv) from Princeton WordNet
3.1's verb frames (WordNet licence, data/LICENSE-WordNet.txt: permissive, attribution kept).

Run offline, once, when the data is updated. Inputs (downloaded by hand, never at build time):
the WordNet 3.1 database folder (`dict/`, or NLTK's `wordnet31.zip` unpacked: data.verb and
index.sense are read) and Folio's own lexicon (only verbs the lexicon knows are kept).

    python3 -I build_verbframes.py --wn /path/to/wordnet31 --lexicon lexicon.tsv --out verbframes.tsv

WordNet lists, for every sense of a verb, the sentence frames it takes ("Somebody ----s
something", "Somebody ----s PP", "Somebody ----s that CLAUSE"…). Each sense is weighted by how
often it was tagged in WordNet's semantic concordance (index.sense; an untagged sense counts 0.5
divided by its sense number), so a verb's common senses decide. Output, one verb per line:

  lemma <TAB> object <TAB> alone <TAB> clause

(a lemma may be a prepositional verb of two words, "account for", "rely on"; its columns are those
of the verb with its preposition)
each a share 0-100 of the verb's weighted senses: `object` = senses with a direct object (frames
8-11, 14-21, 24, 25, 30, 31, and 5), `alone` = senses with no object (1-4, 12, 13, 22, 23, 27),
`clause` = senses taking a that-clause (26, 34). A sense may count in several columns. These are
statistics derived from WordNet, not its text.
"""
import argparse
import collections
import os

OBJECT = {5, 8, 9, 10, 11, 14, 15, 16, 17, 18, 19, 20, 21, 24, 25, 30, 31}
ALONE = {1, 2, 3, 4, 12, 13, 22, 23, 27}
CLAUSE = {26, 34}
PREPS = {"for", "on", "upon", "with", "to", "from", "in", "into", "about", "at", "of", "over",
         "through", "against", "after", "toward", "towards", "across", "like"}


def lexicon_verbs(path):
    verbs = set()
    with open(path, encoding="utf-8") as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) >= 3 and "V" in p[2] and p[0].islower():
                verbs.add(p[0])
    return verbs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wn", required=True)
    ap.add_argument("--lexicon", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    known = lexicon_verbs(a.lexicon)
    # (lemma, synset offset) -> (sense number, tag count)
    sense = {}
    with open(os.path.join(a.wn, "index.sense"), encoding="utf-8") as f:
        for line in f:
            key, off, num, cnt = line.split()
            lemma, rest = key.split("%", 1)
            if rest[0] != "2":
                continue
            sense[(lemma, off)] = (int(num), int(cnt))
    weight = collections.defaultdict(lambda: [0.0, 0.0, 0.0, 0.0])  # total, object, alone, clause
    with open(os.path.join(a.wn, "data.verb"), encoding="utf-8") as f:
        for line in f:
            if line.startswith("  "):
                continue
            body = line.split(" | ", 1)[0].split()
            off = body[0]
            w_cnt = int(body[3], 16)
            words = [body[4 + 2 * i].lower() for i in range(w_cnt)]
            k = 4 + 2 * w_cnt
            p_cnt = int(body[k])
            k += 1 + 4 * p_cnt
            f_cnt = int(body[k])
            k += 1
            frames = collections.defaultdict(set)  # word number (0 = all) -> frames
            for _ in range(f_cnt):
                assert body[k] == "+"
                frames[int(body[k + 2], 16)].add(int(body[k + 1]))
                k += 3
            for i, w in enumerate(words, start=1):
                # single verbs, and prepositional verbs of two words ("account_for", "rely_on")
                if "_" in w:
                    head, _, prep = w.partition("_")
                    if "_" in prep or prep not in PREPS or head not in known:
                        continue
                    w = f"{head} {prep}"
                elif w not in known:
                    continue
                fr = frames[0] | frames[i]
                num, cnt = sense.get((w, off), (9, 0))
                wt = cnt if cnt > 0 else 0.5 / num
                acc = weight[w]
                acc[0] += wt
                acc[1] += wt * bool(fr & OBJECT)
                acc[2] += wt * bool(fr & ALONE)
                acc[3] += wt * bool(fr & CLAUSE)
    with open(a.out, "w", encoding="utf-8") as out:
        out.write(
            "# Verb complements from Princeton WordNet 3.1 verb frames (WordNet licence, see\n"
            "# LICENSE-WordNet.txt); built by build_verbframes.py. Lemma (or verb + preposition), then\n"
            "# the share (0-100) of the verb's senses, weighted by tag counts, that take an object / no\n"
            "# object / a that-clause.\n"
        )
        for w in sorted(weight):
            t, o, al, c = weight[w]
            if t <= 0:
                continue
            out.write(f"{w}\t{round(100 * o / t)}\t{round(100 * al / t)}\t{round(100 * c / t)}\n")


if __name__ == "__main__":
    main()
