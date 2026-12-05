# How shipped readers advance the narration highlight

Measured and decompiled 2026-12-05 on this checkout. This is the reference for
any feature that ties text to a playing voice: Follow's highlight, seek-on-tap,
word-level work, or a future read-along mode. It records **what other
implementations do**, **what we measured on a real Book**, and **the constants
worth copying**. It is not a decision record; the shipped rule lives in
[ADR 0014](adr/0014-follow-lights-a-sentence-when-it-begins.md).

Two kinds of claim appear throughout:

- **[VERIFIED]** read directly in a binary, source file, spec or vendor doc;
  quoted below with a link or a decompiled excerpt.
- **[INFERRED]** our reading of indirect evidence, flagged where it is used.

## 0. The rule, in one table

Every implementation we could inspect switches on the **audio clock crossing the
unit's start time** (`playhead >= start`). Nobody pre-lights the next unit by
more than ~100 ms.

| Implementation | Advance predicate | Pre-roll |
|---|---|---|
| **Audible Android** (shipped APK, v26.47.01) | `playhead >= audioStartMs`, throttled to 100 ms | one predictive path, hard-capped at **≤100 ms** |
| Readium `r2-navigator-js` | `currentTime >= clipEnd − 0.05` | **50 ms** |
| foliate-js | `items[i+1].begin <= t` | **0 ms** |
| Readest | `currentTime >= clipEnd`, 50 ms poll | **0 ms** |
| EPUB 3.3 Media Overlays | spec defines the *unit*, not the *timing* | none defined |

Read that as: **light a unit when it begins, not before.** The only licensed
lead is tens of milliseconds, and it exists to absorb scheduler/poll jitter — in
the web players it is smaller than their own polling error, so copying it copies
a bug workaround without the bug.

## 1. Audible Android — decompiled

### 1.1 Getting the APK and tools (reproducible)

- `https://d.apkpure.com/b/APK/com.audible.application?version=latest` → 200,
  171,343,802 bytes, `versionName 26.47.01`, sha256
  `9893a23e2e92d1ee8f0e438e0981b7d8f20782d`.
  - **It needs a mobile `User-Agent` and `Referer: https://apkpure.com/`**;
    without them the endpoint returns 403. Cost us a false "blocked" verdict the
    first time.
- `jadx 1.5.3` (GitHub release zip) and `androguard 4.1.4` in a venv.
  `--single-class` decompilation (~2 min per class) is enough; do not decompile
  the whole 171 MB APK.
