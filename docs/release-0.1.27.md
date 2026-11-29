# PocketLibrary 0.1.27 release notes

Art spines now choose artwork that survives the title removal, and the edition
chooser keeps its covers inside their cards.

## What you'll see

- *Rock Paper Scissors* and other covers with a large title now show the art
  that remains after the words are removed, instead of a flat colour board or a
  Cloth spine.
- If a spine was rejected in 0.1.26, the first launch after updating rebuilds it
  once. The shelf may say *Preparing spines* for a while.
- **More than one edition might match** stays readable: each cover sits inside
  its own card instead of spilling across the sheet at full image size.

## Before you update

It installs over 0.1.26 with the same signing key. Your library, labels, reading
progress and folder access stay. The one-time spine rebuild is expected.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, or screenshot the book and
the spine it shows. A spine still rejected after the rebuild is the most useful
report.

## Why it happened

The window picker scored the whole crop, including the title letters. A black
window full of white type looked like artwork because the letters supplied all
the contrast; once the letters were removed, nothing was left and the final
check rejected the strip. The score now also measures the pixels the text mask
leaves behind, so a window with real art outranks one whose only detail was the
type. The same Rock Paper Scissors cover now selects the paper-doll window and
keeps the result.

The edition chooser rendered `.enrichment-candidates` and its cover frame with
no styles at all: only the card width was defined, so a fetched 900×1350 jacket
painted at full size and overlapped the sheet. The missing grid, card, frame and
image rules are now in `covers.css`, with the image contained in a fixed
two-thirds frame.

The spine pipeline is now 7, so every cached 0.1.26 fallback is regenerated
once.

## Numbers

- Version 0.1.27 (versionCode 1027), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.27.apk` · 68,313,677 bytes
- SHA-256 `82499b1358a4caf869673d114450bc86bbd6b3631158457a62d254419c17283f`
- Spine pipeline 7 and schema 8; every cached spine rebuilds once
