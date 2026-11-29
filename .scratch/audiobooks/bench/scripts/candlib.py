"""Common plumbing for a candidate run.

A candidate reads one fixture, spends its own time doing whatever it does, and
writes a prediction file. Everything after that is the same for all of them:
`sentences[i].start`, one `text_support` number in [0, 1] and a runtime.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import benchlib as B


def fixture_parts(fx: dict):
    """-> [(abs audio path, sentences, offset seconds)] for both shapes."""
    out, off = [], 0.0
    if "parts" in fx:
        for p in fx["parts"]:
            path = B.FIXTURES / "audio" / p["audio"]
            out.append((path, p["sentences"], off))
            off += B.duration(path)
    else:
        path = B.FIXTURES / "audio" / fx["audio"][0]
        out.append((path, fx["sentences"], 0.0))
    return out


def add_args(ap: argparse.ArgumentParser) -> None:
    ap.add_argument("--fixture", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--threads", type=int, default=int(os.environ.get("BENCH_THREADS", "6")))


def load_fixture(name: str) -> dict:
    override = os.environ.get("BENCH_FIXTURES_FILE")
    fixtures = B.load_json(Path(override) if override else B.FIXTURES / "fixtures.json")
    fx = dict(fixtures[name])
    if os.environ.get("BENCH_HARD_SENTENCES"):
        # groundtruth.py trims the Doyle excerpt to what is actually spoken
        fx["sentences"] = B.load_json(B.FIXTURES / "text" / f"{name}.trimmed.json")
    return fx


def pair_score(book_sentences, words, word_p=None):
    """Fraction of book tokens the candidate's own transcript accounts for.

    `words` is the candidate's emitted word list in order. The alignment is
    monotonic, so a wrong book scores near zero and a right one near one --
    regardless of which model produced the words.
    """
    book_tokens, owner = [], []
    for i, s in enumerate(book_sentences):
        for t in B.tokens(s):
            book_tokens.append(t)
            owner.append(i)
    m = B.align_asr_to_book(book_tokens, words)
    support = len(m) / max(1, len(book_tokens))
    return support


def emit_start_times(book_sentences, words, starts, probs=None):
    """Sentence starts from emitted words, via the monotonic alignment."""
    sentences = []
    tok_owner, flat = [], []
    for i, s in enumerate(book_sentences):
        for t in B.tokens(s):
            tok_owner.append(i)
            flat.append(t)
    m = B.align_asr_to_book(flat, words)
    first = {}
    for bi, ai in sorted(m.items()):
        si = tok_owner[bi]
        if si not in first:
            first[si] = ai
    for i in range(len(book_sentences)):
        if i in first:
            ai = first[i]
            sentences.append({"i": i, "start": round(float(starts[ai]), 3),
                              "p": round(float(probs[ai]), 3) if probs else None})
        else:
            sentences.append({"i": i, "start": None, "p": None})
    return sentences


def write(out_path: str, candidate: dict, model_id: str, model_bytes: int,
          fixtures: dict, notes: str = ""):
    payload = {
        "candidate": candidate,
        "model_id": model_id,
        "model_bytes": model_bytes,
        "notes": notes,
        "fixtures": fixtures,
    }
    B.dump_json(payload, Path(out_path))
    print(json.dumps({k: (v if k != "fixtures" else
                          {n: {kk: vv for kk, vv in f.items() if kk != "sentences"}
                           for n, f in v.items()}) for k, v in payload.items()}, indent=1))


def timed(fn, *a, **kw):
    t = time.perf_counter()
    r = fn(*a, **kw)
    return r, time.perf_counter() - t
