#!/usr/bin/env bash
# Build the hosted alignment pack from the vendored bundle sources.
#
# The alignment bundle no longer ships in the APK. It is published as one
# content-addressed pack on the GitHub release that introduces these pins
# (scripts/release.sh) and downloaded on first use (src-tauri/src/
# align_assets.rs). This script is the pack builder:
#
#   1. verify every source file in .scratch/align/bundle/ against the
#      manifest pins below (sizes and SHA-256 of the payload bytes);
#   2. concatenate them in manifest order and compress one zstd frame over
#      the concatenation (`zstd -19 --single-thread`; the multithreaded
#      encoder is not byte-stable, so the pin below is the single-threaded
#      form — the pack format is documented in align_assets.rs);
#   3. verify the built pack against PACK_BYTES / PACK_SHA256 and only then
#      move it to ALIGN_PACK_OUT (default:
#      .scratch/align/pack/<pack name>, a generated artifact that is never
#      committed; release.sh passes an explicit path in its temp dir).
#
# The pack name is content-addressed:
#   align-wav2vec2-base960h-int8-en-v1-<sha256[:16]>.zst
#
# The sources are committed under .scratch/align/bundle/; provenance and the
# re-vendoring steps are in .scratch/align/README.md. Override the directory
# with ALIGN_BUNDLE_DIR. No Java or Android SDK is required, and nothing is
# staged into the Android project any more.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"

BUNDLE_DIR="${ALIGN_BUNDLE_DIR:-$REPO_ROOT/.scratch/align/bundle}"

# The manifest for the exact files inside the pack, in payload order. The
# model is the vendored int8 artefact as a zstd frame; the three JSON files
# are the upstream configs, byte for byte. Sizes and hashes are pinned again
# in src-tauri/src/align_assets.rs (as payload pins) and in
# .scratch/align/MANIFEST.json; scripts/release-check.sh cross-checks all
# three copies.
ALIGN_NAMES=(model.onnx.zst config.json preprocessor_config.json vocab.json)
ALIGN_BYTES=(60950669 2094 215 358)
ALIGN_SHA256=(
  b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6
  ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5
  8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827
  4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5
)

# The built pack, pinned in align_assets.rs as PACK_BYTES / PACK_SHA256.
# Recompute only with a deliberate pin change, with exactly this command
# shape (file input, not a pipe: the frame header must match):
#   cat <files in order> > payload.bin
#   zstd -19 --single-thread -qf -c payload.bin > pack.zst
ALIGN_BUNDLE_ID="align-wav2vec2-base960h-int8-en-v1"
PACK_SHA256="2c8fab2a905306b60d4ca7d7c45d1793db4302a778e233cf42e17d436f9415b0"
PACK_BYTES=60952420
PACK_NAME="$ALIGN_BUNDLE_ID-${PACK_SHA256:0:16}.zst"
PACK_OUT="${ALIGN_PACK_OUT:-$REPO_ROOT/.scratch/align/pack/$PACK_NAME}"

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

command -v zstd >/dev/null 2>&1 \
  || die "zstd not found; the pack pin is the zstd -19 --single-thread bytes, install zstd"

for name in "${ALIGN_NAMES[@]}"; do
  [ -f "$BUNDLE_DIR/$name" ] || die "missing source file: $BUNDLE_DIR/$name"
done

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/pocketlibrary-align-pack.XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

# Verify every source file before anything is packed.
for index in "${!ALIGN_NAMES[@]}"; do
  name="${ALIGN_NAMES[$index]}"
  source_file="$BUNDLE_DIR/$name"
  got_bytes="$(size_of "$source_file")"
  got_sha="$(sha256_of "$source_file")"
  [ "$got_bytes" = "${ALIGN_BYTES[$index]}" ] \
    || die "$name size mismatch: expected ${ALIGN_BYTES[$index]}, got $got_bytes (source $source_file)"
  [ "$got_sha" = "${ALIGN_SHA256[$index]}" ] \
    || die "$name sha256 mismatch: expected ${ALIGN_SHA256[$index]}, got $got_sha (source $source_file)"
done

CONCAT="$WORK_DIR/payload.bin"
: > "$CONCAT"
for name in "${ALIGN_NAMES[@]}"; do
  cat "$BUNDLE_DIR/$name" >> "$CONCAT"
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

# Publish the verified pack only after every pin passed.
mv "$BUILT" "$PACK_OUT"

echo "Built the alignment pack:"
echo "  pack:      $PACK_NAME"
echo "  output:    ${PACK_OUT#"$REPO_ROOT"/}"
echo "  bytes:     $got_bytes"
echo "  sha256:    $got_sha"
echo
printf '  %-26s %12s  %s\n' "payload file" "bytes" "sha256"
for index in "${!ALIGN_NAMES[@]}"; do
  printf '  %-26s %12s  %s\n' "${ALIGN_NAMES[$index]}" "${ALIGN_BYTES[$index]}" "${ALIGN_SHA256[$index]}"
done
echo
echo "OK: ${#ALIGN_NAMES[@]} payload files and the pack match the manifest."
