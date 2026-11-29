# 02: Listening with the screen off

**What to build:** Press play on an Audiobook and hear it. It keeps playing with
the screen off and the app in the background, and the lock screen and
notification offer play, pause and skip. This is the ticket where the native
playback service lands.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] Play from the Flip starts audio; pause and resume respond within a beat.
- [ ] Audio continues with the screen off and with the app backgrounded, for at least ten minutes on a real device.
- [ ] The media notification and lock screen show jacket, title and author, and their play/pause and skip controls work.
- [ ] Audio focus is respected: another app taking focus pauses playback, and playback resumes when focus is given back.
- [ ] Force-stopping the app stops playback cleanly, and deleting the Book stops it too.
- [ ] A device checklist entry records the screen-off run, the lock-screen controls and battery over half an hour.

## Comments

Implemented on `feat/audiobooks`. The shell gains `src-tauri/src/audio/`: an
`AudioPlugin` and a Media3 `MediaSessionService` (`AudioService`) in the
android-patches overlay, registered in `run()` the way `UpdatesPlugin` is. The
service owns an `ExoPlayer`, handles audio focus, posts Media3's media
notification, and offers ±30 s skip as session commands. Playback state and
position come back to Rust by JNI (`AudioBridge.onPlayback`), are mirrored for
`playback_state` and re-emitted as `playback://state`. The manifest overlay adds
`FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `WAKE_LOCK` and the
typed `mediaPlayback` service entry; Gradle gains Media3 1.11.1. Deleting a Book
stops the player when it owns that Book.

The Flip's Listen action now starts, pauses and resumes playback (testid
`detail-listen`). Desktop commands answer idle so `cargo check`, the web build
and the mock stay green.

**Verified here:** `./scripts/check.sh` fast gate, including the new
`tests/e2e/playback.spec.ts`; `./scripts/android-patch.sh apply` and `check`;
`cargo check --release --target aarch64-linux-android` for the shell; and a full
`npm run tauri android build -- --apk --target aarch64 --ci`, so the Kotlin
compiles and the APK carries the typed service, the three permissions and the
Media3 classes.

**Unproven — needs the phone:** this host has no emulator package, no system
image and no attached device. Screen-off playback, the lock-screen and
notification surfaces, audio focus, force-stop, delete-while-playing and the
30-minute battery figure are all untested. The entry is written in
`docs/device-checklist.md`; run it before shipping.
