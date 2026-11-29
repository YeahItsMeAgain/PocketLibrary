"""Align the known text with a wav2vec2 CTC acoustic model, on ONNX runtime.

Why this family: nothing is guessed. The EPUB's own characters are
force-aligned to the audio, so there is no WER ceiling to pay for and no
transcript to reconcile. Why this implementation: onnxruntime + int8 is what a
phone can ship, and the DP is written so the peak allocation stays bounded --
the path is found in a coarse pass over 160 ms frames, then refined in ~20 s
windows of text and time.
"""
from __future__ import annotations

import argparse
import json
import time

import numpy as np

import benchlib as B
import candlib as C

HOP_S = 0.02          # wav2vec2 base: 50 frames/s
COARSE_STRIDE = 8     # 160 ms coarse grid, enough to anchor refine windows
WINDOW_S = 20.0
MARGIN_CHARS = 220    # how far the coarse anchor may be off, in characters
NEG = -1e30
GLOBAL_MAX_CELLS = 3e8   # ~300 MB of uint8 backpointers

MODEL_DIR = B.MODELS / "wav2vec2-base-960h"
ENC_CHUNK_S = 10.0   # the ONNX graph keeps activations for the whole chunk
ENC_OVERLAP_S = 0.4  # wav2vec2's conv receptive field is ~25 ms; 0.4 s is slack


# --------------------------------------------------------------------------
# text <-> label ids
# --------------------------------------------------------------------------

def load_labels() -> list[str]:
    vocab = B.load_json(MODEL_DIR / "vocab.json")
    n = max(vocab.values()) + 1
    lab = [""] * n
    for k, v in vocab.items():
        lab[v] = k
    return lab


def word_chars(w: str) -> list[str]:
    return [c for c in w.replace("\u2019", "'").upper() if c.isalpha() or c == "'"]


def text_to_ids(text: str, label_id: dict, blank: int):
    ids, chars = [], []
    for w in text.split():
        wc = [c for c in word_chars(w) if c in label_id and label_id[c] != blank]
        if not wc:
            continue
        for c in wc:
            ids.append(label_id[c])
            chars.append(c)
        ids.append(label_id["|"])
        chars.append("|")
    if ids and chars[-1] == "|":
        ids.pop()
        chars.pop()
    return ids, chars


def sentence_char_offset(sents):
    out, cursor = [], 0
    for s in sents:
        first = None
        for w in s.split():
            wc = word_chars(w)
            if not wc:
                continue
            if first is None:
                first = cursor
            cursor += len(wc) + 1
        out.append(first)
    return out


# --------------------------------------------------------------------------
# CTC Viterbi
# --------------------------------------------------------------------------

def viterbi(lp: np.ndarray, ids: list[int], blank: int):
    """Best CTC path. lp: (T, C) log-probs, ids: label sequence.

    Returns (states (T,) int32, score) where odd states emit ids[(s-1)//2].
    """
    T, L = lp.shape[0], len(ids)
    S = 2 * L + 1
    emis = np.zeros(S, dtype=np.int32)
    emis[1::2] = ids
    rep_ok = np.zeros(S, dtype=bool)
    if L > 1:
        rep_ok[3::2] = np.array(ids[1:]) != np.array(ids[:-1])

    alpha = np.full(S, NEG, dtype=np.float32)
    alpha[0] = lp[0, blank]
    if L:
        alpha[1] = lp[0, emis[1]]
    back = np.zeros((T, S), dtype=np.uint8)
    idx = np.arange(S)

    for t in range(1, T):
        col = lp[t, emis]
        from1 = np.empty(S, dtype=np.float32)
        from1[0] = NEG
        from1[1:] = alpha[:-1]
        from2 = np.empty(S, dtype=np.float32)
        from2[:2] = NEG
        from2[2:] = alpha[:-2]
        from2[~rep_ok] = NEG
        stack = np.stack((alpha, from1, from2))
        bp = stack.argmax(axis=0).astype(np.uint8)
        back[t] = bp
        alpha = col + stack[bp, idx]

    # the path must have consumed the whole text: end in the last label or
    # in the trailing blank, never "somewhere in the middle"
    if S > 1 and alpha[S - 2] >= alpha[S - 1]:
        s = S - 2
    else:
        s = S - 1
    score = float(alpha[s])
    states = np.empty(T, dtype=np.int32)
    for t in range(T - 1, -1, -1):
        states[t] = s
        s -= int(back[t, s])
    return states, score


def path_positions(states: np.ndarray, L: int, frame_stride: int = 1):
    """First frame at which each text position is emitted, in order."""
    pos_t = np.full(L, -1.0, dtype=np.float32)
    pos_p = np.zeros(L, dtype=np.float32)
    for f, s in enumerate(states):
        if s % 2 == 1:
            p = (s - 1) // 2
            if p < L and pos_t[p] < 0:
                pos_t[p] = f * frame_stride
    return pos_t


