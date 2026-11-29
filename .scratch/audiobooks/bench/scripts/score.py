"""Score every candidate run against the reference and the pairing check."""
from __future__ import annotations

import sys
from pathlib import Path

import benchlib as B

RAW = B.RESULTS / "raw"
GT = B.RESULTS / "gt"

POSITIVE = ("clean", "hard", "music")
PAIRED = {"mp3set": "clean"}  # mp3set part 1 shares the clean reference


def gt_for(fixture: str):
    name = PAIRED.get(fixture, fixture)
    p = GT / f"{name}.json"
    if not p.exists():
        return None
    return B.load_json(p)


def score(fixture, fx, res, ref):
    pred = {s["i"]: s for s in res["sentences"]}
    pairs, missing, gross = [], 0, 0
    for row in ref["sentences"]:
        i, t = row["i"], row["start"]
        if t is None:
            continue
        p = pred.get(i, {}).get("start")
        if p is None:
            missing += 1
            continue
        e = abs(p - t)
        pairs.append(e)
        if e > 2.0:
            gross += 1
    errs = sorted(pairs)
    n = len(errs)
    out = {
        "n_ref": len(ref["sentences"]),
        "n_scored": n,
        "coverage": round(n / max(1, len(ref["sentences"])), 3),
        "median": round(errs[n // 2], 3) if n else None,
        "p95": round(errs[min(n - 1, int(round(0.95 * (n - 1))))], 3) if n else None,
        "mean": round(sum(errs) / n, 3) if n else None,
        "gross_gt2s": gross,
        "text_support": res.get("text_support"),
        "mean_conf": res.get("mean_conf"),
        "audio_seconds": res.get("audio_seconds"),
        "wall_seconds": res.get("wall_seconds"),
        "speed_x_realtime": res.get("speed_x_realtime"),
        "peak_rss_mb": res.get("peak_rss_mb"),
        "host_load_1m": res.get("host_load_1m"),
    }
    return out


def main():
    fixtures = B.load_json(B.FIXTURES / "fixtures.json")
    scores = {}
    for path in sorted(RAW.glob("*.json")):
        payload = B.load_json(path)
        cand = payload["candidate"]
        per = {}
        for fixture, res in payload["fixtures"].items():
            ref = gt_for(fixture)
            if ref is None:
                per[fixture] = {
                    "text_support": res.get("text_support"),
                    "mean_conf": res.get("mean_conf"),
                    "audio_seconds": res.get("audio_seconds"),
                    "wall_seconds": res.get("wall_seconds"),
                    "speed_x_realtime": res.get("speed_x_realtime"),
                    "peak_rss_mb": res.get("peak_rss_mb"),
                    "note": "no reference derived for this fixture",
                }
            else:
                per[fixture] = score(fixture, fixtures[fixture], res, ref)
        entry = scores.setdefault(cand, {"model_id": payload.get("model_id"),
                                         "model_bytes": payload.get("model_bytes"),
                                         "notes": payload.get("notes"),
                                         "fixtures": {}})
        entry["fixtures"].update(per)      # one file per candidate x fixture
    B.dump_json(scores, B.RESULTS / "scores.json")

    # --- printed matrix -------------------------------------------------
    cands = list(scores)
    fxs = [f for f in fixtures]
    print(f"{'candidate':34s} {'fixture':8s} {'cov':>5s} {'med':>6s} {'p95':>6s} "
          f"{'>2s':>4s} {'sup':>6s} {'conf':>6s} {'xRT':>6s} {'RSS':>7s}")
    for c in cands:
        for f in fxs:
            r = scores[c]["fixtures"].get(f)
            if not r:
                continue
            fmt = lambda k, w, p="": (f"{r[k]:{w}{p}}" if r.get(k) is not None else "-")
            print(f"{c[:34]:34s} {f:8s} {fmt('coverage',5,'.2f'):>5s} "
                  f"{fmt('median',6,'.2f'):>6s} {fmt('p95',6,'.2f'):>6s} "
                  f"{fmt('gross_gt2s',4):>4s} {fmt('text_support',6,'.3f'):>6s} "
                  f"{fmt('mean_conf',6,'.3f'):>6s} {fmt('speed_x_realtime',6,'.2f'):>6s} "
                  f"{fmt('peak_rss_mb',7):>7s}")


if __name__ == "__main__":
    main()
