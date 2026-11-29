"""Trim the hard fixture to the part of the story that is actually narrated.

`fixtures/text/hard.json` holds the whole story (647 sentences) while the audio
is a 5:30 slice. An aligner handed the whole story will simply dump the rest of
it somewhere, so both the text and the audio are cut at the first sentence that
is not fully inside the slice.
"""
from __future__ import annotations

import subprocess

import benchlib as B

KEEP_BEFORE = 318.0


def main():
    gt = B.load_json(B.RESULTS / "gt" / "hard.json")
    fx = B.load_json(B.FIXTURES / "fixtures.json")
    rows = gt["sentences"]
    starts = [r["start"] for r in rows]
    keep = 0
    for i, t in enumerate(starts):
        if t is None or t > KEEP_BEFORE:
            break
        keep = i + 1
    cut = starts[keep] if keep < len(starts) and starts[keep] else B.duration(
        B.FIXTURES / "audio" / "hard.wav")
    cut = min(cut, B.duration(B.FIXTURES / "audio" / "hard.wav"))

    src = B.FIXTURES / "audio" / "hard.wav"
    tmp = B.FIXTURES / "audio" / "_hard_trim.wav"
    subprocess.run(["ffmpeg", "-nostdin", "-y", "-loglevel", "error", "-i", str(src),
                    "-t", f"{cut:.2f}", "-ac", "1", "-ar", str(B.SR),
                    "-c:a", "pcm_s16le", str(tmp)], check=True)
    tmp.replace(src)

    fx["hard"]["sentences"] = fx["hard"]["sentences"][:keep]
    fx["hard"]["trimmed_seconds"] = round(cut, 2)
    B.dump_json(fx, B.FIXTURES / "fixtures.json")
    B.dump_json(fx["hard"]["sentences"], B.FIXTURES / "text" / "hard.json")

    gt = dict(gt)
    gt["sentences"] = rows[:keep]
    gt["n_sentences"] = keep
    gt["sentence_coverage"] = round(
        sum(1 for r in gt["sentences"] if r["start"] is not None) / max(1, keep), 3)
    gt["audio_seconds"] = round(cut, 2)
    B.dump_json(gt, B.RESULTS / "gt" / "hard.json")
    print(f"hard: {keep} sentences, {cut:.1f}s of audio "
          f"(was {len(rows)} sentences / 330 s)")


if __name__ == "__main__":
    main()
