#!/usr/bin/env bash
# Stage ONNX Runtime into the generated Tauri Android project and build the
# hosted spine pack.
#
# Outputs:
#   src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a/libonnxruntime.so
#     (verified from the local AAR; loaded from nativeLibraryDir — Android
#     10+ W^X rules make app-private storage an unsupported dlopen location,
#     so jniLibs is the only load path and there is no assets copy)
#   $SPINE_PACK_OUT (default: .scratch/spine-pack/<pack name>)
#     The spine bundle no longer ships in the APK. It is published as one
#     content-addressed pack on the GitHub release that introduces these pins
#     (scripts/release.sh) and downloaded on first use
#     (src-tauri/src/spine_assets.rs). This script is the pack builder:
#       1. verify the four prototype model files against the manifest pins
#          below (sizes and SHA-256);
#       2. concatenate them in manifest order and compress one zstd frame
#          over the concatenation (`zstd -19 --single-thread`; the
#          multithreaded encoder is not byte-stable, so the pin below is
#          the single-threaded form — the pack format is documented in
#          spine_assets.rs);
#       3. verify the built pack against PACK_BYTES / PACK_SHA256 and only
#          then publish it to SPINE_PACK_OUT (a generated artifact that is
#          never committed; release.sh passes an explicit path in its temp
#          dir).
#
# The pack name is content-addressed:
#   spine-v1-<sha256[:16]>.zst
#
# Model inputs remain the prototype paths named below (SPINE_MODELS_DIR /
# SPINE_MIGAN override them). No Java or Android SDK is required: the ONNX
# Runtime shared object is taken from the local AAR with `unzip`. Run
# `npm run tauri android init` first if the generated project is missing.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"

ANDROID_PROJECT="$REPO_ROOT/src-tauri/gen/android"
ANDROID_APP="$ANDROID_PROJECT/app"
ASSETS_DIR="$ANDROID_APP/src/main/assets/spine"
JNI_LIBS_DIR="$ANDROID_APP/src/main/jniLibs/arm64-v8a"
ORT_STAGING="$JNI_LIBS_DIR/.libonnxruntime.so.staging.$$"

V8_PROTOTYPE="$REPO_ROOT/.scratch/spine-cover-art-prototype"
MODELS_DIR="${SPINE_MODELS_DIR:-$V8_PROTOTYPE/v8-app/models}"
MIGAN_SRC="${SPINE_MIGAN:-$V8_PROTOTYPE/v8-models/dist/inpaint-migan/migan_pipeline_v2.onnx}"
ORT_AAR="${ORT_AAR:-$V8_PROTOTYPE/v8-android/artifacts/onnxruntime-android-1.32.0.aar}"
ORT_MEMBER="jni/arm64-v8a/libonnxruntime.so"

# These are the manifest values for the exact files the app ships. det.onnx is
# the v8-app FP32 detector (results.json); rec/keys/migan values come from
# v8-models/MANIFEST.json; the runtime hash is the arm64-v8a member of
# onnxruntime-android 1.32.0. The first four are the pack payload, in pack
# order. Sizes and hashes are pinned again in src-tauri/src/spine_assets.rs
# (SPINE_MODELS); scripts/release-check.sh cross-checks both copies against
# v8-models/MANIFEST.json / v8-app/results.json.
MANIFEST_NAMES=(det.onnx rec.onnx keys.txt migan_pipeline_v2.onnx libonnxruntime.so)
MANIFEST_BYTES=(2432880 10690752 26250 28079181 36307784)
MANIFEST_SHA256=(
  3439588c030faea393a54515f51e983d8e155b19a2e8aba7891934c1cf0de526
  897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615
  a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492
  6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b
  cdb41e8b7d0e3cb5e000c705e9904979c3b11de6e4614d2e4398e04ae8dcb1bb
)
MODEL_COUNT=4

# The built pack, pinned in spine_assets.rs as PACK_BYTES / PACK_SHA256.
# Recompute only with a deliberate pin change, with exactly this command
# shape (file input, not a pipe: the frame header must match):
#   cat det.onnx rec.onnx keys.txt migan_pipeline_v2.onnx > payload.bin
#   zstd -19 --single-thread -qf -c payload.bin > pack.zst
SPINE_BUNDLE_ID="spine-v1"
PACK_SHA256="20db4697ba29124a4f34a0032571bad7439cc1814ad2cca995dc9de87ed86611"
PACK_BYTES=36161135
PACK_NAME="$SPINE_BUNDLE_ID-${PACK_SHA256:0:16}.zst"
PACK_OUT="${SPINE_PACK_OUT:-$REPO_ROOT/.scratch/spine-pack/$PACK_NAME}"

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

require_file() {
  [ -f "$1" ] || die "missing source file: $1"
}

# The pack payload source for one manifest model name.
model_source() {
  case "$1" in
    det.onnx | rec.onnx | keys.txt) printf '%s/%s\n' "$MODELS_DIR" "$1" ;;
    migan_pipeline_v2.onnx) printf '%s\n' "$MIGAN_SRC" ;;
    *) die "no pack source for $1" ;;
  esac
}

