#!/usr/bin/env python3
"""Re-apply PocketLibrary's Android customisations to src-tauri/gen/android.

`tauri android init` regenerates the Tauri Android template. On a project that
already has src-tauri/gen/android, Tauri leaves existing files alone, but a
deleted/regenerated tree (or a Tauri template upgrade) loses every edit below.
This script makes the tree match the tracked expectations idempotently.

Usage:
    python3 scripts/android-patches/apply.py apply   # write changes
    python3 scripts/android-patches/apply.py check   # exit 1 if drift remains

Only generated Android files are touched; no product Rust/TypeScript code.
"""

from __future__ import annotations

import filecmp
import re
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
APP = REPO_ROOT / "src-tauri" / "gen" / "android" / "app"
OVERLAY = HERE / "overlay"

BUILD_GRADLE = APP / "build.gradle.kts"
MANIFEST = APP / "src/main/AndroidManifest.xml"
FILE_PATHS = APP / "src/main/res/xml/file_paths.xml"
COLORS = APP / "src/main/res/values/colors.xml"

SIGNING_PRELUDE = """
// Release signing is driven by the environment so no secret ever lives in the
// repo. `scripts/android-env.sh` exports these when the keystore and pass file
// exist. Fail loudly on a release build rather than producing an unsigned APK.
val releaseKeystorePath = System.getenv("POCKETLIBRARY_KEYSTORE")
val releaseKeystorePassword = System.getenv("POCKETLIBRARY_KEYSTORE_PASS")
val releaseKeyAlias = System.getenv("POCKETLIBRARY_KEY_ALIAS") ?: "pocketlibrary"

val missingReleaseSigning = buildList {
    if (releaseKeystorePath.isNullOrBlank()) add("POCKETLIBRARY_KEYSTORE")
    if (releaseKeystorePassword.isNullOrBlank()) add("POCKETLIBRARY_KEYSTORE_PASS")
}
val releaseSigningReady = missingReleaseSigning.isEmpty()
val buildingRelease = gradle.startParameter.taskNames.any { it.contains("release", ignoreCase = true) }
if (buildingRelease && !releaseSigningReady) {
    throw GradleException(
        "Release signing is not configured: missing ${missingReleaseSigning.joinToString(", ")}. " +
            "Run `source scripts/android-env.sh` first, or export the variables manually."
    )
}
"""

SIGNING_CONFIGS = """    signingConfigs {
        if (releaseSigningReady) {
            create("release") {
                storeFile = file(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword!!
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeystorePassword!!
            }
        }
    }
"""

PACKAGING = """    packaging {
        jniLibs {
            // The spine engine dlopen()s libonnxruntime.so from
            // ApplicationInfo.nativeLibraryDir. With the modern AGP default
            // (useLegacyPackaging = false) native libs stay compressed inside
            // the APK and are mapped directly, so that directory has no
            // libonnxruntime.so. Force extraction on install instead.
            useLegacyPackaging = true
            // Keep debug symbols for the pinned ONNX Runtime only: the
            // release check hashes the APK entry byte-identical to the AAR
            // pin, and AGP-stripping it would change those bytes for zero
            // compressed gain. Everything else is stripped by AGP (the Rust
            // library is already cargo-stripped; libc++_shared.so is not),
            // which is why the template's mis-scoped block below is deleted.
            keepDebugSymbols.add("**/libonnxruntime.so")
        }
    }
"""

# The upstream Tauri template puts this block inside getByName("debug"), but
# ApplicationBuildType has no `packaging` property in AGP 9.x, so Kotlin
# resolves it against the outer android {} extension and the globs go global:
# AGP then copies every release .so verbatim, libc++_shared.so included
# (tauri#15884). Deleting it lets AGP's strip task run --strip-unneeded.
MISSCOPED_KEEP_DEBUG_SYMBOLS = """            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
"""

