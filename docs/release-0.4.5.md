# PocketLibrary 0.4.5 release notes

This update makes PocketLibrary much smaller to download. The app itself is
now about a quarter of its old size, and the pieces it used to carry inside
the download — spine art, narration alignment and the dictionary — are
fetched once, on your first launch, and then kept across every later update.

## What you'll see

- **A much smaller download.** The app is 36 MB instead of about 160 MB, so
  installs and updates are faster and use far less data.
- **One short first-launch download.** On Wi-Fi the app fetches its models
  and dictionary by itself, with a simple progress bar — about 123 MB once
  only. After that they stay on your phone through future upgrades, so you
  never fetch them again.
- **Objects stay put on a stack.** Turn a book in a pile and a plant or
  ornament on top now turns with it, instead of sliding along the cover.
- **Move objects between shelves.** While editing, you can carry a plant,
  photo or ornament straight onto the next shelf and leave it there.

## Before you update

Install over your current version as usual. Nothing you have — books,
shelves, framed photos, reading progress — is touched, and there is no need
to uninstall or clear anything.

One thing to know: after updating, the first launch may fetch the models
and dictionary once (about 123 MB). Do it on Wi-Fi if you can. If your
phone already set those pieces up, it fetches nothing and opens straight
away.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying what the opening
download page showed and for how long.

## Why it happened

The app used to ship its spine-art models, its narration alignment model
and its dictionary inside the APK, so every install and every update carried
about 124 MB of pieces that rarely change. Those pieces now live as
separately published packs, verified against fixed checksums before they
are unpacked, and stored where upgrades cannot wipe them. Your phone
checks each pack before using it, and a half-finished or damaged download
never replaces a working one.

The shelf fixes are smaller. An object on top of a stack was painted from
the pile's edge position, while the top book turns about its own centre —
so the cover moved under a still object. Objects are now measured from
their place on the top book's cover and painted from there. Carrying an
object to another shelf uses the same room and spacing rules as placing it
there in the first place.

## Numbers

- Version 0.4.5 (versionCode 4005), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.5.apk` · 36,088,259 bytes
- SHA-256 `8352905d9ad561a40fac27fa3a0a5e8a9ef21dbb0326e40feed9581eda77e842`
