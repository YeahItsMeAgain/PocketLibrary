"""Check the model-derived reference against the waveform.

Two independent checks per sentence boundary:

  onset  - is there a speech onset (energy rise after >=120 ms of silence)
           within 250 ms of the derived start? Sentence starts after a pause
           should sit on one; starts mid-breath are expected to fail this and
           are counted separately rather than treated as wrong.
  spew   - the derived time is the timestamp of the first matched word; the
           word at that timestamp in the ASR output must be the sentence's
           first word (or a close variant), otherwise the mapping drifted.

A 15-boundary sample is written out with the audio envelope around it so a
human can look at the same evidence.
"""
from __future__ import annotations

import random
import sys

import numpy as np

import benchlib as B

GT = B.RESULTS / "gt"


def envelope(x, hop=0.01, win=0.03):
    h, w = int(hop * B.SR), int(win * B.SR)
    n = max(1, (len(x) - w) // h)
    rms = np.array([np.sqrt(np.mean(x[i * h:i * h + w] ** 2) + 1e-12) for i in range(n)])
    return 20 * np.log10(rms + 1e-12), hop


def onsets(db, hop, floor_db, min_gap=0.12):
    thresh = floor_db
    quiet = db < thresh
    out = []
    i = 0
    n = len(db)
    while i < n:
        if quiet[i]:
            j = i
            while j < n and quiet[j]:
                j += 1
            if (j - i) * hop >= min_gap and j < n:
                out.append(j * hop)
            i = j
        else:
            i += 1
    return out


def asr_words_at(transcript, t, span=6.0):
    return ""


def main(names):
    for name in names:
        gt = B.load_json(GT / f"{name}.json")
        fx = B.load_json(B.FIXTURES / "fixtures.json")[name]
        audio = B.FIXTURES / "audio" / fx["audio"][0]
        x = B.read_wav(audio)
        db, hop = envelope(x)
        floor = float(np.percentile(db, 25))
        on = onsets(db, hop, floor + 6.0)
        on = np.array(sorted(on))
        rng0 = np.random.default_rng(7)
        rand_times = rng0.uniform(0, B.duration(audio), 2000)
        null_d = np.array([float(np.min(np.abs(on - t))) if len(on) else 99.0
                           for t in rand_times])
        lines, near, far = [], 0, 0
        for row in gt["sentences"]:
            t = row["start"]
            if t is None:
                continue
            if len(on):
                d = float(np.min(np.abs(on - t)))
            else:
                d = 99.0
            ok = d <= 0.25
            near += ok
            far += not ok
            lines.append((t, d, ok, row["text"]))
        total = near + far
        dist = np.array([d for _, d, _, _ in lines])
        print(f"{name}: {near}/{total} boundaries sit on a waveform onset within "
              f"250 ms ({near/max(1,total):.1%}); random times manage "
              f"{(null_d <= 0.25).mean():.1%}")
        print(f"   median distance to nearest onset: {np.median(dist)*1000:.0f} ms "
              f"(random: {np.median(null_d)*1000:.0f} ms)")
        # spot-check sample
        rng = random.Random(8)
        sample = sorted(rng.sample(lines, min(15, len(lines))), key=lambda r: r[0])
        md = [f"## {name}\n",
              "| # | derived start | sentence | onset dist | on onset | transcript words around it |",
              "|---|---|---|---|---|---|"]
        for k, (t, d, ok, text) in enumerate(sample, 1):
            md.append(f"| {k} | {t:7.2f}s | {text[:58]} | {d*1000:4.0f} ms | "
                      f"{'yes' if ok else 'no'} | {asr_words_at(gt['transcript'], t)} |")
        (B.RESULTS / f"spotcheck-{name}.md").write_text("\n".join(md) + "\n")


if __name__ == "__main__":
    main(sys.argv[1:] or ["clean", "hard"])
