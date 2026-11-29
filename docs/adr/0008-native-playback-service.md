# Playback is a native MediaSessionService behind a Tauri mobile plugin

The WebView cannot be the player. Android's WebView has no `MediaSession`, so an
`<audio>` element produces no media notification, no lock-screen controls and no
media buttons; it also cannot start a foreground service of its own, which is
what keeps a process alive while the screen is off. Both facts are current at
the time of writing: Chromium issue 40765779 is still open and its newest
comment (September 2026) says the same. Screen-off playback was a hard
requirement, so this ruled out the web route before any UI was designed.

Playback therefore runs in Kotlin: Media3 `ExoPlayer` inside a
`MediaSessionService` with foreground-service type `mediaPlayback`, which needs
`FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_MEDIA_PLAYBACK` — both normal
permissions, no runtime prompt — and whose media-style notification Media3 posts
itself, exempt from `POST_NOTIFICATIONS`. The service is registered the way the
update installer already is: a Tauri mobile plugin through
`register_android_plugin`, shipped in the Gradle/manifest overlay that
`scripts/android-patches/` re-applies after a regenerate. That plugin was the
precedent that made this affordable; before it existed, the repo had no Kotlin
of its own at all.

The plugin is bespoke rather than a dependency. The survey found exactly one
plugin doing `ExoPlayer` plus `MediaSessionService` (`tauri-plugin-native-audio`,
14 stars, a README that says it was AI-written, pinning Media3 1.4.1 against
1.11.1 stable) and one whose repository is now a 404. Its Kotlin is useful as a
reference for `content://` handling under SAF; it is not a thing to ship.

The seam's awkward corner is direction. `run_mobile_plugin` is request/response,
so Kotlin cannot report position, buffering or "the sleep timer expired" back
through it; those arrive by JNI into Rust, which is also what keeps the position
truthful while the WebView is suspended. Two things follow: **the native service
owns the listening position**, writing it as it goes and pushing it to Rust,
because a position that only exists in a page that Android may kill is not a
position; and **the sleep timer lives in Kotlin**, since a hidden WebView
throttles timers and a JS timer would drift or stop.

Chapters are the exception. Media3 exposes no chapter track for a `.m4b`, so
chapter marks are parsed in Rust from the container and turned into seeks, which
is also why a narration's chapter list is a domain fact rather than a playback
detail. Consequence: this is the first product Kotlin surface in the shell that
does more than hand an APK to the installer, so it needs a device pass on real
hardware — emulators lie about background audio — and an explicit Android
manifest entry for the service, `exported` and typed, in the overlay.
