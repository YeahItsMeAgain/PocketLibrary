"""Build the benchmark fixtures.

Everything is derived from files already in fixtures/sources/, so the set is
reproducible: LibriVox 64 kbps chapter MP3s (public domain) and the matching
Project Gutenberg plain text.

Outputs (all under fixtures/):
  audio/<fixture>.wav        16 kHz mono PCM, what every candidate reads
  text/<fixture>.json        {"sentences": [...], "parts": [...]}
  fixtures.json              the manifest the runner and scorer read
"""
from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import benchlib as B

SRC = B.FIXTURES / "sources"
AUD = B.FIXTURES / "audio"
TXT = B.FIXTURES / "text"


def section(text: str, start_marker: str, end_marker: str) -> str:
    i = text.index(start_marker)
    j = text.index(end_marker, i + len(start_marker))
    return text[i:j]


def main() -> None:
    AUD.mkdir(parents=True, exist_ok=True)
    TXT.mkdir(parents=True, exist_ok=True)

    pp = B.clean_gutenberg((SRC / "pg1342.txt").read_text())
    sh = B.clean_gutenberg((SRC / "pg1661.txt").read_text())

    pp1 = section(pp, "It is a truth universally acknowledged", "CHAPTER II.")
    pp2 = section(pp, "Mr. Bennet was among the earliest", "CHAPTER III.")
    scandal = section(sh, "To Sherlock Holmes she is always", "II. THE RED-HEADED LEAGUE")

    # ---- clean: whole LibriVox chapter 1 (5:28) -------------------------
    B.to_wav(SRC / "pp_01.mp3", AUD / "clean.wav")
    clean_sents = ["CHAPTER I."] + B.split_sentences(pp1)

    # ---- mp3set: chapters 1 and 2 as two files --------------------------
    B.to_wav(SRC / "pp_01.mp3", AUD / "mp3set_01.wav")
    B.to_wav(SRC / "pp_02.mp3", AUD / "mp3set_02.wav")
    mp3set_parts = [
        {"audio": "mp3set_01.wav", "sentences": ["CHAPTER I."] + B.split_sentences(pp1)},
        {"audio": "mp3set_02.wav", "sentences": ["CHAPTER II."] + B.split_sentences(pp2)},
    ]

    # ---- hard: first 5:30 of a Conan Doyle story, Victorian spelling ----
    # The cut is mid-story on purpose: it is what a chapter-sized file looks
    # like, and the fixture text is trimmed to what is actually spoken.
    B.to_wav(SRC / "sherlock_01_full.mp3", AUD / "hard.wav", start=0, dur=330)
    hard_sents_all = ["I. A SCANDAL IN BOHEMIA"] + B.split_sentences(scandal)

    # ---- neg: the same Doyle narration paired with the Austen chapter ----
    neg_sents = clean_sents

    # ---- music: the clean chapter under a low-level orchestral bed ------
    bed = SRC / "bed.mp3"
    if bed.exists():
        B.to_wav(SRC / "pp_01.mp3", AUD / "_clean_tmp.wav")
        subprocess.run(
            [
                "ffmpeg", "-nostdin", "-y", "-loglevel", "error",
                "-i", str(AUD / "_clean_tmp.wav"),
                "-stream_loop", "-1", "-i", str(bed),
                "-filter_complex",
                "[1:a]volume=0.10[bed];[0:a]volume=1.0[voice];"
                "[voice][bed]amix=inputs=2:duration=first:normalize=0[a]",
                "-map", "[a]", "-ac", "1", "-ar", str(B.SR),
                "-c:a", "pcm_s16le", str(AUD / "music.wav"),
            ],
            check=True,
        )
        (AUD / "_clean_tmp.wav").unlink()

    fixtures = {
        "clean": {
            "audio": ["clean.wav"],
            "sentences": clean_sents,
            "kind": "positive",
            "note": "LibriVox Pride and Prejudice ch.1 (solo), Gutenberg 1342",
        },
        "mp3set": {
            "parts": mp3set_parts,
            "kind": "positive",
            "note": "two MP3 files, chapters 1-2, offsets stitched as one book",
        },
        "hard": {
            "audio": ["hard.wav"],
            "sentences": hard_sents_all,  # trimmed to spoken range after GT
            "kind": "positive",
            "note": "Conan Doyle, A Scandal in Bohemia, first 5:30",
        },
        "neg": {
            "audio": ["hard.wav"],
            "sentences": neg_sents,
            "kind": "negative",
            "note": "Doyle narration against Austen text: must score low",
        },
        "music": {
            "audio": ["music.wav"],
            "sentences": clean_sents,
            "kind": "positive",
            "note": "clean chapter mixed with an orchestral bed at -20 dB",
        },
    }

    for name, fx in fixtures.items():
        if "sentences" in fx:
            B.dump_json(fx["sentences"], TXT / f"{name}.json")

    B.dump_json(fixtures, B.FIXTURES / "fixtures.json")
    for name, fx in fixtures.items():
        if "audio" in fx:
            print(name, fx["audio"], B.duration(AUD / fx["audio"][0]), len(fx["sentences"]))
        else:
            print(name, [p["audio"] for p in fx["parts"]],
                  sum(len(p["sentences"]) for p in fx["parts"]))


if __name__ == "__main__":
    main()