# AGP finds its strip tool via ndkPath/ndkVersion (or its default NDK),
# never via NDK_HOME (tauri#16173). Pin both from NDK_HOME when it is set
# and readable so llvm-strip is found; a no-op for Android Studio sync.
# `File`/`Properties` are unqualified on purpose: in a Gradle Kotlin script
# `java` is the Project extension, shadowing the java.* packages. File is a
# Gradle default import and Properties comes from the template's own import.
NDK_PRELUDE = """
// Pin the NDK from NDK_HOME (see apply.py) so AGP finds llvm-strip.
val pocketLibraryNdkHome = System.getenv("NDK_HOME")
val pocketLibraryNdkRevision = pocketLibraryNdkHome?.let { home ->
    val sourceProperties = File(home, "source.properties")
    if (sourceProperties.isFile) {
        val properties = Properties()
        sourceProperties.inputStream().use { properties.load(it) }
        properties.getProperty("Pkg.Revision")?.trim()?.takeIf { it.isNotEmpty() }
    } else {
        null
    }
}
"""

NDK_ANDROID = """    if (pocketLibraryNdkHome != null && pocketLibraryNdkRevision != null) {
        ndkPath = pocketLibraryNdkHome
        ndkVersion = pocketLibraryNdkRevision
    }
"""

ANDROID_RESOURCES = """    androidResources {
        // Retained from when the alignment bundle shipped in the APK as a
        // zstd frame. Both bundles are downloadable packs now (ADR 0016),
        // so no model asset is stored here; the entry is kept unchanged so
        // the generated Gradle does not churn.
        noCompress.add("zst")
    }
"""

INSTALL_PERMISSION = """    <!-- In-app updates: the user still confirms every install in the system UI. -->
    <uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />
"""

# Playback runs in a MediaSessionService (ADR 0008). All three are normal
# permissions, so no runtime prompt: the media notification itself is exempt
# from POST_NOTIFICATIONS.
AUDIO_PERMISSIONS = """    <!-- Audio playback with the screen off (ADR 0008). -->
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK" />
    <uses-permission android:name="android.permission.WAKE_LOCK" />
"""

AUDIO_SERVICE = """        <!-- The Media3 session service keeps playback alive with the screen off. -->
        <service
            android:name="app.pocketlibrary.AudioService"
            android:exported="true"
            android:foregroundServiceType="mediaPlayback">
            <intent-filter>
                <action android:name="androidx.media3.session.MediaSessionService" />
            </intent-filter>
        </service>
"""

# A torrent download can run for hours with the screen off (ADR 0010). Each
# permission is checked by its full `android:name` so a sibling's name that
# starts the same way (MEDIA_PLAYBACK, DATA_SYNC) cannot stand in for it.
DOWNLOAD_PERMISSIONS = [
    (
        'android:name="android.permission.FOREGROUND_SERVICE"',
        '    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />\n',
    ),
    (
        'android:name="android.permission.FOREGROUND_SERVICE_DATA_SYNC"',
        '    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_DATA_SYNC" />\n',
    ),
    (
        'android:name="android.permission.POST_NOTIFICATIONS"',
        '    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />\n',
    ),
    (
        'android:name="android.permission.WAKE_LOCK"',
        '    <uses-permission android:name="android.permission.WAKE_LOCK" />\n',
    ),
]

DOWNLOAD_SERVICE = """        <!-- The dataSync service keeps a torrent alive with the screen off. -->
        <service
            android:name="app.pocketlibrary.DownloadService"
            android:exported="false"
            android:stopWithTask="false"
            android:foregroundServiceType="dataSync" />
"""

# Alignment is minutes of inference, not a transfer (ADR 0012). `specialUse` is
# the only honest type: dataSync would pretend it is a download and inherit the
# six-hour daily cap, and mediaProcessing is for producing media files.
ALIGN_PERMISSION = (
    'android:name="android.permission.FOREGROUND_SERVICE_SPECIAL_USE"',
    '    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_SPECIAL_USE" />\n',
)

