#!/usr/bin/env python3
"""Build the bundled offline dictionary SQLite for word lookup.

Sources (pinned by URL + SHA-256; a mismatch is a hard error so a silent
upstream change cannot sneak into a release):

- Open English WordNet 2025 (en-word.net downloads, CC BY 4.0): lemma ->
  part of speech -> gloss + example, plus the `.exc` irregular-form files.
- Simple English Wiktionary via Kaikki's simple extract (CC BY-SA 4.0):
  plain-language descriptions, inserted ahead of WordNet at lookup time.

Output: `.scratch/word-lookup/bundle/dictionary.sqlite` (normalised:
gloss stored once per synset) plus `dictionary-bundle.json`, the manifest
the Android staging script and the Rust asset pins are checked against.
The vendored bundle is committed like `.scratch/align/bundle/`; regenerate
with this script after re-pinning a source. Downloads are cached under
`.scratch/word-lookup/cache/` (gitignored).
"""

import argparse
import gzip
import hashlib
import io
import json
import os
import re
import sqlite3
import sys
import urllib.request
import zipfile

BUNDLE_ID = "dictionary-en-wordnet2025-simple-v1"
SCHEMA_VERSION = 1

SOURCES = {
    "wordnet": {
        "url": "https://en-word.net/downloads/english-wordnet-2025.zip",
        "file": "english-wordnet-2025.zip",
        "sha256": "38b16326159f51853626b7d24a44c453fa88ab33f06fce5ec8fc5996d1c2be93",
        "license": "CC BY 4.0",
    },
    "simple": {
        "url": "https://kaikki.org/dictionary/downloads/simple/simple-extract.jsonl.gz",
        "file": "simple-extract.jsonl.gz",
        "sha256": "79afd871e342db3b87c3f2044ed21efa312e4c4ee006814b57c4cf4536ef70a1",
        "license": "CC BY-SA 4.0",
    },
}

# Expected counts for the pinned sources. A drift here means a pin changed
# without updating this script (and the sample checks below) on purpose.
EXPECTED = {
    "wordnet_synsets": 107519,
    "wordnet_lemmas": 127311,
    "wordnet_links": 185129,
    "simple_words": 53892,
    "simple_senses": 73204,
}

POS_FILES = [("n", "noun"), ("v", "verb"), ("a", "adjective"), ("r", "adverb")]


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch(name, spec, cache_dir):
    path = os.path.join(cache_dir, spec["file"])
    if os.path.exists(path) and sha256_of(path) == spec["sha256"]:
        return path
    print(f"downloading {name} from {spec['url']}")
    req = urllib.request.Request(
        spec["url"], headers={"User-Agent": "PocketLibrary dictionary build"}
    )
    tmp = path + ".part"
    with urllib.request.urlopen(req, timeout=120) as r, open(tmp, "wb") as out:
        while chunk := r.read(1 << 20):
            out.write(chunk)
    got = sha256_of(tmp)
    if got != spec["sha256"]:
        os.remove(tmp)
        raise SystemExit(f"{name}: sha256 mismatch: expected {spec['sha256']}, got {got}")
    os.rename(tmp, path)
    return path


def clean_example(text):
    text = text.strip().strip('"').strip()
    return text or None


