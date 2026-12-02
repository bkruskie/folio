#!/usr/bin/env python3
"""Convert a Wiktionary extract into a Folio dictionary pack (.folio-dict).

Input: a JSONL file (optionally .gz) in the shape published by kaikki.org (wiktextract), e.g.
`kaikki.org-dictionary-English.jsonl`, downloaded by hand from https://kaikki.org/dictionary/English/.
One JSON object per line with `word`, `pos`, `senses` (`glosses`, `tags`, `qualifier`, `examples`),
`etymology_text`, `forms` and `sounds`.

Output: a SQLite file in Folio's pack format (crates/reference/src/pack.rs):
  pack_manifest(key, value)   format, id, kind, name, version, licence, attribution, ... ,
                              entries, content_sha256
  entries(id, word, key, body) body = Folio's PackEntry as JSON
content_sha256 = SHA-256 over "{id}\t{word}\t{key}\t{body}\n" for every entry in id order.

Licence: Wiktionary's text is CC BY-SA 4.0 (and GFDL). The pack is separate data, distributed
apart from Folio's MIT code; Folio shows its licence and attribution on every entry. Do not commit
generated packs or the input data to Folio's repository (a small test sample written for Folio is
the only exception).

    python3 build_wiktionary_pack.py --in kaikki.org-dictionary-English.jsonl.gz \
        --out wiktionary-en.folio-dict --data-date 2026-11-20
"""
import argparse, datetime, gzip, hashlib, json, os, sqlite3, sys

FORMAT = "folio.reference-pack/1"
# Labels shown to students (Wiktionary's tags are many; these are the ones about use and place).
LABELS = {
    "slang", "informal", "colloquial", "vulgar", "derogatory", "offensive", "humorous", "dated",
    "archaic", "obsolete", "rare", "nonstandard", "euphemistic", "figuratively", "Internet",
    "neologism", "regional", "dialectal", "UK", "US", "Australia", "Canada", "Ireland", "India",
    "New-Zealand", "Scotland", "South-Africa", "African-American-Vernacular", "Multicultural-London-English",
    "ethnic", "slur", "jargon", "misspelling", "abbreviation", "acronym", "initialism", "formal", "literary", "poetic", "childish", "Britain", "British", "American",
}


def key_of(word):
    w = word.replace("_", " ").replace("\xa0", " ").replace("’", "'")
    return " ".join(w.split()).lower()


def clip(s, n):
    s = (s or "").strip()
    return s if len(s) <= n else s[:n] + "…"


def convert(obj):
    word = (obj.get("word") or "").strip()
    if not word or len(word) > 200:
        return None
    senses = []
    for s in obj.get("senses") or []:
        glosses = [clip(g, 1200) for g in (s.get("glosses") or s.get("raw_glosses") or []) if g and g.strip()]
        if not glosses:
            continue
        labels = []
        for t in s.get("tags") or []:
            if t in LABELS and t not in labels:
                labels.append(t)
        q = (s.get("qualifier") or "").strip()
        if q and q not in labels:
            labels.append(clip(q, 80))
        examples = []
        for ex in s.get("examples") or []:
            text = clip(ex.get("text") if isinstance(ex, dict) else str(ex), 600)
            if not text:
                continue
            ref = ex.get("ref") if isinstance(ex, dict) else None
            examples.append(f"{text} — {clip(ref, 300)}" if ref else text)
            if len(examples) >= 4:
                break
        senses.append({"glosses": glosses[:6], "labels": labels[:12], "examples": examples})
        if len(senses) >= 60:
            break
    if not senses:
        return None
    forms = []
    for f in obj.get("forms") or []:
        form = (f.get("form") or "").strip()
        tags = [t for t in (f.get("tags") or []) if t not in ("table-tags", "inflection-template")]
        if form and form != word and "romanization" not in tags and len(forms) < 24:
            forms.append(f"{form} ({', '.join(tags)})" if tags else form)
    sounds = [s["ipa"] for s in (obj.get("sounds") or []) if isinstance(s, dict) and s.get("ipa")][:6]
    return {
        "word": word,
        "pos": obj.get("pos") or None,
        "etymology": clip(obj.get("etymology_text"), 2000) or None,
        "senses": senses,
        "forms": forms,
        "pronunciations": sounds,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--in", dest="inp", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--data-date", required=True, help="date of the Wiktionary dump the extract was made from (YYYY-MM-DD)")
    ap.add_argument("--lang-code", default="en")
    ap.add_argument("--id", default=None)
    ap.add_argument("--version", default=None)
    a = ap.parse_args()
    datetime.date.fromisoformat(a.data_date)
    if os.path.exists(a.out):
        sys.exit(f"{a.out} exists; choose a new name")
    opener = gzip.open if a.inp.endswith(".gz") else open
    db = sqlite3.connect(a.out)
    db.executescript(
        "CREATE TABLE pack_manifest (key TEXT PRIMARY KEY, value TEXT NOT NULL);"
        "CREATE TABLE entries (id INTEGER PRIMARY KEY, word TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL);"
    )
    h = hashlib.sha256()
    n = 0
    with opener(a.inp, "rt", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                obj = json.loads(line)
            except json.JSONDecodeError:
                continue
            if obj.get("lang_code", a.lang_code) != a.lang_code:
                continue
            e = convert(obj)
            if e is None:
                continue
            body = json.dumps(e, ensure_ascii=False, separators=(",", ":"))
            if len(body.encode("utf-8")) > 256 * 1024:
                continue
            n += 1
            key = key_of(e["word"])
            h.update(f"{n}\t{e['word']}\t{key}\t{body}\n".encode("utf-8"))
            db.execute("INSERT INTO entries (id, word, key, body) VALUES (?, ?, ?, ?)", (n, e["word"], key, body))
    db.execute("CREATE INDEX entries_key ON entries (key)")
    lang = a.lang_code
    manifest = {
        "format": FORMAT,
        "id": a.id or f"wiktionary-{lang}",
        "kind": "dictionary",
        "name": f"Wiktionary ({lang}), extracted by kaikki.org",
        "version": a.version or a.data_date,
        "language": lang,
        "licence": "CC BY-SA 4.0 and GFDL",
        "licence_url": "https://creativecommons.org/licenses/by-sa/4.0/",
        "attribution": f"Wiktionary contributors (https://{lang}.wiktionary.org/); extracted with wiktextract by kaikki.org",
        "publisher": "Wikimedia Foundation",
        "source_url": "https://kaikki.org/dictionary/",
        "entry_url": f"https://{lang}.wiktionary.org/wiki/{{word}}",
        "data_date": a.data_date,
        "created": datetime.date.today().isoformat(),
        "entries": str(n),
        "content_sha256": h.hexdigest(),
    }
    db.executemany("INSERT INTO pack_manifest (key, value) VALUES (?, ?)", sorted(manifest.items()))
    db.commit()
    db.execute("VACUUM")
    db.close()
    fp = hashlib.sha256("".join(f"{k}={v}\n" for k, v in sorted(manifest.items())).encode("utf-8")).hexdigest()
    print(f"{n} entries; fingerprint {fp}", file=sys.stderr)


if __name__ == "__main__":
    main()
