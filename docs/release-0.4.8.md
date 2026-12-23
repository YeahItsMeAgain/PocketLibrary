# PocketLibrary 0.4.8 release notes

This update fixes the startup crash, makes sharing diagnostics work again,
and keeps background downloads, model packs, and narration alignment running
when Android blocks a notification. Torrent audiobook downloads also resume
properly after a pause or interruption.

## What you'll see

- The app opens to your library instead of crashing or stopping on "Library
  unavailable".
- **Send diagnostics** in Settings opens the Android share sheet again.
- Downloads, model packs, and alignment keep running in the background. If
  Android refuses the notification at first, it appears when you return to the
  app and the work keeps going.
- A torrent audiobook that was paused or interrupted resumes from the pieces
  already downloaded when you retry, instead of repeating the same failure.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying what you were doing
when it happened.

## Why it happened

The app started its queues and workers while the library database was still
opening. Early requests could reach state that had not been set up yet and
crash the app. Diagnostics sharing used a content URI whose provider was
missing from the Android manifest. Android 12 and newer can refuse a
foreground-service start while the app is in the background; the plugin and
the watchers treated that refusal as final instead of trying again when the
app came back to the foreground.

A torrent download kept its entry in the shared BitTorrent session after a
pause or failure. Retrying picked up that paused or errored entry and failed
at once without using the pieces already on disk. Retries now resume a paused
entry and reset an errored one while keeping staged pieces.

## Numbers

- Version 0.4.8 (versionCode 4008), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.8.apk` · 36,270,627 bytes
- SHA-256 `13351ec55dd490e8ff954c45d940453d88079f9fbc1f969f348a0462afb10b4b`