def parse_wordnet(zip_path):
    """Return (synsets, links, forms) from the WNDB zip.

    synsets: list of (pos_name, gloss, example); index in the list is the
    synset id used by links. links: list of (lemma_word, synset_index, ord).
    forms: dict inflected_form -> lemma.
    """
    zf = zipfile.ZipFile(zip_path)
    names = {os.path.basename(n): n for n in zf.namelist()}

    synset_ids = {}  # (offset, pos_char) -> synset row index
    synsets = []
    file_suffix = {"noun": "noun", "verb": "verb", "adjective": "adj", "adverb": "adv"}
    for pos_char, pos_name in POS_FILES:
        fname = f"data.{file_suffix[pos_name]}"
        text = io.TextIOWrapper(zf.open(names[fname]), encoding="utf-8", errors="ignore")
        for line in text:
            if "|" not in line or not line[0].isdigit():
                continue
            left, right = line.split("|", 1)
            head = left.split()
            if len(head) < 3:
                continue
            offset, pos = head[0], head[2]
            if pos == "s":  # satellite adjective shares the adj index
                pos = "a"
            parts = [p.strip() for p in right.strip().split(";")]
            gloss = parts[0]
            example = clean_example("; ".join(parts[1:])) if len(parts) > 1 else None
            synset_ids[(offset, pos)] = len(synsets)
            synsets.append((pos_name, gloss, example))

    lemma_words = {}
    links = []
    ords = {}
    for pos_char, pos_name in POS_FILES:
        fname = f"index.{file_suffix[pos_name]}"
        text = io.TextIOWrapper(zf.open(names[fname]), encoding="utf-8", errors="ignore")
        for line in text:
            f = line.split()
            if len(f) < 4 or f[1] not in ("n", "v", "a", "r"):
                continue
            if not (f[2].isdigit() and f[3].isdigit()):
                continue
            word = f[0].replace("_", " ").lower()
            lemma_words.setdefault(word, len(lemma_words))
            cnt = int(f[2])
            offsets = [t for t in f[4:] if re.fullmatch(r"\d{8}", t)][:cnt]
            for off in offsets:
                key = (off, pos_char)
                if key not in synset_ids:
                    continue
                o = ords.get(word, 0)
                ords[word] = o + 1
                links.append((word, synset_ids[key], o))

    forms = {}
    for fname in ("noun.exc", "verb.exc", "adj.exc", "adv.exc"):
        if fname not in names:
            continue
        text = io.TextIOWrapper(zf.open(names[fname]), encoding="utf-8", errors="ignore")
        for line in text:
            f = line.split()
            if len(f) == 2 and f[0][0].isalpha():
                forms[f[0].lower()] = f[1].replace("_", " ").lower()

    # lemma_words maps word -> first-seen order; rebuild as an ordered list.
    lemmas = [None] * len(lemma_words)
    for word, idx in lemma_words.items():
        lemmas[idx] = word
    return synsets, lemmas, links, forms


def parse_simple(gz_path):
    rows = []
    words = set()
    with gzip.open(gz_path, "rt", encoding="utf-8", errors="ignore") as f:
        for line in f:
            try:
                e = json.loads(line)
            except ValueError:
                continue
            word = (e.get("word") or "").strip().lower()
            if not word:
                continue
            words.add(word)
            for s in e.get("senses") or []:
                glosses = s.get("glosses") or []
                if not glosses:
                    continue
                example = None
                exs = s.get("examples") or []
                if exs:
                    ex0 = exs[0]
                    raw = ex0.get("text") if isinstance(ex0, dict) else str(ex0)
                    example = raw.strip() or None if raw else None
                rows.append((word, e.get("pos") or "", glosses[0].strip(), example))
    return rows, words


SCHEMA = """
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE lemma (id INTEGER PRIMARY KEY, word TEXT NOT NULL UNIQUE);
CREATE TABLE synset (id INTEGER PRIMARY KEY, pos TEXT NOT NULL,
                     gloss TEXT NOT NULL, example TEXT);
CREATE TABLE lemma_link (lemma_id INTEGER NOT NULL, synset_id INTEGER NOT NULL,
                         ord INTEGER NOT NULL, PRIMARY KEY (lemma_id, ord))
    WITHOUT ROWID;
CREATE TABLE simple_entry (word TEXT NOT NULL, pos TEXT NOT NULL,
                           gloss TEXT NOT NULL, example TEXT);
CREATE INDEX simple_entry_word ON simple_entry (word);
CREATE TABLE form (form TEXT PRIMARY KEY, lemma TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE online_cache (word TEXT PRIMARY KEY, outcome_json TEXT NOT NULL,
                           fetched_at INTEGER NOT NULL) WITHOUT ROWID;
"""


