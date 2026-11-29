"""Run one candidate on one fixture and record what the phone would care about:
wall time, peak RSS of the whole process tree, and the host's load while it ran.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import psutil

import benchlib as B


def tree_rss_mb(proc: psutil.Process):
    total = 0
    try:
        procs = [proc] + proc.children(recursive=True)
    except psutil.Error:
        return 0
    for p in procs:
        try:
            total += p.memory_info().rss
        except psutil.Error:
            pass
    return total / (1024 * 1024)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--name", required=True)
    ap.add_argument("--fixture", required=True)
    ap.add_argument("--script", required=True)
    ap.add_argument("--script-args", default="")
    ap.add_argument("--out", required=True)
    ap.add_argument("--timeout", type=int, default=2400)
    a = ap.parse_args()

    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_suffix(".raw.json")
    cmd = [sys.executable, str(B.BENCH / "scripts" / a.script),
           "--fixture", a.fixture, "--out", str(tmp)] + a.script_args.split()
    load0 = os.getloadavg()
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, start_new_session=True)
    ps = psutil.Process(proc.pid)
    peak = 0.0
    while proc.poll() is None:
        peak = max(peak, tree_rss_mb(ps))
        if time.perf_counter() - t0 > a.timeout:
            proc.kill()
            raise SystemExit(f"timeout after {a.timeout}s")
        time.sleep(0.2)
    wall = time.perf_counter() - t0
    load1 = os.getloadavg()
    if proc.returncode != 0:
        raise SystemExit(f"candidate failed: {a.name} {a.fixture} rc={proc.returncode}")

    payload = B.load_json(tmp)
    for fx, res in payload["fixtures"].items():
        res["wall_seconds"] = round(wall, 2)
        res["speed_x_realtime"] = round(res["audio_seconds"] / wall, 2) if wall else None
        res["peak_rss_mb"] = round(peak, 1)
        res["host_load_1m"] = [round(load0[0], 2), round(load1[0], 2)]
    B.dump_json(payload, out)
    tmp.unlink()
    print(f"{a.name:28s} {a.fixture:7s} {wall:7.1f}s  peak {peak:7.1f} MB  "
          f"speed {payload['fixtures'][a.fixture]['speed_x_realtime']}x  "
          f"support {payload['fixtures'][a.fixture]['text_support']}")


if __name__ == "__main__":
    main()
