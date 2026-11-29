"""Cut the fixtures down to size, at sentence boundaries.

A candidate should never see text the audio does not contain: an aligner
responds to that by dumping the rest of the chapter at the end of the file,
which is not an interesting way to be wrong.

Run after groundtruth.py. Reference times are absolute, so truncating the audio
and the sentence list keeps every surviving boundary valid.
"""
from __future__ import annotations

import subprocess

import benchlib as B

LIMIT = {"clean": 232.0, "hard": 232.0, "music": 232.0}
TAIL = 3.0
NEG_SECONDS = 90.0
NEG_SENTENCES = 12


def cut_at_sentence(sents, starts, limit=232.0):
    keep = [i for i, t in enumerate(starts) if t is not None and t < limit]
    if not keep:
        return 0, limit
    last = max(keep)
    nxt = starts[last + 1] if last + 1 < len(starts) else None
    cut = min(limit + TAIL, nxt) if nxt else limit + TAIL
    return last + 1, cut


def ffmpeg_cut(src, dst, seconds):
    subprocess.run(["ffmpeg", "-nostdin", "-y", "-loglevel", "error", "-i", str(src),
                    "-t", f"{seconds:.2f}", "-ac", "1", "-ar", str(B.SR),
                    "-c:a", "pcm_s16le", str(dst)], check=True)


def main():
    fixtures = B.load_json(B.FIXTURES / "fixtures.json")
    gt = {n: B.load_json(B.RESULTS / "gt" / f"{n}.json") for n in ("clean", "hard")}

    # --- single-file fixtures ------------------------------------------
    for name in ("clean", "music", "hard"):
        fx = fixtures[name]
        src = B.FIXTURES / "audio" / fx["audio"][0]
        ref = gt["clean" if name in ("clean", "music") else "hard"]
        n, cut = cut_at_sentence(fx["sentences"], [r["start"] for r in ref["sentences"]])
        if cut < B.duration(src) - 0.5:
            ffmpeg_cut(src, B.FIXTURES / "audio" / "_t.wav", cut)
            (B.FIXTURES / "audio" / "_t.wav").replace(src)
        fx["sentences"] = fx["sentences"][:n]
        fx["trimmed_seconds"] = round(cut, 2)
        print(f"{name}: {n} sentences, {cut:.1f}s")

    # --- negative: a short slice of Doyle against Austen prose ----------
    src = B.FIXTURES / "audio" / "hard.wav"
    ffmpeg_cut(src, B.FIXTURES / "audio" / "neg.wav", NEG_SECONDS)
    fixtures["neg"]["audio"] = ["neg.wav"]
    fixtures["neg"]["sentences"] = fixtures["clean"]["sentences"][:NEG_SENTENCES]
    print(f"neg: {NEG_SENTENCES} sentences, {NEG_SECONDS}s of foreign narration")

    # --- mp3 set: part 1 trimmed, part 2 kept whole (no reference) ------
    fx = fixtures["mp3set"]
    p = fx["parts"][0]
    n, cut = cut_at_sentence(p["sentences"], [r["start"] for r in gt["clean"]["sentences"]])
    if cut < B.duration(B.FIXTURES / "audio" / p["audio"]) - 0.5:
        ffmpeg_cut(B.FIXTURES / "audio" / p["audio"], B.FIXTURES / "audio" / "_t.wav", cut)
        (B.FIXTURES / "audio" / "_t.wav").replace(B.FIXTURES / "audio" / p["audio"])
    p["sentences"] = p["sentences"][:n]
    print(f"mp3set: {n} + {len(fx['parts'][1]['sentences'])} sentences, "
          f"{cut:.1f}s + {B.duration(B.FIXTURES / 'audio' / fx['parts'][1]['audio']):.1f}s")

    B.dump_json(fixtures, B.FIXTURES / "fixtures.json")
    for name, fx in fixtures.items():
        if "sentences" in fx:
            B.dump_json(fx["sentences"], B.FIXTURES / "text" / f"{name}.json")


if __name__ == "__main__":
    main()
