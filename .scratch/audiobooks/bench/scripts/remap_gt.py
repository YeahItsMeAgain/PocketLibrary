"""Re-cut the sentence lists with the improved splitter and carry the
reference over instead of paying for another large-v3 pass.

The new splitter only *merges* the old fragments (it protects "Mr.", "Mrs.",
initials), so every new sentence is a union of consecutive old ones: the new
start is the first old start. The script verifies that token-for-token and
refuses to write anything if the assumption breaks.
"""
from __future__ import annotations

import sys

import benchlib as B


def main(names):
    fixtures = B.load_json(B.FIXTURES / "fixtures.json")
    for name in names:
        gt = B.load_json(B.RESULTS / "gt" / f"{name}.json")
        new_sents = B.load_json(B.FIXTURES / "text" / f"{name}.json")
        old = gt["sentences"]
        out, oi = [], 0
        for si, s in enumerate(new_sents):
            want = B.tokens(s)
            acc, start = [], None
            while oi < len(old) and len(acc) < len(want):
                acc.extend(B.tokens(old[oi]["text"]))
                if start is None:
                    start = old[oi]["start"]
                oi += 1
            if acc != want:
                raise SystemExit(f"{name}: sentence {si} does not line up\n"
                                 f"  new: {s[:70]}\n  acc: {' '.join(acc)[:70]}")
            out.append({"i": si, "start": start, "late_tokens": 0, "text": s})
        if oi != len(old):
            raise SystemExit(f"{name}: {len(old) - oi} old sentences left over")
        gt = dict(gt)
        gt["sentences"] = out
        gt["n_sentences"] = len(out)
        gt["sentence_coverage"] = round(
            sum(1 for r in out if r["start"] is not None) / max(1, len(out)), 3)
        gt["note"] = "reference carried over after re-splitting the sentences"
        B.dump_json(gt, B.RESULTS / "gt" / f"{name}.json")
        print(f"{name}: {len(out)} sentences ({len(old)} before), "
              f"coverage {gt['sentence_coverage']}")


if __name__ == "__main__":
    main(sys.argv[1:] or ["clean"])
