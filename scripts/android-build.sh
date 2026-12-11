#!/usr/bin/env bash
# Build an arm64 APK from a clean checkout.
#
# Usage:
#   ./scripts/android-build.sh
#   POCKETLIBRARY_ANDROID_UNSIGNED=1 ./scripts/android-build.sh   # no keystore
#
# This is the one-command Android path. It:
#   1. sources scripts/android-env.sh (JDK, SDK, NDK, signing env);
#   2. checks that src-tauri/gen/android exists (run
#      `npm run tauri android init -- --ci` once if it does not);
#   3. re-applies our Android patches idempotently (scripts/android-patch.sh);
#   4. stages the spine models, ONNX Runtime and the alignment bundle
#      (scripts/stage-*-android-assets.sh);
#   5. runs `npm run tauri android build -- --apk --target aarch64 --ci`;
#   6. prints the APK path and sanity-checks version, assets, native libs and
#      extractNativeLibs.
#
# No secret is stored here: release signing comes from scripts/android-env.sh
# and the environment (POCKETLIBRARY_KEYSTORE*).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"
ANDROID_PROJECT="$REPO_ROOT/src-tauri/gen/android"

# CI has no release keystore. POCKETLIBRARY_ANDROID_UNSIGNED=1 asks for a debug
# APK instead of a signed release APK; when a keystore is present the release
# path still wins. This keeps local releases signed and lets CI verify contents.
BUILD_VARIANT="release"

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

info() {
  printf '==> %s\n' "$*"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    die "no sha256sum or shasum found"
  fi
}

sha256_stdin() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 | awk '{print $1}'
  else
    die "no sha256sum or shasum found"
  fi
}

# shellcheck source=android-env.sh
source "$HERE/android-env.sh"

if [[ "${POCKETLIBRARY_ANDROID_UNSIGNED:-0}" == "1" && -z "${POCKETLIBRARY_KEYSTORE:-}" ]]; then
  BUILD_VARIANT="debug"
  info "Release signing is not configured; building a debug APK (signing skipped)"
  info "Set POCKETLIBRARY_KEYSTORE and POCKETLIBRARY_KEYSTORE_PASS to build a signed release APK"
fi

if [[ "$BUILD_VARIANT" == "debug" ]]; then
  APK="$ANDROID_PROJECT/app/build/outputs/apk/universal/debug/app-universal-debug.apk"
  BUILD_ARGS=(--debug --apk --target aarch64 --ci)
else
  APK="$ANDROID_PROJECT/app/build/outputs/apk/universal/release/app-universal-release.apk"
  BUILD_ARGS=(--apk --target aarch64 --ci)
fi

