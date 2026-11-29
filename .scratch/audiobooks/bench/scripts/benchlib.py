"""Shared helpers for the audiobook alignment benchmark.

Nothing here is product code. It exists so every candidate is scored by the
same text normaliser, the same sentence splitter and the same metrics.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import unicodedata
from pathlib import Path

BENCH = Path(__file__).resolve().parent.parent
FIXTURES = BENCH / "fixtures"
RESULTS = BENCH / "results"
MODELS = BENCH / "models"

# --------------------------------------------------------------------------
# text
# --------------------------------------------------------------------------

_DROP = re.compile(r"\[Illustration:.*?\]", re.S)
_WS = re.compile(r"[ \t]+")

SENT_END = re.compile(r'(?<=[.!?])["\u201d\u2019\']?\s+(?=["\u201c]?[A-Z0-9])')


def clean_gutenberg(raw: str) -> str:
    """Strip the Gutenberg header/footer and illustration blocks."""
    start = raw.find("*** START OF THE PROJECT GUTENBERG EBOOK")
    if start >= 0:
        raw = raw[raw.index("\n", start) + 1 :]
    end = raw.find("*** END OF THE PROJECT GUTENBERG EBOOK")
    if end >= 0:
        raw = raw[:end]
    raw = _DROP.sub(" ", raw)
    raw = raw.replace("_", "")
    lines = [ln.strip() for ln in raw.splitlines()]
    # join hard-wrapped lines into paragraphs; blank line = paragraph break
    paras, cur = [], []
    for ln in lines:
        if not ln:
            if cur:
                paras.append(" ".join(cur))
                cur = []
        else:
            cur.append(ln)
    if cur:
        paras.append(" ".join(cur))
    out = "\n\n".join(p for p in paras if p)
    return _WS.sub(" ", out)


ABBREV = {
    "mr", "mrs", "ms", "dr", "st", "col", "capt", "lt", "gen", "rev", "hon",
    "sr", "jr", "esq", "messrs", "mme", "mlle", "no", "vol", "chap", "fig",
    "p", "pp", "etc", "vs", "ib", "cf", "al", "jan", "feb", "mar", "apr",
    "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
}


def split_sentences(text: str) -> list[str]:
    """Sentence split at .!? + space + capital, minus abbreviation traps.

    Over-splitting on "Mr. Bennet" turns one sentence into two, which both
    flatters the metric (short units are easier to place) and hides the real
    boundary, so the common abbreviations are protected explicitly.
    """
    text = text.replace("\u2019", "'").replace("\u2018", "'")
    text = text.replace("\u201c", '"').replace("\u201d", '"')
    text = re.sub(r"\s+", " ", text).strip()
    text = re.sub(r"[\[\]]+", " ", text)
    text = re.sub(r"\s+", " ", text).strip()
    out, start = [], 0
    for m in re.finditer(r'([.!?])["\u201d\u2019\']?\s+(?=[\u201c"]?[A-Z0-9])', text):
        head = text[start:m.start() + 1]
        words = head.split()
        last = words[-1].lower().strip('"\u201c\u201d\u2018\u2019\'()') if words else ""
        last = last.rstrip(".!?")
        prev_ok = last not in ABBREV and not (len(last) == 1 and last.isalpha())
        if not prev_ok:
            continue
        seg = text[start:m.end()].strip()
        if seg:
            out.append(seg)
        start = m.end()
    tail = text[start:].strip()
    if tail:
        out.append(tail)
    return out


def norm_token(tok: str) -> str:
    tok = unicodedata.normalize("NFKD", tok)
    tok = tok.lower()
    tok = tok.replace("'", "").replace("\u2019", "")
    tok = re.sub(r"[^a-z0-9]", "", tok)
    return tok


def tokens(text: str) -> list[str]:
    raw = re.findall(r"[A-Za-z0-9']+", text.replace("\u2019", "'"))
    return [t for t in (norm_token(w) for w in raw) if t]


# --------------------------------------------------------------------------
# audio
# --------------------------------------------------------------------------

SR = 16000


def to_wav(src: Path, dst: Path, start: float | None = None, dur: float | None = None) -> None:
    cmd = ["ffmpeg", "-nostdin", "-y", "-loglevel", "error"]
    if start is not None:
        cmd += ["-ss", f"{start:.3f}"]
    cmd += ["-i", str(src)]
    if dur is not None:
        cmd += ["-t", f"{dur:.3f}"]
    cmd += ["-ac", "1", "-ar", str(SR), "-c:a", "pcm_s16le", str(dst)]
    subprocess.run(cmd, check=True)


def duration(path: Path) -> float:
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "default=nw=1:nk=1", str(path)],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    return float(out)


def read_wav(path: Path):
    import soundfile as sf

    x, sr = sf.read(str(path), dtype="float32", always_2d=False)
    if x.ndim > 1:
        x = x.mean(axis=1)
    if sr != SR:
        raise SystemExit(f"{path}: expected 16 kHz, got {sr}")
    return x


# --------------------------------------------------------------------------
# monotonic word alignment (used by every transcribe-then-align candidate)
# --------------------------------------------------------------------------

def align_asr_to_book(book_tokens: list[str], asr_words: list[str]):
    """Return dict book_index -> asr_index for every matched token.

    difflib is good enough: a narration reads the text in order, so the
    longest matching blocks are the truth and repeats are rare at this size.
    """
    import difflib

    sm = difflib.SequenceMatcher(None, book_tokens, asr_words, autojunk=False)
    m = {}
    for blk in sm.get_matching_blocks():
        for k in range(blk.size):
            m[blk.a + k] = blk.b + k
    return m


def sentence_starts_from_words(sentences, asr_words, asr_starts):
    """Map sentences -> start times via matched word indices."""
    tok_owner, flat = [], []
    for si, s in enumerate(sentences):
        for t in tokens(s):
            tok_owner.append(si)
            flat.append(t)
    m = align_asr_to_book(flat, asr_words)
    starts = {}
    for bi, ai in sorted(m.items()):
        si = tok_owner[bi]
        if si not in starts:
            starts[si] = (asr_starts[ai], bi - _first_tok(tok_owner, si))
    # token-index offset of each sentence, for the "matched late" flag
    return starts, m, flat, tok_owner


def _first_tok(owner, si):
    for i, o in enumerate(owner):
        if o == si:
            return i
    return 0


def token_offsets(sentences):
    """start token index and token count for each sentence."""
    offs, n = [], 0
    for s in sentences:
        k = len(tokens(s))
        offs.append((n, k))
        n += k
    return offs


# --------------------------------------------------------------------------
# metrics
# --------------------------------------------------------------------------

def error_stats(pairs):
    """pairs: list of (ref_start, pred_start). Returns median/p95/mean."""
    import statistics

    if not pairs:
        return {"n": 0, "median": None, "p95": None, "mean": None, "max": None}
    errs = sorted(abs(a - b) for a, b in pairs)
    n = len(errs)
    p95 = errs[min(n - 1, int(round(0.95 * (n - 1))))]
    return {
        "n": n,
        "median": round(statistics.median(errs), 3),
        "p95": round(p95, 3),
        "mean": round(sum(errs) / n, 3),
        "max": round(errs[-1], 3),
    }


def load_json(p: Path):
    with open(p) as f:
        return json.load(f)


def dump_json(obj, p: Path):
    p.parent.mkdir(parents=True, exist_ok=True)
    with open(p, "w") as f:
        json.dump(obj, f, indent=2)