verify_pinned() {
  local name="$1" file="$2" src="$3"
  local expected_bytes="$4" expected_sha="$5"

  [ -f "$file" ] || die "missing $name (source $src)"
  local got_bytes got_sha
  got_bytes="$(size_of "$file")"
  got_sha="$(sha256_of "$file")"

  [ "$got_bytes" = "$expected_bytes" ] || die "$name size mismatch: expected $expected_bytes, got $got_bytes (source $src)"
  [ "$got_sha" = "$expected_sha" ] || die "$name sha256 mismatch: expected $expected_sha, got $got_sha (source $src)"
}

[ -d "$ANDROID_APP/src/main" ] || die "generated Android project not found at $ANDROID_PROJECT
run \`npm run tauri android init\` first, then re-run this script"

command -v unzip >/dev/null 2>&1 || die "unzip is required to extract $ORT_MEMBER from the ONNX Runtime AAR"
command -v zstd >/dev/null 2>&1 \
  || die "zstd not found; the pack pin is the zstd -19 --single-thread bytes, install zstd"

require_file "$MODELS_DIR/det.onnx"
require_file "$MODELS_DIR/rec.onnx"
require_file "$MODELS_DIR/keys.txt"
require_file "$MIGAN_SRC"
require_file "$ORT_AAR"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/pocketlibrary-spine-pack.XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR" "$ORT_STAGING"
}
trap cleanup EXIT

mkdir -p "$JNI_LIBS_DIR"

# Verify every pack payload source before anything is packed.
for index in "${!MANIFEST_NAMES[@]}"; do
  [ "$index" -lt "$MODEL_COUNT" ] || break
  name="${MANIFEST_NAMES[$index]}"
  verify_pinned "$name" "$(model_source "$name")" "$(model_source "$name")" \
    "${MANIFEST_BYTES[$index]}" "${MANIFEST_SHA256[$index]}"
done

CONCAT="$WORK_DIR/payload.bin"
: > "$CONCAT"
for index in "${!MANIFEST_NAMES[@]}"; do
  [ "$index" -lt "$MODEL_COUNT" ] || break
  cat "$(model_source "${MANIFEST_NAMES[$index]}")" >> "$CONCAT"
done

mkdir -p "$(dirname "$PACK_OUT")"
BUILT="$WORK_DIR/$PACK_NAME"
zstd -19 --single-thread -qf -c "$CONCAT" > "$BUILT"

got_bytes="$(size_of "$BUILT")"
got_sha="$(sha256_of "$BUILT")"
[ "$got_bytes" = "$PACK_BYTES" ] \
  || die "pack size mismatch: expected $PACK_BYTES, got $got_bytes (pin is stale or the zstd encoder differs; recompute deliberately)"
[ "$got_sha" = "$PACK_SHA256" ] \
  || die "pack sha256 mismatch: expected $PACK_SHA256, got $got_sha (pin is stale or the zstd encoder differs; recompute deliberately)"

# Extract the runtime once into a temp file, verify, then move the verified
# bytes into the jniLibs load path. No copy goes into the assets directory:
# the runtime is loaded from nativeLibraryDir, so a second copy there is
# waste, and the models ship as the pack above rather than APK assets.
unzip -p "$ORT_AAR" "$ORT_MEMBER" > "$ORT_STAGING" \
  || die "could not extract $ORT_MEMBER from $ORT_AAR"
verify_pinned "libonnxruntime.so" "$ORT_STAGING" "$ORT_AAR:$ORT_MEMBER" \
  "${MANIFEST_BYTES[4]}" "${MANIFEST_SHA256[4]}"
mv -f "$ORT_STAGING" "$JNI_LIBS_DIR/libonnxruntime.so"

# Models staged into the generated project by an older build must not leak
# into the APK now that they ship as a pack.
rm -rf "$ASSETS_DIR"

# Publish the verified pack only after every pin passed.
mv "$BUILT" "$PACK_OUT"

echo "Built the spine pack and staged ONNX Runtime:"
echo "  pack:      $PACK_NAME"
echo "  output:    ${PACK_OUT#"$REPO_ROOT"/}"
echo "  bytes:     $got_bytes"
echo "  sha256:    $got_sha"
echo "  project:   $ANDROID_PROJECT"
echo "  ORT lib:   ${JNI_LIBS_DIR#"$REPO_ROOT"/} (loaded from nativeLibraryDir; no assets copy)"
echo
printf '  %-26s %12s  %s\n' "file" "bytes" "sha256"
for i in "${!MANIFEST_NAMES[@]}"; do
  name="${MANIFEST_NAMES[$i]}"
  printf '  %-26s %12s  %s\n' "$name" "${MANIFEST_BYTES[$i]}" "${MANIFEST_SHA256[$i]}"
done
echo
echo "OK: $MODEL_COUNT/$MODEL_COUNT models (pack) + ONNX Runtime match the manifest."
