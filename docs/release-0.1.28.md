# PocketLibrary 0.1.28 release notes

Cloth and Typography now read and place their type exactly like Art, and the
Spine editor no longer repeats the same spine at shelf size.

## What you'll see

- On Cloth and Typography spines the title reads top-down, the same way as on
  Art. The author is the full name in two small lines at the bottom of the
  spine, not vertical text running beside the title.
- Label codes sit in that same bottom foot on every face, under the author.
- Opening **Edit → Spine** shows the large jacket and the three style tiles
  only. The duplicate 33px “At shelf size” strip is gone.

## Before you update

It installs over 0.1.27 with the same signing key. Your library, labels,
reading progress and folder access stay. There is no spine rebuild this time.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, or screenshot the book and
the face you chose. A face whose author still runs vertically is the most
useful report.

## Why it happened

Each face had grown its own type block. Cloth set its title and author along a
bottom-up axis; Typography set both top-down in the same block; Art used a
top-down title and a separate horizontal foot. The Studio drew the first two
and the shelf drew them again differently. All three faces now share one title
area and one horizontal foot author helper, so the canvas and the shelf agree.

The duplicate shelf-size strip was a second preview of the same generated
strip. It was removed from the editor and its styles.

## Numbers

- Version 0.1.28 (versionCode 1028), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.28.apk` · 68,309,473 bytes
- SHA-256 `4e1c0e78267da0646d5a75ed52e0cd77677766baca5a4749d2fb301a098f0bb3`
- Spine pipeline 7 and schema 8 unchanged; no spine rebuild
