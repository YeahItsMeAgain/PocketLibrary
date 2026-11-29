"""Derive reference sentence starts with the strongest model on this host.

Method (stated plainly, because it is not hand-marked ground truth):

  1. whisper large-v3 (faster-whisper, int8, CPU) transcribes the fixture with
     cross-attention word timestamps.
  2. The ASR word sequence is monotonically aligned to the fixture's book
     tokens (difflib on normalised tokens).
  3. A sentence's reference start is the timestamp of its first *matched* word.

That is a model-derived reference. It is biased toward whisper-family
candidates and its own resolution is ~100 ms; verify_gt.py measures both the
waveform consistency of every boundary and a hand-checked sample.
"""
from __future__ import annotations

import sys
import time

import numpy as np

import benchlib as B

GT = B.RESULTS / "gt"


def transcribe(model, wav_path):
    x = B.read_wav(wav_path)
    t0 = time.time()
    segs, info = model.transcribe(
        x,
        language="en",
        beam_size=int(__import__("os").environ.get("GT_BEAM","1")),
        temperature=0.0,
        word_timestamps=True,
        condition_on_previous_text=False,
        vad_filter=False,
    )
    words, starts = [], []
    text_parts = []
    for s in segs:
        text_parts.append(s.text)
        for w in (s.words or []):
            for tok in B.tokens(w.word):
                words.append(tok)
            if B.tokens(w.word):
                starts.append(w.start)
    return words, starts, " ".join(text_parts), time.time() - t0, info.duration


def run_fixture(model, name, fx):
    audio = B.FIXTURES / "audio" / fx["audio"][0]
    sents = B.load_json(B.FIXTURES / "text" / f"{name}.json")
    asr_words, asr_start, asr_text, dt, dur = transcribe(model, audio)
    offsets = B.token_offsets(sents)
    starts, matched, flat, owner = B.sentence_starts_from_words(sents, asr_words, asr_start)
    rows = []
    for i, s in enumerate(sents):
        off, ntok = offsets[i]
        first_matched = None
        for k in range(off, off + ntok):
            if k in matched:
                first_matched = k - off
                break
        if i in starts:
            t, _ = starts[i]
            rows.append({"i": i, "start": round(float(t), 3),
                         "late_tokens": first_matched, "text": s})
        else:
            rows.append({"i": i, "start": None, "late_tokens": None, "text": s})
    cov = sum(1 for r in rows if r["start"] is not None) / max(1, len(rows))
    out = {
        "fixture": name,
        "model": "faster-whisper large-v3 int8 (cpu)",
        "audio_seconds": round(dur, 2),
        "transcribe_seconds": round(dt, 1),
        "speed_x_realtime": round(dur / dt, 2),
        "n_sentences": len(sents),
        "sentence_coverage": round(cov, 3),
        "asr_words": len(asr_words),
        "transcript": asr_text,
        "sentences": rows,
    }
    B.dump_json(out, GT / f"{name}.json")
    print(f"{name:8s} sentences={len(rows):4d} covered={cov:.2%} "
          f"{dur:.0f}s in {dt:.1f}s ({dur/dt:.1f}x)")
    return out


def main(only=None):
    from faster_whisper import WhisperModel

    fixtures = B.load_json(B.FIXTURES / "fixtures.json")
    t0 = time.time()
    model = WhisperModel("large-v3", device="cpu", compute_type="int8",
                        cpu_threads=6, download_root=str(B.MODELS / "faster-whisper"))
    print(f"model load {time.time()-t0:.1f}s", flush=True)
    for name, fx in fixtures.items():
        if only and name not in only:
            continue
        if "parts" in fx:
            continue  # each part is identical to a text + audio pair already run
        run_fixture(model, name, fx)


if __name__ == "__main__":
    main(sys.argv[1:] or None)
