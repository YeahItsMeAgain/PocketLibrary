#!/usr/bin/env bash
# Verify a PocketLibrary Android release before it is published.
#
# This script never builds, signs, publishes or pushes anything. It checks the
# tree and artifacts that should exist after a release build:
#   - every version/schema claim and the docs (via scripts/check-docs.mjs);
#   - the APK at the expected path, its signature, alignment and badging;
#   - the spine pack: model manifest, pack builder (stage script),
#     spine_assets.rs pins and release.sh agree, and the APK carries no
#     spine assets (the bundle ships as a pack);
#   - the alignment pack: manifest, pack builder (stage script), Rust pins
#     and release.sh agree, the bundle sources match the manifest, and the
#     APK carries no alignment assets (the bundle ships as a pack);
#   - the dictionary pack: bundle manifest, pack builder (stage script),
#     dictionary_assets.rs pins and release.sh agree, the vendored DB
#     matches the manifest, and the APK carries no dictionary assets (the
#     DB ships as a raw-SQLite pack on the stable assets-v1 release);
#   - android:extractNativeLibs="true" and the ONNX Runtime native library;
#   - the schema migration tests;
#   - the download page links and quotes the current APK SHA.
#
# Usage:
#   ./scripts/release-check.sh
#   APK=/path/to/app.apk DOWNLOAD_PAGE=/path/to/index.html ./scripts/release-check.sh
#
# Exit status is non-zero if any required check fails.

set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

APK="${APK:-src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk}"
DOWNLOAD_PAGE="${DOWNLOAD_PAGE:-.scratch/spine-engine/apk/index.html}"
STAGE_SCRIPT="scripts/stage-spine-android-assets.sh"
MANIFEST=".scratch/spine-cover-art-prototype/v8-models/MANIFEST.json"
V8_RESULTS=".scratch/spine-cover-art-prototype/v8-app/results.json"
ALIGN_STAGE="scripts/stage-align-android-assets.sh"
ALIGN_MANIFEST=".scratch/align/MANIFEST.json"
ALIGN_RUST="src-tauri/src/align_assets"
ALIGN_RELEASE="scripts/release.sh"
SPINE_RUST="src-tauri/src/spine_assets"
SPINE_RELEASE="scripts/release.sh"
DICTIONARY_STAGE="scripts/stage-dictionary-android-assets.sh"
DICTIONARY_MANIFEST=".scratch/word-lookup/bundle/dictionary-bundle.json"
DICTIONARY_RUST="src-tauri/src/dictionary_assets.rs"
DICTIONARY_RELEASE="scripts/release.sh"

FAILURES=0
passes=0

die() {
  printf 'release-check: %s\n' "$*" >&2
  exit 2
}

ok() {
  printf 'PASS  %s\n' "$*"
  passes=$((passes + 1))
}

bad() {
  printf 'FAIL  %s\n' "$*" >&2
  FAILURES=$((FAILURES + 1))
}

section() {
  printf '\n== %s ==\n' "$*"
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

# ---------------------------------------------------------------------------
section "Version and docs"
if ! node scripts/check-docs.mjs; then
  bad "scripts/check-docs.mjs reported contradictions"
else
  ok "version, schema, model and doc metadata agree"
fi

VERSION="$(node -p "require('./package.json').version" 2>/dev/null || true)"
CODE="$(
  node -e 'const [a,b,c]=require("./package.json").version.split(".").map(Number); console.log(a*1000000+b*1000+c)' 2>/dev/null || true
)"
[ -n "$VERSION" ] || die "could not read package.json version"
[ -n "$CODE" ] || die "could not derive versionCode from package.json"

# ---------------------------------------------------------------------------
section "APK"
if [ ! -f "$APK" ]; then
  bad "APK not found at $APK"
  SHA=""
  SIZE=""
else
  SHA="$(sha256_of "$APK")"
  SIZE="$(wc -c < "$APK" | tr -d '[:space:]')"
  ok "APK exists: $APK ($SIZE bytes, sha256 $SHA)"
fi

