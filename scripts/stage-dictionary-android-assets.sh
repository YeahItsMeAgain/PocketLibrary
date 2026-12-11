#!/usr/bin/env bash
# Build the hosted dictionary pack from the vendored bundle DB.
#
# The dictionary no longer ships in the APK (ticket 11, superseding ADR
# 0015's bundled rule). It is published as one content-addressed pack on the
# stable `assets-v1` GitHub release (scripts/release.sh) and downloaded on
# first use (src-tauri/src/dictionary_assets.rs). This script is the pack
# builder:
#
#   1. verify the vendored bundle DB against the bundle manifest
#      (.scratch/word-lookup/bundle/dictionary-bundle.json: bytes + SHA-256)
#      and the pins below;
#   2. publish the raw SQLite — deliberately NO zstd frame: the hosted
#      asset is the DB itself, byte-identical to the file the APK used to
#      bundle, so the fetcher's verified download *is* the installed file
#      (see docs/asset-packs.md);
#   3. verify the built pack against PACK_BYTES / PACK_SHA256 and only then
#      move it to DICTIONARY_PACK_OUT (default:
#      .scratch/dictionary-pack/<pack name>, a generated artifact that is
#      never committed; release.sh passes an explicit path in its temp dir).
#
# The pack name is content-addressed:
#   dictionary-en-wordnet2025-simple-v1-<sha256[:16]>.sqlite
#
# The DB is built by scripts/build-dictionary-db.py from pinned Open English
# WordNet 2025 + Simple English Wiktionary sources and committed under
# .scratch/word-lookup/bundle/ with its manifest (provenance in
# bundle/README.md). Override the directory with DICTIONARY_BUNDLE_DIR. No
# Java or Android SDK is required, and nothing is staged into the Android
# project any more: any legacy assets/dictionary/ an older build staged is
# deleted so it cannot leak into a pack-era APK.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"

ANDROID_PROJECT="$REPO_ROOT/src-tauri/gen/android"
ASSETS_DIR="$ANDROID_PROJECT/app/src/main/assets/dictionary"

BUNDLE_DIR="${DICTIONARY_BUNDLE_DIR:-$REPO_ROOT/.scratch/word-lookup/bundle}"
MANIFEST="$BUNDLE_DIR/dictionary-bundle.json"

# Must match dictionary-bundle.json and the pins in
# src-tauri/src/dictionary_assets.rs (DB_BYTES / DB_SHA256). The pack is the
# raw DB, so the pack pin and the DB pin are the same values.
DB_NAME="dictionary.sqlite"
DB_BYTES=26046464
DB_SHA256="7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700"

DICTIONARY_BUNDLE_ID="dictionary-en-wordnet2025-simple-v1"
PACK_SHA256="7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700"
PACK_BYTES=26046464
PACK_NAME="$DICTIONARY_BUNDLE_ID-${PACK_SHA256:0:16}.sqlite"
PACK_OUT="${DICTIONARY_PACK_OUT:-$REPO_ROOT/.scratch/dictionary-pack/$PACK_NAME}"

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

source_file="$BUNDLE_DIR/$DB_NAME"
[ -f "$source_file" ] || die "missing source file: $source_file
build it with scripts/build-dictionary-db.py"
[ -f "$MANIFEST" ] || die "missing bundle manifest: $MANIFEST
build it with scripts/build-dictionary-db.py"

# The manifest is the source of truth for the vendored DB; the pins above
# must agree with it before anything is packed.
command -v node >/dev/null 2>&1 || die "node is required to verify the bundle manifest"
node - "$MANIFEST" "$DICTIONARY_BUNDLE_ID" "$DB_BYTES" "$DB_SHA256" <<'NODE' \
  || die "bundle manifest does not agree with the pack pins"
const fs = require("node:fs");
const [, , manifestPath, bundleId, bytes, sha256] = process.argv;
const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
const db = manifest.dictionary_sqlite ?? {};
if (manifest.bundle_id !== bundleId) {
  console.error(`bundle_id ${manifest.bundle_id} != ${bundleId}`);
  process.exit(1);
}
if (String(db.bytes) !== bytes || db.sha256 !== sha256 || db.file !== "dictionary.sqlite") {
  console.error(
    `dictionary_sqlite ${JSON.stringify(db)} != pinned ${bytes} bytes sha256 ${sha256}`,
  );
  process.exit(1);
}
NODE

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/pocketlibrary-dictionary-pack.XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

# Verify every source byte before anything is packed.
got_bytes="$(size_of "$source_file")"
got_sha="$(sha256_of "$source_file")"
[ "$got_bytes" = "$DB_BYTES" ] \
  || die "$DB_NAME size mismatch: expected $DB_BYTES, got $got_bytes (source $source_file)"
[ "$got_sha" = "$DB_SHA256" ] \
  || die "$DB_NAME sha256 mismatch: expected $DB_SHA256, got $got_sha (source $source_file)"

mkdir -p "$(dirname "$PACK_OUT")"
BUILT="$WORK_DIR/$PACK_NAME"
cp "$source_file" "$BUILT"

got_bytes="$(size_of "$BUILT")"
got_sha="$(sha256_of "$BUILT")"
[ "$got_bytes" = "$PACK_BYTES" ] \
  || die "pack size mismatch: expected $PACK_BYTES, got $got_bytes (pin is stale; recompute deliberately)"
[ "$got_sha" = "$PACK_SHA256" ] \
  || die "pack sha256 mismatch: expected $PACK_SHA256, got $got_sha (pin is stale; recompute deliberately)"

# A pre-pack build may have staged the DB into the generated Android
# project; it must not leak into a pack-era APK.
rm -rf "$ASSETS_DIR"

# Publish the verified pack only after every pin passed.
mv "$BUILT" "$PACK_OUT"

echo "Built the dictionary pack:"
echo "  pack:      $PACK_NAME"
echo "  output:    ${PACK_OUT#"$REPO_ROOT"/}"
echo "  bytes:     $got_bytes"
echo "  sha256:    $got_sha"
echo
printf '  %-26s %12s  %s\n' "payload file" "bytes" "sha256"
printf '  %-26s %12s  %s\n' "$DB_NAME" "$DB_BYTES" "$DB_SHA256"
echo
echo "OK: dictionary pack matches the manifest (raw SQLite, no zstd frame)."