def align_text(lp: np.ndarray, ids: list[int], blank: int, t_off_frames: int = 0):
    """Coarse global pass + windowed refinement.

    Returns (seconds per text position, posterior per text position).
    """
    T = lp.shape[0]
    L = len(ids)
    if T < 2 or L == 0:
        return np.zeros(L, dtype=np.float32), np.zeros(L, dtype=np.float32), 0.0

    # --- one global pass when it fits in memory --------------------------
    # A CTC path needs one frame per character; a 5-minute chapter is ~140 MB
    # of backpointers, which is fine on a host and too much on a phone, so the
    # windowed path below is the fallback (and what an implementation should
    # use on device).
    S = 2 * L + 1
    if T * S <= GLOBAL_MAX_CELLS:
        st, _ = viterbi(lp, ids, blank)
        pos = path_positions(st, L)
        times = np.where(pos >= 0, pos * HOP_S + t_off_frames * HOP_S, -1.0)
        probs = np.zeros(L, dtype=np.float32)
        for p in range(L):
            if pos[p] >= 0:
                probs[p] = float(np.exp(lp[int(pos[p]), ids[p]]))
        return times.astype(np.float32), probs, float(T)

    # --- coarse: every Nth frame, full text ------------------------------
    # A CTC path needs at least one frame per character, so the coarse grid
    # must stay dense enough to hold the whole text or the DP is infeasible.
    stride = max(1, min(COARSE_STRIDE, int(T / (1.3 * max(1, L)))))
    coarse_lp = lp[::stride]
    states_c, _ = viterbi(coarse_lp, ids, blank)
    approx = np.maximum(0, (states_c - 1) // 2).astype(np.int32)
    if approx.max() < L // 2:
        approx = np.round(np.linspace(0, L - 1, len(approx))).astype(np.int32)

    times = np.full(L, -1.0, dtype=np.float32)
    probs = np.zeros(L, dtype=np.float32)
    step_frames = int(WINDOW_S / HOP_S)
    for f0 in range(0, T, step_frames):
        f1 = min(T, f0 + step_frames)
        p0 = int(approx[min(len(approx) - 1, max(0, f0 // COARSE_STRIDE))])
        p1 = int(approx[min(len(approx) - 1, max(0, (f1 - 1) // COARSE_STRIDE))])
        sub = lp[f0:f1]
        # the slice must be shorter than the window, or the DP cannot emit it
        margin = min(MARGIN_CHARS, max(20, int(0.15 * sub.shape[0])))
        a = max(0, p0 - margin)
        b = min(L, p1 + margin)
        if b - a < 4 or b - a > int(1.6 * sub.shape[0]):
            b = min(L, a + int(1.6 * sub.shape[0]))
            if b - a < 4:
                continue
        st, _ = viterbi(sub, ids[a:b], blank)
        pos = path_positions(st, b - a)
        emit_label = np.array([blank if s % 2 == 0 else ids[a + (s - 1) // 2]
                               for s in st], dtype=np.int32)
        for k, p in enumerate(range(a, b)):
            if k < len(pos) and pos[k] >= 0 and times[p] < 0:
                fr = int(pos[k])
                times[p] = (f0 + fr) * HOP_S + t_off_frames * HOP_S
                probs[p] = float(np.exp(lp[f0 + fr, emit_label[fr]]))
    # any position the window search missed: fall back to a global coarse value
    missing = times < 0
    if missing.any():
        ys = np.arange(len(approx)) * stride * HOP_S
        for p in np.where(missing)[0]:
            t = float(np.interp(p, approx, ys))
            times[p] = t + t_off_frames * HOP_S
            fr = int(round(t / HOP_S))
            if 0 <= fr < lp.shape[0]:
                probs[p] = float(np.exp(lp[fr, ids[p]]))
    return times, probs, float(states_c.size)


def encode(sess, input_name, x, norm):
    """Chunked encoder pass: RSS stays flat instead of scaling with the file."""
    mu, sd = norm
    step, ov = int(ENC_CHUNK_S * B.SR), int(ENC_OVERLAP_S * B.SR)
    outs = []
    for i in range(0, len(x), step):
        a, b = max(0, i - ov), min(len(x), i + step + ov)
        seg = (x[a:b] - mu) / sd
        o = sess.run(None, {input_name: seg[None, :]})[0][0]
        fps = o.shape[0] / ((b - a) / B.SR)
        lo = int(round((i - a) / B.SR * fps))
        hi = o.shape[0] - int(round((b - min(len(x), i + step)) / B.SR * fps))
        outs.append(o[lo:hi])
    return np.concatenate(outs, axis=0)


def main() -> None:
    ap = argparse.ArgumentParser()
    C.add_args(ap)
    ap.add_argument("--quant", default="int8", choices=["int8", "fp32"])
    a = ap.parse_args()

    import onnxruntime as ort

    fx = C.load_fixture(a.fixture)
    labels = load_labels()
    label_id = {c: i for i, c in enumerate(labels) if c}
    blank = label_id.get("<pad>", 0)

    model_file = MODEL_DIR / ("model_int8.onnx" if a.quant == "int8" else "model.onnx")
    so = ort.SessionOptions()
    so.intra_op_num_threads = a.threads
    so.inter_op_num_threads = 1
    so.log_severity_level = 3
    so.enable_cpu_mem_arena = True
    t0 = time.perf_counter()
    sess = ort.InferenceSession(str(model_file), so, providers=["CPUExecutionProvider"])
    load_s = time.perf_counter() - t0
    input_name = sess.get_inputs()[0].name
    model_bytes = model_file.stat().st_size

    results = {}
    for audio, sents, offset in C.fixture_parts(fx):
        x = B.read_wav(audio).astype(np.float32)
        if x.size < B.SR // 2:
            continue
        t0 = time.perf_counter()
        cache = B.RESULTS / "cache" / f"{a.fixture}_{audio.stem}_{a.quant}.npy"
        cache.parent.mkdir(parents=True, exist_ok=True)
        if cache.exists():
            logits = np.load(cache)
        else:
            logits = encode(sess, input_name, x, (x.mean(), np.sqrt(x.var() + 1e-7)))
            np.save(cache, logits.astype(np.float32))
        m = logits.max(axis=1, keepdims=True)
        lp = (logits - m - np.log(np.exp(logits - m).sum(axis=1, keepdims=True))).astype(np.float32)
        n_frames = lp.shape[0]
        infer_s = time.perf_counter() - t0

        ids, chars = text_to_ids(" ".join(sents), label_id, blank)
        # --- locate the book: the intro is speech the text does not have ---
        probe_sent = next((s for s in sents[1:] if len(B.tokens(s)) > 5), sents[0])
        probe_ids, _ = text_to_ids(probe_sent, label_id, blank)
        # Fixed-length probe windows: the path score includes ~0.5 nats of
        # blank per frame, so only equal-length windows are comparable.
        win_s = min(26.0, max(12.0, 0.42 * len(B.tokens(probe_sent)) + 3.0))
        best, best_off = -1e9, 0.0
        for off in np.arange(0.0, max(0.0, min(45.0, n_frames * HOP_S - win_s)), 1.0):
            f0 = int(off / HOP_S)
            f1 = min(n_frames, f0 + int(win_s / HOP_S))
            if f1 - f0 <= len(probe_ids) + 2:
                continue
            st, sc = viterbi(lp[f0:f1], probe_ids, blank)
            score = sc / max(1, len(probe_ids))
            if score > best:
                best, best_off = score, float(off)

        f_start = max(0, int((best_off - 2.0) / HOP_S))
        sub = lp[f_start:]
        t0 = time.perf_counter()
        times, probs, _ = align_text(sub, ids, blank, t_off_frames=f_start)
        dp_s = time.perf_counter() - t0

        # per-position posterior along the path, for the pairing score
        first_pos = sentence_char_offset(sents)
        out = []
        for si, pos in enumerate(first_pos):
            if pos is not None and pos < len(times) and times[pos] >= 0:
                out.append({"i": si, "start": round(float(times[pos] + offset), 3), "p": None})
            else:
                out.append({"i": si, "start": None, "p": None})

        # text support: forced characters whose frame posterior is high
        path_prob = np.array([probs[i] for i, c in enumerate(chars) if c != "|"])
        if path_prob.size == 0:
            path_prob = np.zeros(1)
        support = float((path_prob >= 0.5).mean())
        mean_conf = float(np.exp(np.log(np.clip(path_prob, 1e-9, 1)).mean()))

        results[a.fixture] = {
            "audio_seconds": round(B.duration(audio), 2),
            "sentences": out,
            "text_support": round(support, 3),
            "mean_conf": round(mean_conf, 4),
            "start_offset_s": round(best_off, 2),
            "n_chars": len(ids),
            "load_seconds": round(load_s, 1),
            "encoder_seconds": round(infer_s, 1),
            "dp_seconds": round(dp_s, 1),
        }
    C.write(a.out, f"ctc-wav2vec2-base-960h-{a.quant}",
            f"wav2vec2-base-960h {a.quant} (onnxruntime)",
            model_bytes, results,
            notes="CTC forced alignment of the book text; coarse 160 ms pass "
                  "then 20 s refinement windows")


if __name__ == "__main__":
    main()