# shellcheck source=android-env.sh
if [ -f "$HERE/android-env.sh" ]; then
  # The env file exports the SDK/NDK and signing paths; it is safe to source.
  # shellcheck disable=SC1091
  source "$HERE/android-env.sh" >/dev/null 2>&1 || true
fi

find_tool() {
  local name="$1"
  if [ -n "${ANDROID_HOME:-}" ]; then
    ls -1 "$ANDROID_HOME"/build-tools/*/"$name" 2>/dev/null | sort -V | tail -1 && return 0
  fi
  command -v "$name" 2>/dev/null && return 0
  return 1
}

AAPT2="${AAPT2:-$(find_tool aapt2 || true)}"
APKSIGNER="${APKSIGNER:-$(find_tool apksigner || true)}"
ZIPALIGN="${ZIPALIGN:-$(find_tool zipalign || true)}"

if [ -f "$APK" ]; then
  if [ -n "$APKSIGNER" ] && [ -x "$APKSIGNER" ]; then
    if "$APKSIGNER" verify --print-certs "$APK" >/tmp/pocketlibrary-apksigner.txt 2>&1; then
      if grep -q 'CN=PocketLibrary' /tmp/pocketlibrary-apksigner.txt; then
        ok "apksigner: valid signature, CN=PocketLibrary"
      else
        bad "apksigner: valid, but the signer is not CN=PocketLibrary"
      fi
    else
      bad "apksigner verify failed (see /tmp/pocketlibrary-apksigner.txt)"
    fi
  else
    bad "apksigner not found; set APKSIGNER or ANDROID_HOME"
  fi

  if [ -n "$ZIPALIGN" ] && [ -x "$ZIPALIGN" ]; then
    if "$ZIPALIGN" -c -p 4 "$APK" >/dev/null 2>&1; then
      ok "zipalign -c -p 4"
    else
      bad "zipalign -c -p 4 failed"
    fi
  else
    bad "zipalign not found; set ZIPALIGN or ANDROID_HOME"
  fi

  if [ -n "$AAPT2" ] && [ -x "$AAPT2" ]; then
    BADGING="$("$AAPT2" dump badging "$APK" 2>/dev/null | sed -n '1p')"
    if grep -q "package: name='app.pocketlibrary'" <<<"$BADGING" &&
      grep -q "versionName='$VERSION'" <<<"$BADGING" &&
      grep -q "versionCode='$CODE'" <<<"$BADGING"; then
      ok "badging: app.pocketlibrary $VERSION ($CODE)"
    else
      bad "badging does not match $VERSION ($CODE): $BADGING"
      bad "expected versionName='$VERSION' versionCode='$CODE'"
    fi

    MANIFEST_XML="$("$AAPT2" dump xmltree --file AndroidManifest.xml "$APK" 2>/dev/null)"
    if grep -q 'extractNativeLibs(0x010104ea)=true' <<<"$MANIFEST_XML"; then
      ok 'manifest: android:extractNativeLibs="true"'
    else
      bad 'manifest: android:extractNativeLibs is not true'
    fi
  else
    bad "aapt2 not found; set AAPT2 or ANDROID_HOME"
  fi
fi

# ---------------------------------------------------------------------------
section "Spine pack"
EXPECTED="$(
  node - "$STAGE_SCRIPT" "$MANIFEST" "$V8_RESULTS" "$SPINE_RUST" "$SPINE_RELEASE" <<'NODE' 2>/tmp/pocketlibrary-assets.err
const fs = require("node:fs");
const [, , stagePath, manifestPath, resultsPath, rustPath, releasePath] = process.argv;

function fail(message) {
  console.error(message);
  process.exit(1);
}
if (!fs.existsSync(manifestPath)) fail(`missing ${manifestPath}`);
if (!fs.existsSync(resultsPath)) fail(`missing ${resultsPath}`);
for (const file of [rustPath, releasePath]) {
  if (!fs.existsSync(file)) fail(`missing ${file}`);
}

const stage = fs.readFileSync(stagePath, "utf8");
const bytes = stage.match(/MANIFEST_BYTES=\(([^)]*)\)/s)?.[1].trim().split(/\s+/);
const hashes = stage.match(/MANIFEST_SHA256=\(([^)]*)\)/s)?.[1].trim().split(/\s+/);
if (!bytes || !hashes || hashes.length < 5) fail("cannot parse stage script manifest arrays");

const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
const results = JSON.parse(fs.readFileSync(resultsPath, "utf8"));
const bundled = Object.fromEntries(
  manifest.bundles["text-bundled"].files.map((file) => [file.path.split("/").pop(), file])
);
const migan = manifest.models.find((model) => model.path.endsWith("migan_pipeline_v2.onnx"));
if (!bundled["rec.onnx"] || !bundled["keys.txt"] || !migan) fail("manifest is missing rec/keys/migan");

const names = ["det.onnx", "rec.onnx", "keys.txt", "migan_pipeline_v2.onnx", "libonnxruntime.so"];
const expected = {
  "det.onnx": results.models.det_onnx_sha256,
  "rec.onnx": bundled["rec.onnx"].sha256,
  "keys.txt": bundled["keys.txt"].sha256,
  "migan_pipeline_v2.onnx": migan.sha256,
  "libonnxruntime.so": hashes[4],
};

for (let index = 0; index < names.length; index += 1) {
  const name = names[index];
  if (!expected[name]) fail(`no expected hash for ${name}`);
  // rec/keys/migan come from MANIFEST.json; det is the FP32 detector from the
  // validated v8-app pipeline (MANIFEST's text-bundled det is INT8 and is not
  // shipped). The stage script is the authority for all five.
  if (name !== "det.onnx" && name !== "libonnxruntime.so" && expected[name] !== hashes[index]) {
    fail(`${name}: MANIFEST ${expected[name]} != stage script ${hashes[index]}`);
  }
  if (expected[name] !== hashes[index]) {
    fail(`${name}: source ${expected[name]} != stage script ${hashes[index]}`);
  }
  console.log(`${name} ${hashes[index]}`);
}

// The pack pin: stage script, spine_assets.rs and release.sh must agree,
// and no APK-asset resolution may creep back into the spine resolver.
const packSha256 = stage.match(/PACK_SHA256="([0-9a-f]{64})"/)?.[1];
const packBytes = stage.match(/PACK_BYTES=([0-9]+)/)?.[1];
const bundleId = stage.match(/SPINE_BUNDLE_ID="([^"]+)"/)?.[1];
if (!packSha256 || !packBytes || !bundleId) {
  fail("cannot parse the stage script pack pin (PACK_SHA256/PACK_BYTES/SPINE_BUNDLE_ID)");
}
const packName = `${bundleId}-${packSha256.slice(0, 16)}.zst`;
const rust = fs.readdirSync(rustPath).filter((f) => f.endsWith(".rs")).map((f) => fs.readFileSync(`${rustPath}/${f}`, "utf8")).join("\n");
if (!rust.includes(packSha256)) {
  fail(`spine_assets.rs does not pin the pack sha256 ${packSha256}`);
}
if (!rust.replace(/_/g, "").includes(packBytes)) {
  fail(`spine_assets.rs does not pin the pack size ${packBytes}`);
}
if (!rust.includes(bundleId)) {
  fail(`spine_assets.rs does not use bundle id ${bundleId}`);
}
for (const name of names.slice(0, 4)) {
  if (!rust.includes(expected[name])) {
    fail(`${name}: spine_assets.rs does not pin installed sha256 ${expected[name]}`);
  }
}
for (const forbidden of ["assets/spine", "apk_asset_source", "ApkAssets"]) {
  if (rust.includes(forbidden)) {
    fail(`spine_assets.rs must not reference ${forbidden}; the spine bundle is a hosted pack`);
  }
}
const release = fs.readFileSync(releasePath, "utf8");
if (!release.includes(bundleId)) {
  fail(`release.sh does not name the spine bundle id ${bundleId}`);
}
if (!release.includes("stage-spine-android-assets.sh")) {
  fail("release.sh does not build the spine pack via the stage script");
}
if (!release.includes("assets-v1")) {
  fail("release.sh does not publish packs to the stable assets-v1 release");
}
if (!rust.includes("assets-v1")) {
  fail("spine_assets.rs pack_url must target the stable assets-v1 release");
}
console.log(`# pack ${packName} ${packBytes} ${packSha256}`);
NODE
)"

if [ -z "$EXPECTED" ]; then
  bad "could not resolve the spine pack pins (see /tmp/pocketlibrary-assets.err)"
else
  ok "model manifest and stage script agree"
  if [ -f "$APK" ]; then
    while read -r name expected_sha; do
      [ -n "$name" ] || continue
      case "$name" in \#) continue ;; esac
      if [ "$name" = "libonnxruntime.so" ]; then
        actual="$(unzip -p "$APK" "lib/arm64-v8a/$name" 2>/dev/null | sha256_stdin)"
        label="lib/arm64-v8a/$name"
        if [ "$actual" = "$expected_sha" ]; then
          ok "$label"
        else
          bad "$label hash $actual != expected $expected_sha"
        fi
      elif unzip -l "$APK" 2>/dev/null | grep -q "assets/spine/$name"; then
        bad "assets/spine/$name present in the APK; the spine models ship as a downloadable pack"
      else
        ok "no assets/spine/$name in the APK (spine models are a downloadable pack)"
      fi
    done <<<"$EXPECTED"

    # The runtime ships once, in jniLibs (byte-pinned above); a duplicate in
    # the model assets is Phase 1 waste and must stay absent.
    if unzip -l "$APK" 2>/dev/null | grep -q "assets/spine/libonnxruntime.so"; then
      bad "duplicate assets/spine/libonnxruntime.so present; the only copy is lib/arm64-v8a/libonnxruntime.so"
    else
      ok "no duplicate assets/spine/libonnxruntime.so"
    fi

    # libc++_shared.so must ship AGP-stripped (~394 KB compressed), not the
    # ~2.28 MB unstripped NDK copy. The exact raw size (1,253,544 bytes) is
    # asserted by android-build.sh against the stripped intermediate.
    LIBCPP_COMPRESSED="$(
      unzip -lv "$APK" 2>/dev/null | awk '$NF == "lib/arm64-v8a/libc++_shared.so" { print $3 }'
    )"
    if [ -n "$LIBCPP_COMPRESSED" ] && [ "$LIBCPP_COMPRESSED" -le 500000 ]; then
      ok "lib/arm64-v8a/libc++_shared.so is stripped ($LIBCPP_COMPRESSED bytes compressed)"
    else
      bad "lib/arm64-v8a/libc++_shared.so compressed size '${LIBCPP_COMPRESSED:-missing}'; expected ~394000 stripped"
    fi
  fi
fi

# ---------------------------------------------------------------------------
section "Alignment pack"
ALIGN_EXPECTED="$(
  node - "$ALIGN_STAGE" "$ALIGN_MANIFEST" "$ALIGN_RUST" "$ALIGN_RELEASE" <<'NODE' 2>/tmp/pocketlibrary-align-assets.err
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const [, , stagePath, manifestPath, rustPath, releasePath] = process.argv;

function fail(message) {
  console.error(message);
  process.exit(1);
}
for (const file of [stagePath, manifestPath, rustPath, releasePath]) {
  if (!fs.existsSync(file)) fail(`missing ${file}`);
}

const stage = fs.readFileSync(stagePath, "utf8");
const names = stage.match(/ALIGN_NAMES=\(([^)]*)\)/s)?.[1].trim().split(/\s+/);
const bytes = stage.match(/ALIGN_BYTES=\(([^)]*)\)/s)?.[1].trim().split(/\s+/);
const hashes = stage.match(/ALIGN_SHA256=\(([^)]*)\)/s)?.[1].trim().split(/\s+/);
if (!names || !bytes || !hashes || hashes.length !== names.length) {
  fail("cannot parse the stage script ALIGN_* arrays");
}
const packSha256 = stage.match(/PACK_SHA256="([0-9a-f]{64})"/)?.[1];
const packBytes = stage.match(/PACK_BYTES=([0-9]+)/)?.[1];
const bundleId = stage.match(/ALIGN_BUNDLE_ID="([^"]+)"/)?.[1];
if (!packSha256 || !packBytes || !bundleId) {
  fail("cannot parse the stage script pack pin (PACK_SHA256/PACK_BYTES/ALIGN_BUNDLE_ID)");
}
const packName = `${bundleId}-${packSha256.slice(0, 16)}.zst`;

const rust = fs.readdirSync(rustPath).filter((f) => f.endsWith(".rs")).map((f) => fs.readFileSync(`${rustPath}/${f}`, "utf8")).join("\n");
if (!rust.includes(packSha256)) {
  fail(`align_assets.rs does not pin the pack sha256 ${packSha256}`);
}
if (!rust.replace(/_/g, "").includes(packBytes)) {
  fail(`align_assets.rs does not pin the pack size ${packBytes}`);
}
if (!rust.includes(bundleId)) {
  fail(`align_assets.rs does not use bundle id ${bundleId}`);
}
// The pack is self-hosted: no third-party upstream URL and no APK-asset
// resolution may creep back into the align resolver.
for (const forbidden of ["huggingface", "assets/align", "apk_asset_source"]) {
  if (rust.toLowerCase().includes(forbidden)) {
    fail(`align_assets.rs must not reference ${forbidden}; the align bundle is a hosted pack`);
  }
}
const release = fs.readFileSync(releasePath, "utf8");
if (!release.includes(bundleId)) {
  fail(`release.sh does not name the alignment bundle id ${bundleId}`);
}
if (!release.includes("stage-align-android-assets.sh")) {
  fail("release.sh does not build the alignment pack via the stage script");
}
if (!release.includes("assets-v1")) {
  fail("release.sh does not publish packs to the stable assets-v1 release");
}
if (!rust.includes("assets-v1")) {
  fail("align_assets.rs pack_url must target the stable assets-v1 release");
}

const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
if (manifest.bundleId !== bundleId) {
  fail(`MANIFEST bundleId ${manifest.bundleId} != ${bundleId}`);
}
const byName = new Map(manifest.files.map((file) => [file.name, file]));
const bundleDir = path.join(path.dirname(manifestPath), "bundle");

for (let index = 0; index < names.length; index += 1) {
  const name = names[index];
  const file = byName.get(name);
  if (!file) fail(`MANIFEST.json has no ${name}`);
  if (String(file.assetBytes) !== bytes[index]) {
    fail(`${name}: MANIFEST assetBytes ${file.assetBytes} != stage script ${bytes[index]}`);
  }
  if (file.assetSha256 !== hashes[index]) {
    fail(`${name}: MANIFEST assetSha256 ${file.assetSha256} != stage script ${hashes[index]}`);
  }
  if (!rust.includes(file.installedSha256)) {
    fail(`${name}: align_assets.rs does not pin installed sha256 ${file.installedSha256}`);
  }
  // The pack sources themselves must still be the pinned bytes.
  const sourcePath = path.join(bundleDir, name);
  if (!fs.existsSync(sourcePath)) fail(`missing pack source ${sourcePath}`);
  const source = fs.readFileSync(sourcePath);
  if (source.length !== file.assetBytes) {
    fail(`${name}: pack source is ${source.length} bytes, expected ${file.assetBytes}`);
  }
  const sourceSha = crypto.createHash("sha256").update(source).digest("hex");
  if (sourceSha !== file.assetSha256) {
    fail(`${name}: pack source sha256 ${sourceSha} != MANIFEST ${file.assetSha256}`);
  }
}
console.log(`pack ${packName} ${packBytes} ${packSha256}`);
NODE
)"

if [ -z "$ALIGN_EXPECTED" ]; then
  bad "could not resolve the alignment pack pins (see /tmp/pocketlibrary-align-assets.err)"
else
  ok "alignment manifest, pack builder, align_assets.rs and release.sh agree ($ALIGN_EXPECTED)"
  if [ -f "$APK" ]; then
    # The alignment bundle ships as a downloadable pack, so the APK must
    # carry none of it. Absence is asserted, not merely not staged.
    if unzip -l "$APK" 2>/dev/null | grep -q "assets/align/"; then
      bad "APK contains assets/align/*; the alignment bundle ships as a downloadable pack"
    else
      ok "no assets/align/* in the APK (alignment bundle is a downloadable pack)"
    fi
  fi
fi

# ---------------------------------------------------------------------------
section "Dictionary pack"
DICTIONARY_EXPECTED="$(
  node - "$DICTIONARY_STAGE" "$DICTIONARY_MANIFEST" "$DICTIONARY_RUST" "$DICTIONARY_RELEASE" <<'NODE' 2>/tmp/pocketlibrary-dictionary-assets.err
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const [, , stagePath, manifestPath, rustPath, releasePath] = process.argv;

function fail(message) {
  console.error(message);
  process.exit(1);
}
for (const file of [stagePath, manifestPath, rustPath, releasePath]) {
  if (!fs.existsSync(file)) fail(`missing ${file}`);
}

const stage = fs.readFileSync(stagePath, "utf8");
const packSha256 = stage.match(/PACK_SHA256="([0-9a-f]{64})"/)?.[1];
const packBytes = stage.match(/PACK_BYTES="?\s*"?([0-9]+)"?/)?.[1]
  ?? stage.match(/PACK_BYTES=\$DB_BYTES/)?.[0];
const bundleId = stage.match(/DICTIONARY_BUNDLE_ID="([^"]+)"/)?.[1];
if (!packSha256 || !bundleId) {
  fail("cannot parse the stage script pack pin (PACK_SHA256/DICTIONARY_BUNDLE_ID)");
}
const packName = `${bundleId}-${packSha256.slice(0, 16)}.sqlite`;

const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
if (manifest.bundle_id !== bundleId) {
  fail(`dictionary-bundle.json bundle_id ${manifest.bundle_id} != ${bundleId}`);
}
const db = manifest.dictionary_sqlite ?? {};
if (db.sha256 !== packSha256) {
  fail(`dictionary-bundle.json sha256 ${db.sha256} != stage script PACK_SHA256 ${packSha256}`);
}
const manifestBytes = String(db.bytes);
if (!manifestBytes || manifestBytes === "undefined") {
  fail("dictionary-bundle.json has no dictionary_sqlite.bytes");
}

// The pack is the raw DB, so the Rust pins must be the manifest's values.
const rust = fs.readFileSync(rustPath, "utf8");
if (!rust.includes(packSha256)) {
  fail(`dictionary_assets.rs does not pin the pack sha256 ${packSha256}`);
}
if (!rust.replace(/_/g, "").includes(manifestBytes)) {
  fail(`dictionary_assets.rs does not pin the pack size ${manifestBytes}`);
}
if (!rust.includes(bundleId)) {
  fail(`dictionary_assets.rs does not use bundle id ${bundleId}`);
}
if (!rust.includes("assets-v1")) {
  fail("dictionary_assets.rs pack_url must target the stable assets-v1 release");
}
// The dictionary is a hosted pack now: no APK-asset resolution may creep back.
for (const forbidden of ["apk_asset_source", "assets/dictionary"]) {
  if (rust.includes(forbidden)) {
    fail(`dictionary_assets.rs must not reference ${forbidden}; the dictionary is a hosted pack`);
  }
}
const release = fs.readFileSync(releasePath, "utf8");
if (!release.includes(bundleId)) {
  fail(`release.sh does not name the dictionary bundle id ${bundleId}`);
}
if (!release.includes("stage-dictionary-android-assets.sh")) {
  fail("release.sh does not build the dictionary pack via the stage script");
}
if (!release.includes("assets-v1")) {
  fail("release.sh does not publish packs to the stable assets-v1 release");
}

// The vendored DB itself must still be the pinned bytes.
const sourcePath = path.join(path.dirname(manifestPath), db.file ?? "dictionary.sqlite");
if (!fs.existsSync(sourcePath)) fail(`missing pack source ${sourcePath}`);
const source = fs.readFileSync(sourcePath);
if (String(source.length) !== manifestBytes) {
  fail(`pack source is ${source.length} bytes, expected ${manifestBytes}`);
}
const sourceSha = crypto.createHash("sha256").update(source).digest("hex");
if (sourceSha !== db.sha256) {
  fail(`pack source sha256 ${sourceSha} != dictionary-bundle.json ${db.sha256}`);
}
console.log(`pack ${packName} ${manifestBytes} ${packSha256}`);
NODE
)"

if [ -z "$DICTIONARY_EXPECTED" ]; then
  bad "could not resolve the dictionary pack pins (see /tmp/pocketlibrary-dictionary-assets.err)"
else
  ok "dictionary bundle manifest, pack builder, dictionary_assets.rs and release.sh agree ($DICTIONARY_EXPECTED)"
  if [ -f "$APK" ]; then
    # The dictionary ships as a downloadable pack, so the APK must carry
    # none of it. Absence is asserted, not merely not staged.
    if unzip -l "$APK" 2>/dev/null | grep -q "assets/dictionary/"; then
      bad "APK contains assets/dictionary/*; the dictionary ships as a downloadable pack"
    else
      ok "no assets/dictionary/* in the APK (dictionary is a downloadable pack)"
    fi
  fi
fi

# ---------------------------------------------------------------------------
section "Schema migration"
MIGRATION_LOG="$(mktemp)"
if (cd "$ROOT/core" && cargo test -p pocketlibrary_core migrat -- --nocapture) >"$MIGRATION_LOG" 2>&1; then
  if grep -Eq 'test result: ok\. [1-9][0-9]* passed' "$MIGRATION_LOG"; then
    ok "schema migration tests passed"
  else
    bad "schema migration filter matched no passing tests (see $MIGRATION_LOG)"
  fi
else
  bad "schema migration tests failed (see $MIGRATION_LOG)"
fi

# ---------------------------------------------------------------------------
section "Download page"
if [ ! -f "$DOWNLOAD_PAGE" ]; then
  bad "download page not found at $DOWNLOAD_PAGE (set DOWNLOAD_PAGE)"
elif [ -z "$SHA" ]; then
  bad "cannot check $DOWNLOAD_PAGE without an APK"
else
  page_sha="$(grep -oE '[0-9a-f]{64}' "$DOWNLOAD_PAGE" | head -1)"
  page_size="$(grep -oE '[0-9]{1,3}(,[0-9]{3})+ bytes|[0-9]+ bytes' "$DOWNLOAD_PAGE" | head -1 | tr -cd '0-9')"
  page_link="$(grep -oE 'href="[^"]+\.apk"' "$DOWNLOAD_PAGE" | head -1 | sed -E 's/^href="//; s/"$//')"

  if [ -n "$page_sha" ] && [ "$page_sha" = "$SHA" ]; then
    ok "download page SHA-256 matches the APK"
  else
    bad "download page SHA-256 ${page_sha:-<missing>} != APK $SHA"
  fi

  if [ -n "$page_size" ] && [ "$page_size" = "$SIZE" ]; then
    ok "download page size matches the APK"
  else
    bad "download page size ${page_size:-<missing>} != APK $SIZE"
  fi

  if grep -q "$VERSION" "$DOWNLOAD_PAGE" && grep -q "versionCode[^0-9]*$CODE" "$DOWNLOAD_PAGE"; then
    ok "download page names $VERSION (versionCode $CODE)"
  else
    bad "download page does not name $VERSION (versionCode $CODE)"
  fi

  if [ -n "$page_link" ]; then
    case "$page_link" in
      http://* | https://*) page_file="" ;;
      *) page_file="$(cd "$(dirname "$DOWNLOAD_PAGE")" && pwd)/$page_link" ;;
    esac
    if [ -n "$page_file" ] && [ -f "$page_file" ]; then
      if [ "$(sha256_of "$page_file")" = "$SHA" ]; then
        ok "download page links an APK with the current SHA-256 ($page_link)"
      else
        bad "download page links $page_link, whose SHA-256 is not the current APK"
      fi
    else
      bad "download page link $page_link does not resolve to a file"
    fi
  else
    bad "download page has no .apk link"
  fi
fi

# ---------------------------------------------------------------------------
printf '\n%d passed, %d failure(s)\n' "$passes" "$FAILURES"
if [ "$FAILURES" -gt 0 ]; then
  printf 'Release check failed. Nothing was published or pushed.\n' >&2
  exit 1
fi
printf 'Release check passed. Nothing was published or pushed.\n'
