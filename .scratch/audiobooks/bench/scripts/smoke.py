"""No-model smoke test: a perfect transcript must score 0 error, a wrong
book must score ~0 support. Catches index bugs before an hour of inference."""
from __future__ import annotations

import benchlib as B
import candlib as C


def perfect_transcript(sents, start=1.0, gap=0.4):
    words, starts = [], []
    t = start
    for s in sents:
        for w in s.split():
            n = B.norm_token(w)
            if n:
                words.append(n)
                starts.append(t)
            t += gap
        t += 1.0
    return words, starts


def check(name):
    fx = B.load_json(B.FIXTURES / "fixtures.json")[name]
    sents = fx["sentences"] if "sentences" in fx else fx["parts"][0]["sentences"]
    words, starts = perfect_transcript(sents)
    pred = C.emit_start_times(sents, words, starts, [0.9] * len(words))
    ref = [s for s in starts]
    pairs, missing = [], 0
    for p in pred:
        if p["start"] is None:
            missing += 1
        else:
            pairs.append(abs(p["start"] - ref_i(ref, sents, p["i"])))
    support = C.pair_score(sents, words)
    print(f"{name:8s} support={support:.3f} missing={missing} max_err={max(pairs):.4f}")

    # a different book must not line up
    other = B.load_json(B.FIXTURES / "fixtures.json")["hard"]["sentences"]
    ow, os_ = perfect_transcript(other)
    print(f"         cross-book support={C.pair_score(sents, ow):.3f}")


def ref_i(starts, sents, i):
    # the fake transcript starts sentence i at this position
    k = sum(len([w for w in s.split() if B.norm_token(w)]) for s in sents[:i])
    n = len([w for w in sents[i].split() if B.norm_token(w)])
    return starts[k]


if __name__ == "__main__":
    for n in ("clean", "hard"):
        check(n)
