#!/usr/bin/env bash
# Stage the vendored alignment bundle into the generated Tauri Android project.
#
# Output (all consumed by src-tauri/src/align_assets.rs):
#   src-tauri/gen/android/app/src/main/assets/align/model.onnx.zst
#   src-tauri/gen/android/app/src/main/assets/align/config.json
#   src-tauri/gen/android/app/src/main/assets/align/preprocessor_config.json
#   src-tauri/gen/android/app/src/main/assets/align/vocab.json
#
# The model is wav2vec2-base-960h int8 ONNX, stored zstd-compressed (61 MB
# instead of 95 MB) and decompressed into app-private storage on first use. The
# .zst is marked noCompress in app/build.gradle.kts, so the APK stores it as-is
# instead of deflating it twice.
#
# The sources are committed under .scratch/align/bundle/; provenance and the
# re-vendoring steps are in .scratch/align/README.md. Override the directory
# with ALIGN_BUNDLE_DIR. No Java or Android SDK is required.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"

ANDROID_PROJECT="$REPO_ROOT/src-tauri/gen/android"
ANDROID_APP="$ANDROID_PROJECT/app"
ASSETS_ROOT="$ANDROID_APP/src/main/assets"
ASSETS_DIR="$ASSETS_ROOT/align"
STAGING_DIR="$ASSETS_ROOT/.align-staging.$$"

BUNDLE_DIR="${ALIGN_BUNDLE_DIR:-$REPO_ROOT/.scratch/align/bundle}"

# The manifest for the exact files the app ships. The model is the upstream
# int8 artefact; the three JSON files are the upstream configs. Sizes and
# hashes are pinned again in src-tauri/src/align_assets.rs, which verifies the
# decompressed model before it is ever loaded.
ALIGN_NAMES=(model.onnx.zst config.json preprocessor_config.json vocab.json)
ALIGN_BYTES=(60950669 2094 215 358)
ALIGN_SHA256=(
  b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6
  ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5
  8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827
  4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5
)

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    die "no sha256sum or shasum found; install coreutils or perl-Digest-SHA"
  fi
}

size_of() {
  wc -c < "$1" | tr -d '[:space:]'
}

[ -d "$ANDROID_APP/src/main" ] || die "generated Android project not found at $ANDROID_PROJECT
run \`npm run tauri android init\` first, then re-run this script"

for name in "${ALIGN_NAMES[@]}"; do
  [ -f "$BUNDLE_DIR/$name" ] || die "missing source file: $BUNDLE_DIR/$name"
done

cleanup() {
  rm -rf "$STAGING_DIR"
}
trap cleanup EXIT

rm -rf "$STAGING_DIR"
mkdir -p "$STAGING_DIR"

for index in "${!ALIGN_NAMES[@]}"; do
  name="${ALIGN_NAMES[$index]}"
  source_file="$BUNDLE_DIR/$name"
  cp "$source_file" "$STAGING_DIR/$name"
  got_bytes="$(size_of "$STAGING_DIR/$name")"
  got_sha="$(sha256_of "$STAGING_DIR/$name")"
  [ "$got_bytes" = "${ALIGN_BYTES[$index]}" ] \
    || die "$name size mismatch: expected ${ALIGN_BYTES[$index]}, got $got_bytes (source $source_file)"
  [ "$got_sha" = "${ALIGN_SHA256[$index]}" ] \
    || die "$name sha256 mismatch: expected ${ALIGN_SHA256[$index]}, got $got_sha (source $source_file)"
done

# Swap the verified staging directory into place only after every hash passed.
rm -rf "$ASSETS_DIR"
mv "$STAGING_DIR" "$ASSETS_DIR"
trap - EXIT

echo "Staged the alignment bundle for the Tauri Android build:"
echo "  project:   $ANDROID_PROJECT"
echo "  assets:    ${ASSETS_DIR#"$REPO_ROOT"/} (APK assets/align/, model stored, not deflated)"
echo
printf '  %-26s %12s  %s\n' "file" "bytes" "sha256"
for name in "${ALIGN_NAMES[@]}"; do
  [ -f "$ASSETS_DIR/$name" ] || die "staged file disappeared: $ASSETS_DIR/$name"
  printf '  %-26s %12s  %s\n' "$name" "$(size_of "$ASSETS_DIR/$name")" "$(sha256_of "$ASSETS_DIR/$name")"
done
echo
echo "OK: ${#ALIGN_NAMES[@]} alignment assets match the manifest."