ALIGN_SERVICE = """        <!-- Alignment is computation, not a transfer or playback (ADR 0012). -->
        <service
            android:name="app.pocketlibrary.AlignService"
            android:exported="false"
            android:stopWithTask="false"
            android:foregroundServiceType="specialUse">
            <property
                android:name="android.app.PROPERTY_SPECIAL_USE_FOREGROUND_SERVICE"
                android:value="On-device narration alignment is minutes of continuous inference that must finish with the screen off; it is not a download, playback, media export or sensor use." />
        </service>
"""

# The audited use of `specialUse`; kept identical to the manifest text above so
# the check cannot pass with a service that has lost its justification.
SPECIAL_USE_PROPERTY = "android.app.PROPERTY_SPECIAL_USE_FOREGROUND_SERVICE"

# Model-pack downloads keep the screen-off foreground service the download
# service already declared: FOREGROUND_SERVICE, FOREGROUND_SERVICE_DATA_SYNC,
# POST_NOTIFICATIONS and WAKE_LOCK (all checked above by full name), so the
# pack service needs no new service permission, only the network-state one
# its ConnectivityManager callback requires. ACCESS_NETWORK_STATE is a
# normal permission: no runtime prompt, and registration without it would
# throw SecurityException on the callback path.
PACK_PERMISSION = (
    'android:name="android.permission.ACCESS_NETWORK_STATE"',
    '    <uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />\n',
)

PACK_SERVICE = """        <!-- Model-pack downloads are transfers (the download-service shape). -->
        <service
            android:name="app.pocketlibrary.PackService"
            android:exported="false"
            android:stopWithTask="false"
            android:foregroundServiceType="dataSync" />
"""

MEDIA3_DEPENDENCIES = """    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
"""

PORTRAIT_ACTIVITY = """            android:screenOrientation="portrait"
"""

FILE_PROVIDER = """        <provider
          android:name="androidx.core.content.FileProvider"
          android:authorities="${applicationId}.fileprovider"
          android:exported="false"
          android:grantUriPermissions="true">
          <meta-data
            android:name="android.support.FILE_PROVIDER_PATHS"
            android:resource="@xml/file_paths" />
        </provider>
"""

UPDATES_CACHE_PATH = """  <!-- Verified update APKs downloaded by the Rust updater. -->
  <cache-path name="updates" path="updates/" />
"""

AUBERGINE_COLOR = '    <color name="pocketlibrary_aubergine">#FF150E16</color>\n'

changes: list[str] = []
dry_run = False


def fail_if_missing(path: Path) -> None:
    if not path.is_file():
        sys.exit(
            f"error: {path} is missing.\n"
            "Run `npm run tauri android init -- --ci` first, then re-run this script."
        )


def record(kind: str, path: Path, detail: str) -> None:
    changes.append(f"{kind}: {path.relative_to(REPO_ROOT)} ({detail})")


def write_text(path: Path, text: str, detail: str) -> None:
    if path.read_text() == text:
        return
    record("patched", path, detail)
    if not dry_run:
        path.write_text(text)


def insert_before(text: str, anchor: str, snippet: str) -> str:
    if anchor not in text:
        sys.exit(f"error: patch anchor not found: {anchor!r}")
    return text.replace(anchor, snippet + anchor, 1)


