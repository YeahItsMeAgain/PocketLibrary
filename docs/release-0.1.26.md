# PocketLibrary 0.1.26 release notes

Cover art is back on Art spines, and the jacket in the download sheet keeps one
size while the cover loads.

## What you'll see

- Art spines show the cover's artwork again. Books whose title sits over a large
  flat area no longer turn into a plain colour board; the art behind the type is
  kept.
- The jacket in the download sheet stays the same size from the first thumbnail
  to the finished cover. The sheet no longer jumps while a download runs.
- On the first launch after updating, every spine is rebuilt once. The shelf may
  say *Preparing spines* for a short while; nothing needs doing.

## Before you update

It installs over 0.1.25 with the same signing key. Your library, labels, reading
progress and folder access stay. The one-time spine rebuild is expected.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, or screenshot the book and
the spine it shows. A spine that is still a flat colour is the most useful
report.

## Why it happened

The engine had a rule for heavy-type jackets: when most of the spine window was
covered by text and the pixels between the letters were flat, it replaced the
window with a printed-paper board in the jacket's colour. That rule shipped in
0.1.22, but phones that upgraded from an earlier version kept cached strips
made before it, so the art stayed. A fresh 0.1.25 cache regenerated the strips
and exposed the boards. The engine now always repairs the painted window and
keeps the cover's own art; the final-strip check and the Cloth fallback still
reject a bad result. The spine pipeline is now 6, so every cached board is
regenerated once.

The download sheet sized its jacket with `width:auto` and a maximum, so the
66×100 row thumbnail rendered at its real size until the 324×500 full cover
arrived, which filled the frame. The image now fills the frame in both states
with `object-fit: contain`, so only the artwork changes, not the box.

## Numbers

- Version 0.1.26 (versionCode 1026), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.26.apk` · 68,315,425 bytes
- SHA-256 `6004ba23ab4d84fc073a02b84f1d3ae9319c1aaf350c57b4ae212cd683b090bf`
- Spine pipeline 6 and schema 8; every cached spine rebuilds once