def build(out_path, wn_zip, simple_gz):
    synsets, lemmas, links, forms = parse_wordnet(wn_zip)
    simple_rows, simple_words = parse_simple(simple_gz)

    if os.path.exists(out_path):
        os.remove(out_path)
    con = sqlite3.connect(out_path)
    try:
        con.execute("PRAGMA journal_mode=OFF")
        con.execute("PRAGMA synchronous=OFF")
        con.executescript(SCHEMA)
        con.executemany(
            "INSERT INTO meta VALUES (?, ?)",
            [
                ("bundle_id", BUNDLE_ID),
                ("schema_version", str(SCHEMA_VERSION)),
                ("wordnet", "Open English WordNet 2025"),
                ("simple", "Simple English Wiktionary (Kaikki simple extract)"),
            ],
        )
        con.executemany("INSERT INTO lemma (id, word) VALUES (?, ?)",
                        [(i, w) for i, w in enumerate(lemmas)])
        con.executemany("INSERT INTO synset (id, pos, gloss, example) VALUES (?, ?, ?, ?)",
                        [(i, pos, gloss, ex) for i, (pos, gloss, ex) in enumerate(synsets)])
        lemma_id = {w: i for i, w in enumerate(lemmas)}
        con.executemany(
            "INSERT INTO lemma_link (lemma_id, synset_id, ord) VALUES (?, ?, ?)",
            [(lemma_id[w], sid, o) for (w, sid, o) in links],
        )
        con.executemany("INSERT INTO simple_entry VALUES (?, ?, ?, ?)", simple_rows)
        con.executemany("INSERT INTO form VALUES (?, ?)", sorted(forms.items()))
        con.commit()
        con.execute("VACUUM")
        con.commit()
    finally:
        con.close()

    counts = {
        "wordnet_synsets": len(synsets),
        "wordnet_lemmas": len(lemmas),
        "wordnet_links": len(links),
        "simple_words": len(simple_words),
        "simple_senses": len(simple_rows),
    }
    return counts


def self_check(db_path):
    con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        def has_lemma(w):
            return con.execute("SELECT 1 FROM lemma WHERE word=?", (w,)).fetchone() is not None

        def has_simple(w):
            return con.execute("SELECT 1 FROM simple_entry WHERE word=? LIMIT 1", (w,)).fetchone() is not None

        def form_of(f):
            row = con.execute("SELECT lemma FROM form WHERE form=?", (f,)).fetchone()
            return row[0] if row else None

        checks = [
            ("serendipity in WordNet", has_lemma("serendipity")),
            ("serendipity in Simple", has_simple("serendipity")),
            ("petrichor in Simple (WordNet miss)", has_simple("petrichor") and not has_lemma("petrichor")),
            ("ineffable in WordNet (Simple miss)", has_lemma("ineffable") and not has_simple("ineffable")),
            ("smartphone in WordNet", has_lemma("smartphone")),
            ("ran -> run form", form_of("ran") == "run"),
            ("children -> child form", form_of("children") == "child"),
        ]
        failed = [name for name, ok in checks if not ok]
        for name, ok in checks:
            print(f"  {'ok  ' if ok else 'FAIL'} {name}")
        if failed:
            raise SystemExit(f"self-check failed: {failed}")
    finally:
        con.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    here = os.path.dirname(os.path.abspath(__file__))
    default_root = os.path.join(here, "..", ".scratch", "word-lookup")
    ap.add_argument("--cache-dir", default=os.path.join(default_root, "cache"))
    ap.add_argument("--out-dir", default=os.path.join(default_root, "bundle"))
    args = ap.parse_args()

    os.makedirs(args.cache_dir, exist_ok=True)
    os.makedirs(args.out_dir, exist_ok=True)
    paths = {name: fetch(name, spec, args.cache_dir) for name, spec in SOURCES.items()}

    out_path = os.path.join(args.out_dir, "dictionary.sqlite")
    counts = build(out_path, paths["wordnet"], paths["simple"])
    for key, expected in EXPECTED.items():
        if counts[key] != expected:
            raise SystemExit(f"count drift for {key}: expected {expected}, got {counts[key]}")
    print("counts:", counts)
    print("self-check:")
    self_check(out_path)

    manifest = {
        "bundle_id": BUNDLE_ID,
        "schema_version": SCHEMA_VERSION,
        "sources": {
            name: {
                "url": spec["url"],
                "sha256": spec["sha256"],
                "license": spec["license"],
                "bytes": os.path.getsize(paths[name]),
            }
            for name, spec in SOURCES.items()
        },
        "counts": counts,
        "dictionary_sqlite": {
            "file": "dictionary.sqlite",
            "bytes": os.path.getsize(out_path),
            "sha256": sha256_of(out_path),
        },
    }
    manifest_path = os.path.join(args.out_dir, "dictionary-bundle.json")
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, sort_keys=True)
        f.write("\n")
    print(f"wrote {out_path} ({manifest['dictionary_sqlite']['bytes']} bytes, "
          f"sha256 {manifest['dictionary_sqlite']['sha256']})")
    print(f"wrote {manifest_path}")


if __name__ == "__main__":
    main()