def patch_build_gradle() -> None:
    fail_if_missing(BUILD_GRADLE)
    original = BUILD_GRADLE.read_text()
    text = original

    text = re.sub(r"(?m)^(\s*)compileSdk\s*=\s*\d+", r"\1compileSdk = 36", text)
    text = re.sub(r"(?m)^(\s*)targetSdk\s*=\s*\d+", r"\1targetSdk = 36", text)
    if "SDK 37 is not yet offered" not in text:
        text = text.replace(
            "    compileSdk = 36",
            "    // SDK 37 is not yet offered by this machine's sdkmanager; 36 is supported by AGP 9.x.\n"
            "    compileSdk = 36",
            1,
        )

    if "POCKETLIBRARY_KEYSTORE" not in text:
        text = insert_before(text, "\nandroid {", SIGNING_PRELUDE)

    if "pocketLibraryNdkRevision" not in text:
        text = insert_before(text, "\nandroid {", NDK_PRELUDE)

    if "ndkPath =" not in text:
        anchor = "    compileSdk = 36\n"
        if anchor not in text:
            sys.exit(f"error: patch anchor not found: {anchor!r}")
        text = text.replace(anchor, NDK_ANDROID + anchor, 1)

    if MISSCOPED_KEEP_DEBUG_SYMBOLS in text:
        text = text.replace(MISSCOPED_KEEP_DEBUG_SYMBOLS, "", 1)

    if "signingConfigs {" not in text:
        text = insert_before(text, "    buildTypes {", SIGNING_CONFIGS)

    release_anchor = '        getByName("release") {\n'
    if 'signingConfig = signingConfigs.getByName("release")' not in text:
        text = text.replace(
            release_anchor,
            release_anchor
            + "            if (releaseSigningReady) {\n"
            + '                signingConfig = signingConfigs.getByName("release")\n'
            + "            }\n",
            1,
        )

    if "useLegacyPackaging" not in text:
        text = insert_before(text, "    compileOptions {", PACKAGING)

    # Trees patched before the ORT exemption existed already have the
    # packaging block; splice the keep line into it instead of duplicating.
    if 'keepDebugSymbols.add("**/libonnxruntime.so")' not in text:
        anchor = "            useLegacyPackaging = true\n"
        if anchor not in text:
            sys.exit(f"error: patch anchor not found: {anchor!r}")
        text = text.replace(
            anchor,
            anchor + '            keepDebugSymbols.add("**/libonnxruntime.so")\n',
            1,
        )

    if 'noCompress.add("zst")' not in text:
        text = insert_before(text, "    compileOptions {", ANDROID_RESOURCES)

    if "androidx.media3:media3-exoplayer" not in text:
        text = insert_before(
            text,
            '    testImplementation("junit:junit:4.13.2")',
            MEDIA3_DEPENDENCIES,
        )

    write_text(
        BUILD_GRADLE,
        text,
        "compileSdk/targetSdk 36, env release signing, NDK pin from NDK_HOME, "
        "useLegacyPackaging + ORT-only keepDebugSymbols (mis-scoped debug "
        "block deleted so AGP strips libc++), noCompress zst, Media3",
    )


