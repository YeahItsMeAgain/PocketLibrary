"""Crash-safety demonstration: a multi-file book that resumes per file.

ADR 0009 says a job that dies mid-book resumes from the last completed chapter,
not from the start. This is the benchmark's stand-in for that queue row: it
checkpoints after each audio file and can SIGKILL itself to prove it.

  python job_resume.py --kill-after 0   # dies after file 1
  python job_resume.py                  # resumes; only file 2 runs
"""
from __future__ import annotations

import argparse
import os
import signal
import time

import benchlib as B
import candlib as C
from cand_whispercpp import MODELS, run_one

STATE = B.RESULTS / "resume" / "state.json"


def vmhwm_mb():
    with open("/proc/self/status") as f:
        for line in f:
            if line.startswith("VmHWM:"):
                return round(int(line.split()[1]) / 1024, 1)
    return None


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixture", default="mp3set")
    ap.add_argument("--candidate", default="whisper-tiny.en")
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--kill-after", type=int, default=-1)
    a = ap.parse_args()

    state = B.load_json(STATE) if STATE.exists() else {}
    fx = C.load_fixture(a.fixture)
    parts = C.fixture_parts(fx)
    total_audio = sum(B.duration(p[0]) for p in parts)
    print(f"job start: {len(parts)} files, {total_audio:.0f}s of audio, "
          f"{len(state)} already checkpointed", flush=True)

    base = 0
    sentences = []
    for idx, (audio, sents, offset) in enumerate(parts):
        key = audio.name
        if key in state:
            print(f"  [{idx}] {key}: skipped (checkpoint exists)", flush=True)
            sentences.extend(state[key]["sentences"])
            base += len(sents)
            continue
        t0 = time.perf_counter()
        words = run_one(MODELS[a.candidate], audio, a.threads, None)
        w = [B.norm_token(x[0]) for x in words]
        st = [x[1] + offset for x in words]
        got = C.emit_start_times(sents, w, st, [x[3] for x in words])
        for s in got:                       # global index across the book
            s["i"] += base
        state[key] = {
            "audio": key, "offset": round(offset, 3), "sentences": got,
            "text_support": round(C.pair_score(sents, w), 3),
            "seconds": round(time.perf_counter() - t0, 1),
            "audio_seconds": round(B.duration(audio), 2),
        }
        base += len(sents)
        sentences.extend(got)
        tmp = STATE.with_suffix(".tmp")
        B.dump_json(state, tmp)
        tmp.replace(STATE)                  # atomic: artifact only when complete
        print(f"  [{idx}] {key}: done in {state[key]['seconds']}s "
              f"({state[key]['audio_seconds']/state[key]['seconds']:.2f}x), "
              f"checkpointed", flush=True)
        if idx == a.kill_after:
            print("  simulated crash mid-book (SIGKILL)", flush=True)
            os.kill(os.getpid(), signal.SIGKILL)

    # ---- stitched artifact, same shape as every other candidate ----------
    audio_s = sum(v["audio_seconds"] for v in state.values())
    secs = sum(v["seconds"] for v in state.values())
    payload = {
        "candidate": f"{a.candidate}-resume",
        "model_id": MODELS[a.candidate].name,
        "model_bytes": MODELS[a.candidate].stat().st_size,
        "notes": "multi-file job: checkpoint per audio file, resumed from the "
                 "part boundary after a SIGKILL",
        "fixtures": {
            a.fixture: {
                "audio_seconds": round(audio_s, 2),
                "sentences": sorted(sentences, key=lambda s: s["i"]),
                "text_support": round(
                    sum(v["text_support"] * v["audio_seconds"] for v in state.values())
                    / audio_s, 3),
                "mean_conf": None,
                "wall_seconds": round(secs, 1),
                "speed_x_realtime": round(audio_s / secs, 2) if secs else None,
                "peak_rss_mb": vmhwm_mb(),
                "checkpoints": list(state),
                "partials": {k: v["seconds"] for k, v in state.items()},
            }
        },
    }
    B.dump_json(payload, B.RESULTS / "raw" / f"{a.candidate}__{a.fixture}.json")
    print(f"artifact written: {audio_s:.0f}s in {secs:.0f}s "
          f"({audio_s/secs:.2f}x), peak {vmhwm_mb()} MB")


if __name__ == "__main__":
    main()