[ -f "$ANDROID_PROJECT/app/build.gradle.kts" ] || die "Android project not found at $ANDROID_PROJECT
run \`npm run tauri android init -- --ci\` once, then re-run ./scripts/android-build.sh"

info "Re-applying Android patches (idempotent)"
"$HERE/android-patch.sh" apply

info "Staging spine models, ONNX Runtime, the alignment bundle and the dictionary"
"$HERE/stage-spine-android-assets.sh"
"$HERE/stage-align-android-assets.sh"
"$HERE/stage-dictionary-android-assets.sh"

info "Building the $BUILD_VARIANT APK (arm64)"
cd "$REPO_ROOT"
BUILD_LOG="$(mktemp "${TMPDIR:-/tmp}/pocketlibrary-android-build.XXXXXX.log")"
npm run tauri android build -- "${BUILD_ARGS[@]}" 2>&1 | tee "$BUILD_LOG"
if grep -q "Unable to strip the following libraries" "$BUILD_LOG"; then
  die "AGP could not strip native libraries (see $BUILD_LOG); check the NDK pin in build.gradle.kts"
fi
rm -f "$BUILD_LOG"

[ -f "$APK" ] || die "build finished but no APK at $APK"

# Pick the newest installed build-tools; fall back to 36.0.0.
AAPT2="${AAPT2:-$(ls -1 "$ANDROID_HOME"/build-tools/*/aapt2 2>/dev/null | sort -V | tail -1 || true)}"
[ -n "${AAPT2:-}" ] && [ -x "$AAPT2" ] || die "aapt2 not found under $ANDROID_HOME/build-tools"

EXPECTED_VERSION="$(node -p "require('$REPO_ROOT/package.json').version")"
EXPECTED_CODE="$(
  node -e 'const [maj,min,pat]=require(process.argv[1]).version.split(".").map(Number); console.log(maj*1000000+min*1000+pat)' \
    "$REPO_ROOT/package.json"
)"

BADGING="$("$AAPT2" dump badging "$APK" | sed -n '1p')"
grep -q "versionName='$EXPECTED_VERSION'" <<<"$BADGING" \
  || die "APK versionName does not match package.json ($EXPECTED_VERSION): $BADGING"
grep -q "versionCode='$EXPECTED_CODE'" <<<"$BADGING" \
  || die "APK versionCode does not match $EXPECTED_CODE: $BADGING"

CONTENTS="$(unzip -l "$APK")"
for asset in det.onnx rec.onnx keys.txt migan_pipeline_v2.onnx; do
  grep -q "assets/spine/$asset" <<<"$CONTENTS" \
    || die "APK is missing assets/spine/$asset"
done
grep -q "lib/arm64-v8a/libonnxruntime.so" <<<"$CONTENTS" \
  || die "APK is missing lib/arm64-v8a/libonnxruntime.so"
# The runtime ships once, in jniLibs. A duplicate under assets/spine/ is the
# waste removed in Phase 1; its absence is asserted, not merely not staged.
if grep -q "assets/spine/libonnxruntime.so" <<<"$CONTENTS"; then
  die "APK contains duplicate assets/spine/libonnxruntime.so; the only copy must be lib/arm64-v8a/libonnxruntime.so"
fi

# libc++_shared.so must ship AGP-stripped (--strip-unneeded via the Android
# patch applier's keepDebugSymbols fix), not the ~9.2 MB unstripped NDK copy:
# ~1,253,544 bytes raw / ~394 KB compressed for the pinned NDK 28.2 stripper.
LIBCPP_COMPRESSED="$(
  unzip -lv "$APK" | awk '$NF == "lib/arm64-v8a/libc++_shared.so" { print $3 }'
)"
[ -n "$LIBCPP_COMPRESSED" ] \
  || die "APK is missing lib/arm64-v8a/libc++_shared.so"
[ "$LIBCPP_COMPRESSED" -le 500000 ] \
  || die "lib/arm64-v8a/libc++_shared.so is $LIBCPP_COMPRESSED bytes compressed; expected ~394000 stripped, not the unstripped NDK copy"
if [ "$BUILD_VARIANT" = "release" ]; then
  STRIPPED_LIBCPP="$ANDROID_PROJECT/app/build/intermediates/stripped_native_libs/universalRelease/stripUniversalReleaseDebugSymbols/out/lib/arm64-v8a/libc++_shared.so"
  [ -f "$STRIPPED_LIBCPP" ] \
    || die "stripped libc++ intermediate not found at $STRIPPED_LIBCPP"
  [ "$(wc -c < "$STRIPPED_LIBCPP" | tr -d '[:space:]')" = "1253544" ] \
    || die "stripped libc++ intermediate is not 1253544 bytes (AGP --strip-unneeded, pinned NDK stripper): $STRIPPED_LIBCPP"
fi

# The alignment bundle is vendored, so the APK must carry exactly the staged
# bytes: presence, size (via the hash input) and SHA-256.
ALIGN_STAGED="$ANDROID_PROJECT/app/src/main/assets/align"
for asset in model.onnx.zst config.json preprocessor_config.json vocab.json; do
  grep -q "assets/align/$asset" <<<"$CONTENTS" \
    || die "APK is missing assets/align/$asset"
  [ -f "$ALIGN_STAGED/$asset" ] || die "staged assets/align/$asset is missing"
  staged_sha="$(sha256_of "$ALIGN_STAGED/$asset")"
  apk_sha="$(unzip -p "$APK" "assets/align/$asset" | sha256_stdin)"
  [ "$staged_sha" = "$apk_sha" ] \
    || die "assets/align/$asset in the APK does not match the verified staged file"
done
# The model frame is already compressed; aapt must store it, not deflate it.
ALIGN_METHOD="$(
  unzip -lv "$APK" | awk '$NF == "assets/align/model.onnx.zst" { print $2 }'
)"
[ "$ALIGN_METHOD" = "Stored" ] \
  || die "assets/align/model.onnx.zst is $ALIGN_METHOD; it must be Stored (noCompress zst)"

# The dictionary bundle is vendored the same way: the APK must carry the
# exact staged bytes.
DICTIONARY_STAGED="$ANDROID_PROJECT/app/src/main/assets/dictionary/dictionary.sqlite"
grep -q "assets/dictionary/dictionary.sqlite" <<<"$CONTENTS" \
  || die "APK is missing assets/dictionary/dictionary.sqlite"
[ -f "$DICTIONARY_STAGED" ] || die "staged assets/dictionary/dictionary.sqlite is missing"
staged_sha="$(sha256_of "$DICTIONARY_STAGED")"
apk_sha="$(unzip -p "$APK" "assets/dictionary/dictionary.sqlite" | sha256_stdin)"
[ "$staged_sha" = "$apk_sha" ] \
  || die "assets/dictionary/dictionary.sqlite in the APK does not match the verified staged file"

[ -f "$ANDROID_PROJECT/app/src/main/jniLibs/arm64-v8a/libonnxruntime.so" ] \
  || die "staged jniLibs/libonnxruntime.so is missing"

MANIFEST_XML="$("$AAPT2" dump xmltree --file AndroidManifest.xml "$APK")"
grep -q 'extractNativeLibs(0x010104ea)=true' <<<"$MANIFEST_XML" \
  || die "APK manifest does not set android:extractNativeLibs=true"

info "APK: $APK"
info "Version: $EXPECTED_VERSION ($EXPECTED_CODE); assets/spine/* (no duplicate ORT), assets/align/*, assets/dictionary/*, lib/arm64-v8a/libonnxruntime.so, stripped libc++_shared.so, extractNativeLibs=true OK"