def patch_manifest() -> None:
    fail_if_missing(MANIFEST)
    text = MANIFEST.read_text()

    if "REQUEST_INSTALL_PACKAGES" not in text:
        text = text.replace(
            '    <uses-permission android:name="android.permission.INTERNET" />\n',
            '    <uses-permission android:name="android.permission.INTERNET" />\n'
            + INSTALL_PERMISSION,
            1,
        )

    if "FOREGROUND_SERVICE_MEDIA_PLAYBACK" not in text:
        text = text.replace(
            '    <uses-permission android:name="android.permission.INTERNET" />\n',
            '    <uses-permission android:name="android.permission.INTERNET" />\n'
            + AUDIO_PERMISSIONS,
            1,
        )

    for marker, permission in DOWNLOAD_PERMISSIONS:
        if marker in text:
            continue
        text = text.replace(
            '    <uses-permission android:name="android.permission.INTERNET" />\n',
            '    <uses-permission android:name="android.permission.INTERNET" />\n'
            + permission,
            1,
        )

    align_marker, align_permission = ALIGN_PERMISSION
    if align_marker not in text:
        text = text.replace(
            '    <uses-permission android:name="android.permission.INTERNET" />\n',
            '    <uses-permission android:name="android.permission.INTERNET" />\n'
            + align_permission,
            1,
        )

    pack_marker, pack_permission = PACK_PERMISSION
    if pack_marker not in text:
        text = text.replace(
            '    <uses-permission android:name="android.permission.INTERNET" />\n',
            '    <uses-permission android:name="android.permission.INTERNET" />\n'
            + pack_permission,
            1,
        )

    if 'android:screenOrientation="portrait"' not in text:
        anchor = "        <activity\n"
        if anchor not in text:
            sys.exit(f"error: patch anchor not found: {anchor!r}")
        text = text.replace(anchor, anchor + PORTRAIT_ACTIVITY, 1)

    if "androidx.core.content.FileProvider" not in text:
        text = insert_before(text, "    </application>", FILE_PROVIDER)

    if "app.pocketlibrary.AudioService" not in text:
        text = insert_before(text, "    </application>", AUDIO_SERVICE)

    if "app.pocketlibrary.DownloadService" not in text:
        text = insert_before(text, "    </application>", DOWNLOAD_SERVICE)

    if (
        "app.pocketlibrary.AlignService" not in text
        or SPECIAL_USE_PROPERTY not in text
    ):
        if "app.pocketlibrary.AlignService" in text:
            # The service is there but its `specialUse` justification is not:
            # Android 14 requires the property, so restore the whole block.
            text = re.sub(
                r"        <!-- Alignment is computation.*?</service>\n",
                ALIGN_SERVICE,
                text,
                count=1,
                flags=re.S,
            )
        elif DOWNLOAD_SERVICE in text:
            text = text.replace(DOWNLOAD_SERVICE, DOWNLOAD_SERVICE + ALIGN_SERVICE, 1)
        else:
            text = insert_before(text, "    </application>", ALIGN_SERVICE)
        if "app.pocketlibrary.AlignService" not in text or SPECIAL_USE_PROPERTY not in text:
            sys.exit(
                "error: the alignment service could not be repaired in AndroidManifest.xml"
            )

    if "app.pocketlibrary.PackService" not in text:
        if ALIGN_SERVICE in text:
            text = text.replace(ALIGN_SERVICE, ALIGN_SERVICE + PACK_SERVICE, 1)
        elif DOWNLOAD_SERVICE in text:
            text = text.replace(DOWNLOAD_SERVICE, DOWNLOAD_SERVICE + PACK_SERVICE, 1)
        else:
            text = insert_before(text, "    </application>", PACK_SERVICE)

    write_text(
        MANIFEST,
        text,
        "install permission, network state, FileProvider, playback, download, "
        "alignment and pack services, portrait-only activity",
    )


def patch_file_paths() -> None:
    fail_if_missing(FILE_PATHS)
    text = FILE_PATHS.read_text()
    if 'name="updates"' not in text:
        text = insert_before(text, "</paths>", UPDATES_CACHE_PATH)
    write_text(FILE_PATHS, text, "updates cache path for FileProvider")


def patch_colors() -> None:
    fail_if_missing(COLORS)
    text = COLORS.read_text()
    if "pocketlibrary_aubergine" not in text:
        text = insert_before(text, "</resources>", AUBERGINE_COLOR)
    write_text(COLORS, text, "aubergine window background color")


def overlay_files() -> None:
    if not OVERLAY.is_dir():
        sys.exit(f"error: overlay directory missing: {OVERLAY}")
    for source in sorted(p for p in OVERLAY.rglob("*") if p.is_file()):
        target = APP / source.relative_to(OVERLAY)
        if target.is_file() and filecmp.cmp(source, target, shallow=False):
            continue
        record("overlaid", target, "app-specific resource restored")
        if dry_run:
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)


def main() -> int:
    global dry_run
    mode = sys.argv[1] if len(sys.argv) > 1 else "apply"
    if mode not in {"apply", "check"}:
        sys.exit(f"usage: {Path(__file__).name} [apply|check]")

    if not APP.is_dir():
        sys.exit(
            f"error: Android project not found at {APP.parent}.\n"
            "Run `npm run tauri android init -- --ci` first, then re-run this script."
        )

    dry_run = mode == "check"
    patch_build_gradle()
    patch_manifest()
    patch_file_paths()
    patch_colors()
    overlay_files()

    if not changes:
        print("Android patches already applied; no changes.")
        return 0

    for line in changes:
        print(line)
    if mode == "check":
        print(f"\n{len(changes)} Android patch(es) missing; run ./scripts/android-build.sh.")
        return 1
    print(f"\nApplied {len(changes)} Android patch(es).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
