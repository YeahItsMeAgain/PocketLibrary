"""whisper.cpp (ggml) as a transcribe-then-align candidate.

whisper.cpp is the runtime a phone can actually ship (whisper.rn / NDK), so
these numbers are the closest thing in this bench to a device number.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

import benchlib as B
import candlib as C

CLI = B.BENCH / "tools" / "whisper.cpp" / "build" / "bin" / "whisper-cli"

MODELS = {
    "whisper-tiny.en": B.BENCH / "tools" / "whisper.cpp" / "models" / "ggml-tiny.en.bin",
    "whisper-base.en": B.BENCH / "tools" / "whisper.cpp" / "models" / "ggml-base.en.bin",
}


def parse_words(js: dict):
    """Full JSON -> [(word, start, end, p)] using token offsets."""
    words, cur, cur_start, cur_end, cur_p = [], "", None, None, []

    def flush():
        nonlocal cur, cur_start, cur_end, cur_p
        if cur.strip():
            words.append((cur.strip(), cur_start / 1000.0, cur_end / 1000.0,
                          sum(cur_p) / len(cur_p) if cur_p else 0.0))
        cur, cur_start, cur_end, cur_p = "", None, None, []

    for seg in js.get("transcription", []):
        for tok in seg.get("tokens", []):
            txt = tok.get("text", "")
            if "[" in txt or "]" in txt:
                continue  # [_BEG_], [_TT_n] and other whisper control tokens
            off = tok.get("offsets", {})
            piece = txt.strip()
            if piece and not txt.startswith(" ") and cur:
                # sub-word continuation of the previous word
                cur += piece
                cur_end = off.get("to", cur_end)
                cur_p.append(float(tok.get("p", 1.0)))
                continue
            flush()
            cur = piece
            cur_start = off.get("from")
            cur_end = off.get("to")
            cur_p = [float(tok.get("p", 1.0))]
        flush()
    return words


def run_one(model_path: Path, audio: Path, threads: int, dtw: str | None):
    with tempfile.TemporaryDirectory() as td:
        of = Path(td) / "out"
        cmd = [str(CLI), "-m", str(model_path), "-f", str(audio),
               "-t", str(threads), "-ojf", "-of", str(of), "-np",
               "-l", "en", "-bs", "5", "-nf"]
        if dtw:
            cmd += ["--dtw", dtw]
        subprocess.run(cmd, check=True, capture_output=True)
        js = json.load(open(str(of) + ".json"))
    return parse_words(js)


def main() -> None:
    ap = argparse.ArgumentParser()
    C.add_args(ap)
    ap.add_argument("--candidate", default="whisper-tiny.en")
    ap.add_argument("--dtw", default=None)
    a = ap.parse_args()

    fx = C.load_fixture(a.fixture)
    model_path = MODELS[a.candidate]
    model_bytes = model_path.stat().st_size
    results = {}
    for audio, sents, offset in C.fixture_parts(fx):
        words = run_one(model_path, audio, a.threads, a.dtw)
        w, st, p = [], [], []
        for txt, s, e, pr in words:
            w.append(txt)
            st.append(s + offset)
            p.append(pr)
        results[a.fixture] = {
            "audio_seconds": round(B.duration(audio), 2),
            "sentences": C.emit_start_times(sents, [B.norm_token(x) for x in w], st, p),
            "text_support": round(C.pair_score(sents, [B.norm_token(x) for x in w]), 3),
            "mean_conf": round(sum(p) / len(p), 3) if p else None,
            "n_words": len(w),
        }
    C.write(a.out, a.candidate, str(model_path.name), model_bytes,
            results, notes="whisper.cpp CLI, -ojf token timestamps" +
                           (f", --dtw {a.dtw}" if a.dtw else ""))


if __name__ == "__main__":
    main()
