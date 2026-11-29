"""Emit the report's markdown tables from results/scores.json."""
from __future__ import annotations

import benchlib as B

ORDER = ["clean", "hard", "music", "mp3set", "neg"]


def fmt(v, nd=2, suffix=""):
    if v is None:
        return "—"
    if isinstance(v, float):
        return f"{v:.{nd}f}{suffix}"
    return f"{v}{suffix}"


def main():
    scores = B.load_json(B.RESULTS / "scores.json")
    rows = []
    for cand, c in scores.items():
        for fx in ORDER:
            r = c["fixtures"].get(fx)
            if not r:
                continue
            rows.append((cand, c, fx, r))

    # --- accuracy table -------------------------------------------------
    print("| candidate | model | fixture | sentences scored | coverage | "
          "median err | p95 err | >2 s |")
    print("|---|---|---|---|---|---|---|---|")
    for cand, c, fx, r in rows:
        if fx == "neg":
            continue
        print(f"| `{cand}` | {c['model_id']} | {fx} | {fmt(r.get('n_scored'))} | "
              f"{fmt(r.get('coverage'), 2)} | {fmt(r.get('median'), 2,' s')} | "
              f"{fmt(r.get('p95'), 2, ' s')} | {fmt(r.get('gross_gt2s'))} |")

    # --- confidence / pairing table -------------------------------------
    print("\n| candidate | clean | hard | music | mp3set | **neg** | gap |")
    print("|---|---|---|---|---|---|---|")
    for cand, c in scores.items():
        vals = []
        for fx in ("clean", "hard", "music", "mp3set"):
            r = c["fixtures"].get(fx, {})
            vals.append(r.get("text_support"))
        neg = c["fixtures"].get("neg", {}).get("text_support")
        pos = [v for v in vals if v is not None]
        gap = (min(pos) - neg) if (pos and neg is not None) else None
        print(f"| `{cand}` | " + " | ".join(fmt(v, 3) for v in vals) +
              f" | **{fmt(neg, 3)}** | {fmt(gap, 3)} |")

    # --- cost table ------------------------------------------------------
    print("\n| candidate | download | peak RSS | clean x realtime | hard | music | mp3set | neg 90 s |")
    print("|---|---|---|---|---|---|---|---|")
    for cand, c in scores.items():
        rss = max((r.get("peak_rss_mb") or 0) for r in c["fixtures"].values())
        speeds = [c["fixtures"].get(f, {}).get("speed_x_realtime") for f in ORDER]
        print(f"| `{cand}` | {c['model_bytes']/1e6:.0f} MB | {rss:.0f} MB | " +
              " | ".join(fmt(s, 2, "×") for s in speeds) + " |")


if __name__ == "__main__":
    main()
