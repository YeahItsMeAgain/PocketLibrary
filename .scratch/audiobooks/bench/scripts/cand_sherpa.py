"""sherpa-onnx offline Zipformer transducer.

The point of this candidate is not accuracy: it is that sherpa-onnx ships
first-class Android binaries and int8 ONNX weights, so if it were competitive
it would be the cheapest thing to bundle after the spine model.
"""
from __future__ import annotations

import argparse

import numpy as np

import benchlib as B
import candlib as C

D = B.MODELS / "sherpa-onnx-zipformer-en-2023-06-26"
FILES = {
    "encoder": D / "encoder-epoch-99-avg-1.int8.onnx",
    "decoder": D / "decoder-epoch-99-avg-1.int8.onnx",
    "joiner": D / "joiner-epoch-99-avg-1.int8.onnx",
    "tokens": D / "tokens.txt",
}


def main() -> None:
    ap = argparse.ArgumentParser()
    C.add_args(ap)
    a = ap.parse_args()

    import sherpa_onnx

    fx = C.load_fixture(a.fixture)
    rec = sherpa_onnx.OfflineRecognizer.from_transducer(
        encoder=str(FILES["encoder"]),
        decoder=str(FILES["decoder"]),
        joiner=str(FILES["joiner"]),
        tokens=str(FILES["tokens"]),
        num_threads=a.threads,
        sample_rate=B.SR,
        decoding_method="modified_beam_search",
        max_active_paths=4,
    )
    model_bytes = sum(p.stat().st_size for p in FILES.values())

    results = {}
    for audio, sents, offset in C.fixture_parts(fx):
        x = B.read_wav(audio)
        s = rec.create_stream()
        s.accept_waveform(B.SR, x)
        rec.decode_stream(s)
        r = s.result
        toks = list(getattr(r, "tokens", []) or [])
        tss = list(getattr(r, "timestamps", []) or [])
        words, starts, probs = [], [], []
        cur, cur_t = "", None
        for t, ts in zip(toks, tss):
            piece = t
            if piece.startswith(" ") or cur == "":
                if cur:
                    words.append(B.norm_token(cur))
                    starts.append(cur_t + offset)
                    probs.append(1.0)
                cur, cur_t = piece.strip(), float(ts)
            else:
                cur += piece
        if cur:
            words.append(B.norm_token(cur))
            starts.append(cur_t + offset)
            probs.append(1.0)
        keep = [i for i, w in enumerate(words) if w]
        words = [words[i] for i in keep]
        starts = [starts[i] for i in keep]
        results[a.fixture] = {
            "audio_seconds": round(B.duration(audio), 2),
            "sentences": C.emit_start_times(sents, words, starts, None),
            "text_support": round(C.pair_score(sents, words), 3),
            "mean_conf": None,
            "n_words": len(words),
        }
    C.write(a.out, "sherpa-zipformer-en", "sherpa-onnx zipformer-en-2023-06-26 int8",
            model_bytes, results,
            notes="OfflineRecognizer.from_transducer, modified_beam_search; "
                  "no token probabilities available")


if __name__ == "__main__":
    main()