- **`androguard`'s `AnalyzeAPK` crashes on this APK** (`TypeError: Strings must
  be encoded before hashing`). Work around it by instantiating
  `androguard.core.dex.DEX` per dex file.

### 1.2 The sync data model

`com/audible/playersdk/immersion/model/EbookPosition` — a 4-field class whose own
`toString` names the fields:

```java
"...EbookPosition(audioStartMs=", ", audioEndMs=", ", ebookStart=", ", ebookEnd="
```

So the highlighted unit is **`(audioStartMs, audioEndMs) → (ebookStart,
ebookEnd)`**: a character range in the ebook tied to an audio span. That is
granularity-agnostic — a word, phrase, sentence or paragraph all fit. Audible's
press release says word-by-word; the data model cannot confirm the shipped
granularity. **[INFERRED]** that shipped sync files are sub-sentence, because the
marketing says so and the class is `EbookPosition`, not `EbookSentence`.

The parser reads a flat binary record of **16 bytes**, little-endian:

```java
byte[] bArr = new byte[16];
while (fileInputStream.read(bArr) == 16) {
    int ebookStart = byteBuffer.getInt(0);
    int ebookEnd   = byteBuffer.getInt(4);
    int audioStart = byteBuffer.getInt(8);   // ms
    int audioEnd   = byteBuffer.getInt(12);  // ms
```

The stripped `Companion` class confirms the layout with field names
`SYNC_ENTRY_SIZE_BYTES`, `EBOOK_START_OFFSET`, `EBOOK_END_OFFSET`,
`AUDIO_START_OFFSET`, `AUDIO_END_OFFSET`,
`IMMERSION_READING_POSITION_UPDATE_THROTTLE_MS`, `POSITION_DRIFT_TOLERANCE_MS`.

### 1.3 The 100 ms throttle

```java
ElapsedTimeThrottle throttle = new ElapsedTimeThrottle(100);
// release(): return uptimeMillis() >= last + interval
```

The highlight is recomputed **at most every 100 ms**.

### 1.4 The advance rule

Decompiled control flow (jadx cannot fully decompile the method; the CFG is
intact):

1. Look up the chapter's sorted entry list; fetch the cached `(index, entry)`.
2. Fast path, try `index+1`:
   - `positionMs < next.audioStartMs` → **return null (do not advance)**.
   - `positionMs − next.audioStartMs > 2000` → return null (too far; fall
     through to binary search).
   - otherwise return `next`.
3. Otherwise binary-search the last entry with `audioStartMs <= positionMs`.

The `const-wide/16 v5, 2000` is a **lag-recovery** tolerance, not a lead: "if the
playhead has sailed >2 s past a unit's start, stop walking entry by entry and
binary-search". The normal path **never advances to a future unit**.

### 1.5 The one place it looks ahead — and its 100 ms budget

There is a dedicated class, `EbookPositionManagerImpl$schedulePredictiveHighlight$1`,
behind the WeLab flag `ADBL_ANDROID_IR_PREDICTIVE_HIGHLIGHT` (debug toggler
`PredictiveHighlightToggler`). The whole policy, with constants:

```java
long delayMs = (long) ((next.audioStartMs - playhead) / speed);
if (0 > delayMs) goto LBail;        // already in the past
long total = (long) (elapsedSinceTick / speed) + delayMs;
if (100 < total) goto LBail;        // *** bail if the lead would exceed 100 ms ***
DelayKt.b(delayMs, cont);           // sleep the exact remainder
broadcast(nextEntry);               // switch at the boundary
```

> **The predictive path only runs when the next unit starts within 100 ms; it
> then sleeps the remainder and switches at the boundary. Lead ≤100 ms by
> construction, and only one unit ahead.**

This is the most useful single data point here: the most sophisticated shipping
implementation in the market deliberately caps lookahead at 100 ms. It treats
≤100 ms as jitter absorption, not as anticipation. A *visible* "reads ahead"
complaint therefore implies a lead far above 100 ms, or a wrong playhead — not a
missing offset.

### 1.6 What Audible calls "in sync"

```java
// SupplementalContentDriftConfig
public static final DriftThresholds b = new DriftThresholds(1000, 500);
// DriftThresholds.toString -> "driftThresholdMs=, driftCorrectionThresholdMs="
```

Drift of **>1000 ms is a fault; it corrects at >500 ms** for Immersion Reading.
The constants are verified; which is threshold vs correction is **[INFERRED]**
from the constructor order and the field names.

### 1.7 Rendering path

The range goes to a **WebView** over a JS bridge named
`"ImmersionReadingDispatcher"`, as `SetHighlightRange { start, end }` with the
JS method name `setHighlightRange`. Messages back: `reportBookACR`,
`loadingStateChanged`, `fontSettingChanged`, `reportError`, `pageNavigated`,
`toggleControlsVisibility`, `dictionaryStateChanged`.

**The ebook is Amazon's KfW (Kindle for Web) bundle loaded from
`read.amazon.<tld>`, and the highlight engine is server-side JS.** So the
advance policy is in the APK, but the exact CSS/DOM rule for word-vs-sentence is
**not** — the app only ships character ranges. Do not claim otherwise.

## 2. The other implementations

| App / spec | Unit | Advance | Lead | Source |
|---|---|---|---|---|
| Readium / Thorium | SMIL `<par>` | `currentTime >= clipEnd − 0.05` | 50 ms | `r2-navigator-js`, `media-overlays.ts` L227 |
| foliate-js | SMIL `<par>` item | `while (items[i+1].begin <= t) i++`, unhighlight when `t > activeItem.end` | 0 ms | `epub.js`, `class MediaOverlay` |
| Readest | SMIL `<par>` | `currentTime >= clipEnd`, 50 ms poll backstop | 0 ms | `MediaOverlayClient.ts` |
| EPUB 3.3 Media Overlays | element named by `<text src>` (finest authored `<par>`) | spec defines the unit, **not** when; RS says class added "during playback" | none | EPUB 3.3 §9, EPUB RS 3.3 §9.2.3 |
| Apple Books Read Aloud | word **or** sentence, author's choice | on clip start (`clipBegin`) | none stated | Apple Books Asset Guide |
| audiobookshelf | — | **no audio/text highlight feature exists** (open issue #189) | n/a | issue #189 |
| Storyteller (aligner) | sentence by default; word times available | consumer app's choice | n/a | The Algorithm docs |
| Android platform TTS | utterance range | `onRangeStart` — "about to speak the specified range" | ~0 | `UtteranceProgressListener` |
| Kindle Word Runner | one word, RSVP, **no audio** | fixed WPM timer | n/a | press/teardown |

Kindle Immersion Reading is **[INFERRED]** to share Audible's engine: Audible
ships the same `whispersync` / `lph` / `EbookPosition` SDK packages. The Kindle
APK was not decompiled. Word Runner is not an audio feature and should not be
cited as one.

Amazon's patent [`US9792027B2`](https://patents.google.com/patent/US9792027B2/en)
does say the cue "may indicate … a word or sentence a fixed distance away" — but
only for a **user-dragged** pointer while scrubbing, where the audio is sped up or
slowed to close the gap. It does **not** license a passive pre-light.

## 3. Latency: which part of the pipeline is already compensated

### 3.1 Media3 already subtracts mixer/hardware latency [VERIFIED]

`AudioTrackPositionTracker.getCurrentPositionUs()` ends with:

```java
positionUs = max(0, positionUs - latencyUs);
```

and `maybeUpdateLatency` computes that as `AudioTrack.getLatency() - bufferSize`,
clamped at zero. `AudioTimestamp.nanoTime` is documented as "the estimated time
when the frame **was presented**". `ExoPlayer.getCurrentPosition()` is therefore
intended to approximate **what is audible**, not what has been written to the
buffer.

**Do not subtract a fixed 100–300 ms "hardware buffer" from
`getCurrentPosition()`** when the `AudioTimestamp` path is active: you would
make the highlight late by exactly that amount. Amazon's Fire TV AV-sync guidance
says the same, normatively: trust the returned values "without using any
additional hard-coded offset"; experimental offsets are "strongly discouraged".

If the playhead is instead an *uncompensated* one — raw
`AudioTrack.getPlaybackHeadPosition()`, a wall-clock accumulated from `play()`,
or `getCurrentPosition()` before Media3 has an advancing timestamp — then it *is*
ahead of the speaker and does need compensating. Decide by source, not by habit.

### 3.2 The 100–300 ms number is a Bluetooth/normal-path number [VERIFIED]

Android's NDK audio-latency guide:

> `android.hardware.audio.low_latency` indicates a continuous output latency of
> 45 ms or less.
> There is currently **no API to determine audio latency over any path on an
> Android device at runtime.**

A Bluetooth A2DP sink can be 150–300 ms; wired low-latency is <45 ms; the device
class is unknowable at runtime. That is exactly why Amazon says don't hard-code
an offset and why Audible caps its predictive lead at 100 ms and lets the player
be the clock.

### 3.3 Polling granularity is a real error source [VERIFIED]

- HTML `<audio>` `timeupdate` fires roughly **4×/s** (~250 ms). Readest's own
  comment: "`timeupdate` alone fires only ~4x/sec, too coarse for word-level
  narration" — it keeps `CLOCK_POLL_MS = 50`.
- Media3 `AudioTimestampPoller`: 10 ms while initialising, 10 s once it trusts an
  advancing timestamp; raw `getPlaybackHeadPositionUs()` has ~20 ms granularity.
- Media3 issue #3286 (2026) — dynamic scheduling made `getCurrentPosition()`
  stale by up to 200 ms. A read-along on an affected build can sit *behind*;
  code that "compensates" by pre-lighting then reads *ahead* on a fixed build.
  See also issue #3503 (position ahead of playback after an adjusted seek).

### 3.4 What counts as "in sync"

Audible's binary answers this better than any spec: >1 s is a fault, correct at
>500 ms (§1.6). Common broadcast lip-sync guidance puts detection around ±100 ms,
but we found **no citable, peer-reviewed number specific to text**. Treat
"±100 ms is imperceptible for text" as **[INFERRED]**; it is consistent with
Audible's cap and Readium's pre-roll, not documented.

## 4. What we measured on *Ready Player One*

Method: the probe's own per-sentence log and a rebuilt artifact, driven through
the real reader by the harness (§5). The independent ground truth is the
waveform's speech onsets from `ffmpeg`/`silencedetect`, which does not share the
acoustic model.

**The map is not the source of "early".**

- Each confident sentence's `startMs` versus the nearest **waveform speech
  onset**, matched within 400 ms at phrase boundaries: **min −40 ms, p10 −10 ms,
  median +40 ms, p90 +170 ms, max +320 ms** over 72 matches. It is late in the
  median and early by more than 20 ms in only 2 cases.
- Versus the acoustic model's own greedy per-word decode: **median 0 ms**, and
  never more than **20 ms** early.

**The highlight *was* early, by the size of the unit and the opening.** Follow lit
a whole sentence the instant its start passed, and — the bug — returned a
chapter's **first** sentence for any position before it:

| Symptom | Before | After |
|---|---|---|
| Text lit before its sentence begins (opening) | every sample from 0 s, up to **12.7 s** early | **0/15** |
| A sentence the voice has not reached (mid-book) | 0/40 | 0/40 |
| The 17 s sentence still follows | yes | yes |
| Paint lag behind its own start | median ~0.7 s, p90 ~0.9 s, max 1.7 s | unchanged (lateness is safe) |

The 12.7 s is not a constant: it is the gap between the chapter's audio start and
its first confident sentence. At every later window the same branch spanned up to
`ALIGN_WINDOW_LEAD_MS` (30 s).

**A whole sentence is a coarse unit.** Highlighted span lengths in window 1:
median **6.3 s**, p90 **14.0 s**, max **31.7 s**. Whatever the switch rule, a
listener reading the whole lit sentence is reading text the voice has not
reached. That is a *design* fact about sentence granularity, not a clock error,
and it is the reason word-level timing is attractive. It is also why word-level
timing must be *measured*, never interpolated — see §6.

## 5. Reproducing the numbers

Everything below is on this host; substitute your own Book.

**The map the reader uses.** The probe prints one row per sentence, which
`scripts/follow-harness.mjs` turns into an artifact and hands to the real reader:

```bash
# 1. ask the phone-equivalent aligner for a window (ignored test; needs model)
ALIGN_MODELS_DIR=/tmp/opencode/align-models \
ORT_DYLIB_PATH=/tmp/opencode/onnx-venv/lib/python3.13/site-packages/onnxruntime/capi/libonnxruntime.so.1.32.0 \
ALIGN_PROBE_EPUB="…/Title.epub" ALIGN_PROBE_MP3="…/Title.mp3" \
ALIGN_PROBE_ALIGN=1 ALIGN_PROBE_SENTENCES=1 \
  cargo test -p pocketlibrary_core --test align_probe -- --ignored --nocapture \
  > /tmp/opencode/probe-verify-notes.log

# 2. drive the real reader on the real EPUB/map and print each symptom
RPO_NOTES=/tmp/opencode/probe-verify-notes.log \
RPO_SENTENCES=/tmp/opencode/rpo-sentences.tsv \
  node scripts/follow-harness.mjs
```

The harness is `tests/e2e/follow-harness.spec.ts`, one test per symptom:

1. is Follow on at the first kept sentence (prints the raw `data-spoken` /
   painted text per second — the honest view, before `mapSentence` is trusted);
2. seeks keep the paint on the spoken sentence;
3. a 17 s sentence follows at all;
4. paint lag behind the sentence it names;
5. 1.5× playback;
6. the paint never names a sentence the voice has not reached;
8. **nothing is lit before its sentence begins** (the regression test for the
   bug in §4).

There is no symptom 7; an earlier draft measured the signed offset and was folded
into 6 and 8. **`mapSentence("")` must return null** — `startsWith("")` is true,
so an empty paint otherwise matches sentence one and invents a 12.7 s "early"
that is not there. That false positive cost more time than the bug.

**The independent ground truth** (no model): decode the narration to 16 kHz mono
and take speech onsets.

```bash
ffmpeg -i narration.mp3 -t 600 -ac 1 -ar 16000 -f s16le rpo16k.raw
# silence-split the raw stream; onsets in seconds
ffmpeg -f s16le -ar 16000 -ac 1 -i rpo16k.raw -af silencedetect=n=-35dB:d=0.25 -f null - 2>&1
```

Compare each `startMs` to the onset at the same phrase boundary and report the
*signed* difference. Positive = map late; negative = map early. Report quartiles
and the count early beyond 20 ms, not a mean — a handful of large misses hides in
a mean.

## 6. Constants worth copying

| Parameter | Value | Basis |
|---|---|---|
| Light unit *N* | at `playhead >= start[N]` | [VERIFIED] all four readers + Audible |
| Move off *N* | at `playhead >= start[N+1]` (on the *next* start, not `end[N]`) | [VERIFIED] foliate/Readest |
| Lead | **0 ms**; hard cap 100 ms if a lead is ever proven necessary | [VERIFIED] Audible cap |
| Clock | `ExoPlayer.getCurrentPosition()` (Media3 past #3286), polled ≤100 ms | [VERIFIED] Media3 compensates `AudioTimestamp`; Audible throttles at 100 ms |
| Subtract hardware buffer | **no**, when the clock is `AudioTimestamp`-backed | [VERIFIED] Amazon AV-sync guidance; Media3 source |
| Subtract buffer | **yes**, only for a raw `getPlaybackHeadPosition()` / wall-clock accumulator | [INFERRED] §3.1 |
| Drift that is broken | >1000 ms; correct at >500 ms | [VERIFIED] Audible `DriftThresholds(1000, 500)` |
| Per-switch error to accept | ±100 ms | [INFERRED] consistent with the above; no text-specific study |

## 7. What not to do

- **Do not pre-light the next unit.** Every implementation advances at the
  boundary; the only lead any of them ships is ≤100 ms of jitter absorption.
- **Do not subtract a hardware-buffer constant from a Media3 clock.** It is
  already compensated; you would land late.
- **Do not interpolate word positions** from sentence boundaries. It is the one
  mechanism that can render text before the clock reaches it, because the
  silence between sentences gets credited to the current sentence and its words
  finish early. Readest states this explicitly: *"does not interpolate word
  positions inside a clip, so the highlight can never drift out of sync."*
  Grow only words that have their own measured start; with sentence boundaries
  alone, do not grow.
- **Do not hold `N` lit past `start[N+1]`.** An overlapping stale highlight reads
  as "the highlight is wrong", a different bug from "early".
- **Do not claim the map is inaccurate without an independent check.** Here it
  agreed with the waveform to tens of milliseconds; the error was in the reader's
  selection rule.

## 8. Sources

- EPUB 3.3 Media Overlays — <https://www.w3.org/TR/epub-33/#sec-media-overlays>
- EPUB Reading Systems 3.3 §9.2.3 — <https://www.w3.org/TR/epub-rs-33/>
- IDPF accessibility guidelines, "Highlighting" — <https://idpf.github.io/a11y-guidelines/content/overlays/hilite.html>
- Apple Books Asset Guide — <https://help.apple.com/itc/booksassetguide/en.lproj/itcf373ff8f8.html>
- Readium `r2-navigator-js`, `media-overlays.ts` — <https://github.com/readium/r2-navigator-js/blob/develop/src/electron/renderer/media-overlays.ts>
- foliate-js, `epub.js` `class MediaOverlay` — <https://github.com/johnfactotum/foliate-js/blob/main/epub.js>
- Readest `MediaOverlayClient.ts` — <https://github.com/readest/readest/blob/main/apps/readest-app/src/services/tts/mediaOverlay/MediaOverlayClient.ts>
- Readest read-along design note — <https://github.com/readest/readest/blob/main/apps/readest-app/docs/read-along-narration.md>
- Storyteller alignment algorithm — <https://storyteller-platform.dev/docs/the-algorithm/>
- audiobookshelf feature request #189 — <https://github.com/advplyr/audiobookshelf/issues/189>
- W3C epub-specs issue #2917 (multi-granularity) — <https://github.com/w3c/epub-specs/issues/2917>
- Audible Immersion Reading press release — <https://www.audible.com/about/newsroom/audible-launches-immersion-reading-for-deeper-engagement-with-books>
- Amazon patent US9792027B2 — <https://patents.google.com/patent/US9792027B2/en>
- Media3 `AudioTrackPositionTracker` — <https://github.com/androidx/media/blob/release/libraries/exoplayer/src/main/java/androidx/media3/exoplayer/audio/AudioTrackPositionTracker.java>
- Media3 issue #3286 (stale `getCurrentPosition()`) — <https://github.com/androidx/media/issues/3286>
- Media3 issue #3503 (position ahead after adjusted seek) — <https://github.com/androidx/media/issues/3503>
- Android NDK audio latency — <https://developer.android.com/ndk/guides/audio/audio-latency>
- `AudioTimestamp` — <https://developer.android.com/reference/android/media/AudioTimestamp>
- `UtteranceProgressListener#onRangeStart` — <https://developer.android.com/reference/android/speech/tts/UtteranceProgressListener>
- Amazon Fire TV AV synchronization — <https://developer.amazon.com/docs/fire-tv/audio-video-synchronization.html>

## 9. Suppressing the native text-selection menu (item 4 in the reader)

Not about timing, but it lives beside it because it is the same "who owns the
text overlay" question, and the answer is short and verified.

Android's WebView starts the Copy / Select all / Share toolbar itself, on top of
any popover the page draws. Chain, verified in AOSP and Chromium `main`:

`SelectionPopupControllerImpl.showActionModeOrClearOnFailure()` →
`View.startActionMode(cb, TYPE_FLOATING)` → `ViewGroup` → `DecorView` →
`Window.getCallback().onWindowStartingActionMode(cb, type)`.

Three facts decide the design:

- Returning **`null`** makes Chromium call `clearSelection()`. The selection —
  and with it the app's own highlight popover — dies.
- Returning a **non-null** mode keeps the selection and Blink's drag handles,
  because `DecorView` only builds the floating toolbar when the callback returns
  null. Nothing is drawn, and there is no one-frame flash.
- The mode must report **`TYPE_FLOATING`**; a `TYPE_PRIMARY` answer is filed in a
  different slot and tears down the app's action bar.

So `MainActivity` overrides `onWindowStartingActionMode(callback, type)` and
returns `NoSelectionToolbar`, a no-op floating `ActionMode`. `ActionMode.setType`
and `Activity.onWindowStartingActionMode(cb, type)` are **public** SDK API
(checked with `javap` against `android-36/android.jar`), and `WryActivity`
exposes `open fun onWebViewCreate(webView)`. Both files live in
`scripts/android-patches/overlay/`, which `apply.py` copies wholesale; the
generated tree is never edited by hand.

`WebSettings.setDisabledActionModeMenuItems` cannot do this: it only exposes
SHARE, WEB_SEARCH and PROCESS_TEXT — Copy and Select all stay. CSS
`-webkit-touch-callout: none` is iOS-only. Page-side
`getSelection().removeAllRanges()` works but flashes the menu and loses the drag
handles, so it is a fallback only.

Text fields keep the native menu: the activity exempts
`WebView.HitTestResult.EDIT_TEXT_TYPE`, so the note box and the search field
still copy and paste. Because the reader's own popover is now the only menu, it
carries a **Copy** button.

Prior art agrees: Readium overrides `startActionMode` on its own WebView subclass
(its public `selectionActionModeCallback` config), compose-rich-editor PR #634 and
two long-lived Stack Overflow answers override the window callback and return a
no-op mode precisely to avoid the flash. We take the window-callback variant
because Wry generates `RustWebView` by JNI class name, so it cannot be subclassed
without duplicating a generated file.

Unverified on hardware: OEM WebView divergence and whether `getHitTestResult()`
is fresh when the callback runs. If it is stale the effect is only that the
native menu appears — the pre-change behaviour — never a lost selection.

## 10. Two phone-log findings (0.1.38, 2026-12-05)

From the owner's own diagnostics on a real device, while Follow felt "completely
wrong". Both are fixed; the numbers are the evidence.

### 10.1 The ResizeObserver loop was real, continuous, and expensive

`js_error: ResizeObserver loop completed with undelivered notifications`
appeared **12,925 times** across the log's sessions — the logger's dedup counts
included, 7,758 of them in one twenty-minute window on 0.1.38. Bursts arrive
exactly every 10 s with ~1,200 counts each, which is a per-frame loop, not a
resize event.

`foliate` expands the iframe from inside its `ResizeObserver` callback, and the
expand writes iframe/element sizes that resize the body and fire the observer
again. The guard compared a *body* measurement, which the expand itself changes,
so it could never prove the work was done. The fix compares the **text size** the
expand is derived from (`#contentSizeNow`), so a callback with nothing new to do
is a no-op, and rounds the measurements because a phone's fractional device pixel
ratio makes raw CSS pixels differ by a hair.

This matters to Follow directly: a main thread in that loop is a main thread the
4 Hz playhead poll and the CFI search have to share.

### 10.2 A shared "release" timer let one chase end the other's guard

The log shows Follow switching itself off seconds after being switched on:

```
10:40:17 on: resumed
10:40:24 off: scrolled
10:40:25 on: toggled
10:40:33 off: scrolled
```

Two chases move the page — the jump to a sentence, and (new in 0.1.38) the
re-anchor inside a long one. Both mark the page as ours for 600 ms so their own
scroll is not read as the reader taking over, **and both cleared the same
`followReleaseTimer`**. The second chase therefore cancelled the first's guard,
which could expire while that scroll was still arriving; `stopFollowByScroll`
then saw the page off its sentence and logged a takeover.

Ownership is now a **deadline that can only be extended** (`holdPageFor` /
`followOwnedUntil`), with a unit test for the overlap. `docs` note: this is why
"auto-scroll mid-sentence" and "Follow turns itself off" were the same bug seen
twice.

## 11. "The current paint is not what is said" (0.1.39, 2026-12-05)

The owner's report was exact, and it is the sharpest test this file has had:

> the sentence painted is "I didn't know anything about who Aech was in the real
> world" … the spoken sentence is "It was an unspoken rule among gunters"

Those are text indices **1004** and **1021** — the page was **seventeen
sentences behind** the voice, not ahead of it. Two measurements ruled out the
obvious suspects before the real one was found.

**The map is not wrong there, and the position is not wrong either.** Decoding
the real MP3 at the app's own reported position and transcribing it with the
project's model produced "… a pointy chin and a perpetual smirt i found her
unfearably attractive … i didnt know anything about who h was in the real
word". That is the map's sentence, word for word. The same check at 5730 s and
5765 s matched the map sentence each time. So neither the timings nor the clock
had drifted.

**What actually happened.** The voice left the last completed window. The map
covered 5154410–5754410; its last sentence was text 1004 at 5750148–5754417,
ending on the window's own audio edge. Past that point `alignedAt` is false,
Follow reports `ahead`/`pending` and stops — and the highlight painted before
the jump **stayed lit indefinitely**, because `followStep` removed the previous
annotation only when a *newer* sentence replaced it. A stop has no newer
sentence, so nothing ever removed it.

Measured on the phone, twice:

```
pos=5773248  align=pending  follow=off  spoken=""   (nothing is being said)
last paint: "I didn't know anything about who Aech was"   (text 1004)
voice:      text 1021
```

and, after a jump to 90:20 with the map ending at 94:58, the paint sat on the
old sentence for the whole 14 s sample with **0 paint changes**.

**The rule, now enforced.** A highlight is a claim about what is being said
*now*. When the voice is not inside any mapped sentence — a jump into an
unmapped stretch, the voice leaving the aligned text, the map still being
worked on — the page claims nothing, so the last highlight is withdrawn. The
CFI is deliberately *kept* as the next search's anchor even though the paint is
gone: it records where the voice was, and forgetting it would make the next
sentence search start from the page instead.

Verified on the device: jumping past `coveredEnd` leaves the reader with no
highlight and the honest line "Follow has reached the end of the aligned text ·
transcribing · ~9m…", and the section's foliate overlayer holds **0** drawn
shapes. `tests/unit/followPaint.test.ts` pins the transitions, including that a
stop clears the claim and keeps the anchor.
