#!/usr/bin/env bash
# Stage the vendored dictionary bundle into the generated Tauri Android project.
#
# Output (consumed by src-tauri/src/dictionary_assets.rs):
#   src-tauri/gen/android/app/src/main/assets/dictionary/dictionary.sqlite
#
# The DB is built by scripts/build-dictionary-db.py from pinned Open English
# WordNet 2025 + Simple English Wiktionary sources and committed under
# .scratch/word-lookup/bundle/ with its manifest
# (.scratch/word-lookup/bundle/dictionary-bundle.json, provenance in
# bundle/README.md). On first use the app copies it into app-private
# storage, verifying size and SHA-256. Override the directory with
# DICTIONARY_BUNDLE_DIR. No Java or Android SDK is required.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"

ANDROID_PROJECT="$REPO_ROOT/src-tauri/gen/android"
ANDROID_APP="$ANDROID_PROJECT/app"
ASSETS_ROOT="$ANDROID_APP/src/main/assets"
ASSETS_DIR="$ASSETS_ROOT/dictionary"
STAGING_DIR="$ASSETS_ROOT/.dictionary-staging.$$"

BUNDLE_DIR="${DICTIONARY_BUNDLE_DIR:-$REPO_ROOT/.scratch/word-lookup/bundle}"

# Must match dictionary-bundle.json and the pins in
# src-tauri/src/dictionary_assets.rs.
DB_NAME="dictionary.sqlite"
DB_BYTES=26046464
DB_SHA256="7c1a2c7549cde61b88d6e599fbd795f033685c965ca7d47f893f0aaf94da3700"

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

source_file="$BUNDLE_DIR/$DB_NAME"
[ -f "$source_file" ] || die "missing source file: $source_file
build it with scripts/build-dictionary-db.py"

cleanup() {
  rm -rf "$STAGING_DIR"
}
trap cleanup EXIT

rm -rf "$STAGING_DIR"
mkdir -p "$STAGING_DIR"
cp "$source_file" "$STAGING_DIR/$DB_NAME"
got_bytes="$(size_of "$STAGING_DIR/$DB_NAME")"
got_sha="$(sha256_of "$STAGING_DIR/$DB_NAME")"
[ "$got_bytes" = "$DB_BYTES" ] \
  || die "$DB_NAME size mismatch: expected $DB_BYTES, got $got_bytes (source $source_file)"
[ "$got_sha" = "$DB_SHA256" ] \
  || die "$DB_NAME sha256 mismatch: expected $DB_SHA256, got $got_sha (source $source_file)"

rm -rf "$ASSETS_DIR"
mv "$STAGING_DIR" "$ASSETS_DIR"
trap - EXIT

echo "Staged the dictionary bundle for the Tauri Android build:"
echo "  project:   $ANDROID_PROJECT"
echo "  assets:    ${ASSETS_DIR#"$REPO_ROOT"/} (APK assets/dictionary/)"
printf '  %-26s %12s  %s\n' "file" "bytes" "sha256"
printf '  %-26s %12s  %s\n' "$DB_NAME" "$DB_BYTES" "$DB_SHA256"
echo
echo "OK: dictionary asset matches the manifest."
