"""Moonshine tiny as a transcribe-only candidate.

Finding first, code second: no installable Moonshine runtime exposes token or
word timestamps (the pip/ONNX pipelines return text only; the C++ core has an
optional attention decoder that is a second model download). So this runner
measures throughput, size and how much of the book the transcript accounts
for -- the three numbers you need before spending time on timings -- and
records no sentence starts.
"""
from __future__ import annotations

import argparse

import numpy as np

import benchlib as B
import candlib as C

CHUNK_S = 30.0


def main() -> None:
    ap = argparse.ArgumentParser()
    C.add_args(ap)
    ap.add_argument("--model", default="moonshine/tiny")
    a = ap.parse_args()

    import onnxruntime as ort
    from moonshine_onnx.model import MoonshineOnnxModel
    from moonshine_onnx.transcribe import load_tokenizer

    fx = C.load_fixture(a.fixture)
    model = MoonshineOnnxModel(model_name=a.model)
    tok = load_tokenizer()
    model_bytes = sum(p.stat().st_size for p in (B.MODELS / "moonshine").glob("*.onnx"))

    results = {}
    for audio, sents, offset in C.fixture_parts(fx):
        x = B.read_wav(audio).astype(np.float32)
        step = int(CHUNK_S * B.SR)
        words = []
        for i in range(0, len(x), step):
            chunk = x[i:i + step]
            if len(chunk) < B.SR:
                continue
            tokens = model.generate(chunk[None, :])
            text = tok.decode_batch(tokens)[0]
            words.extend(B.norm_token(w) for w in text.split() if B.norm_token(w))
        results[a.fixture] = {
            "audio_seconds": round(B.duration(audio), 2),
            "sentences": [{"i": i, "start": None, "p": None} for i in range(len(sents))],
            "text_support": round(C.pair_score(sents, words), 3),
            "mean_conf": None,
            "n_words": len(words),
            "note": "no timestamps available; sentence starts not produced",
        }
    C.write(a.out, "moonshine-tiny", a.model, model_bytes, results,
            notes="text only: no token timestamps in the released ONNX pipeline")


if __name__ == "__main__":
    main()
