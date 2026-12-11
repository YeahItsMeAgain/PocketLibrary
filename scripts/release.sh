#!/usr/bin/env bash
# Cut and publish a PocketLibrary Android release.
#
# This is the one-command release path. It enforces the pieces that are easy to
# forget by hand:
#   - the version is bumped everywhere and the release notes exist;
#   - tracked files are committed and HEAD is pushed (unless --allow-dirty);
#   - the fast gate passes;
#   - the APK is named PocketLibrary-<version>.apk, the name the updater expects;
#   - latest.json is signed with the updater key and matches the APK;
#   - the tag and GitHub release carry the APK, the manifest and the
#     alignment and spine packs (content-addressed assets that are never
#     overwritten);
#   - the public latest.json endpoint, asset URL and pack URL answer 200.
#
# Usage:
#   ./scripts/release.sh                    # gate + build + tag + publish + verify
#   ./scripts/release.sh --skip-gate        # build/publish from the current tree
#   ./scripts/release.sh --skip-build       # reuse the existing APK
#   ./scripts/release.sh --apk path/to.apk  # attach an existing canonical APK
#   ./scripts/release.sh --reupload         # repair an existing tag/release
#   ./scripts/release.sh --allow-dirty      # allow tracked changes (warns)
#   ./scripts/release.sh --dry-run          # validate and print the plan only
#
# The GitHub token comes from GH_TOKEN/GITHUB_TOKEN, or the token file at
# $POCKETLIBRARY_GH_TOKEN_FILE (default ~/.config/pocketlibrary/gh_token).
# The updater key comes from scripts/android-env.sh.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

die() {
  printf 'release: %s\n' "$*" >&2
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

SKIP_GATE=0
SKIP_BUILD=0
REUPLOAD=0
ALLOW_DIRTY=0
DRY_RUN=0
APK_ARG=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-gate) SKIP_GATE=1 ;;
    --skip-build) SKIP_BUILD=1 ;;
    --reupload) REUPLOAD=1 ;;
    --allow-dirty) ALLOW_DIRTY=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --apk)
      [[ $# -ge 2 ]] || die '--apk needs a path'
      APK_ARG="$2"
      shift
      ;;
    -h | --help)
      sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done

VERSION="$(node -p "require('./package.json').version")"
TAG="v$VERSION"
# The packs' content-addressed names are their bundle ids plus the first 16
# hex of the built pack's SHA-256 (derived after the packs are built below;
# the stage scripts verify the full pins).
ALIGN_BUNDLE_ID="align-wav2vec2-base960h-int8-en-v1"
SPINE_BUNDLE_ID="spine-v1"
NOTES="docs/release-$VERSION.md"
ASSET="PocketLibrary-$VERSION.apk"
BUILT_APK="src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk"

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "package.json version $VERSION is not x.y.z"
[[ -f "$NOTES" ]] || die "missing release notes: $NOTES"
[[ -f src-tauri/tauri.conf.json ]] || die "run from the repository root"

info "Release $VERSION ($TAG)"

# ---- credentials ---------------------------------------------------------
if [[ -z "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ]]; then
  TOKEN_FILE="${POCKETLIBRARY_GH_TOKEN_FILE:-$HOME/.config/pocketlibrary/gh_token}"
  [[ -r "$TOKEN_FILE" ]] || die "no GH_TOKEN and no token file at $TOKEN_FILE"
  GH_TOKEN="$(<"$TOKEN_FILE")"
  export GH_TOKEN
fi
if [[ $DRY_RUN -eq 0 ]]; then
  GH_PROMPT_DISABLED=1 gh auth status >/dev/null 2>&1 \
    || die "gh is not authenticated (set GH_TOKEN or log in)"
fi

# ---- tree and remote -----------------------------------------------------
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
  if [[ $ALLOW_DIRTY -eq 0 ]]; then
    die "tracked files have uncommitted changes; commit them first or pass --allow-dirty"
  fi
  info "warning: releasing with tracked changes in the tree (--allow-dirty)"
fi

info "Checking origin/master"
git fetch --quiet origin master || die "could not fetch origin/master"
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/master)" ]] \
  || die "HEAD is not origin/master; push the release commit first"

if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
  if [[ $REUPLOAD -eq 0 ]]; then
    die "tag $TAG already exists; use --reupload to repair the release"
  fi
  info "Tag $TAG exists; repairing the release (--reupload)"
fi

command -v node >/dev/null || die "node is required"
command -v gh >/dev/null || die "gh is required"

if [[ $DRY_RUN -eq 1 ]]; then
  info "Dry run: would run the gate, build $ASSET, build the $ALIGN_BUNDLE_ID and $SPINE_BUNDLE_ID packs, sign latest.json, tag $TAG, publish (never overwriting the packs) and verify"
  exit 0
fi

# ---- gate ----------------------------------------------------------------
if [[ $SKIP_GATE -eq 0 ]]; then
  info "Running the fast gate"
  npm run check
else
  info "Skipping the fast gate (--skip-gate)"
fi

# ---- build + canonical name ---------------------------------------------
TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/pocketlibrary-release.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT
STAGED_APK="$TMP_DIR/$ASSET"

if [[ -n "$APK_ARG" ]]; then
  [[ -f "$APK_ARG" ]] || die "APK not found: $APK_ARG"
  cp "$APK_ARG" "$STAGED_APK"
elif [[ $SKIP_BUILD -eq 1 ]]; then
  [[ -f "$BUILT_APK" ]] || die "no built APK at $BUILT_APK"
  cp "$BUILT_APK" "$STAGED_APK"
else
  info "Building the release APK"
  ./scripts/android-build-fast.sh
  cp "$BUILT_APK" "$STAGED_APK"
fi

info "Signed release asset: $ASSET ($(stat -c%s "$STAGED_APK") bytes)"

# ---- alignment pack --------------------------------------------------------
# Built and pin-verified by the stage script (which also verifies the source
# bundle against .scratch/align/MANIFEST.json), then named by its own hash.
info "Building the alignment pack"
ALIGN_PACK_OUT="$TMP_DIR/align-pack.zst" "$HERE/stage-align-android-assets.sh"
PACK_SHA256="$(sha256_of "$TMP_DIR/align-pack.zst")"
PACK_NAME="$ALIGN_BUNDLE_ID-${PACK_SHA256:0:16}.zst"
PACK_FILE="$TMP_DIR/$PACK_NAME"
mv "$TMP_DIR/align-pack.zst" "$PACK_FILE"
info "Alignment pack: $PACK_NAME ($(stat -c%s "$PACK_FILE") bytes, sha256 $PACK_SHA256)"

# ---- spine pack ------------------------------------------------------------
# Built and pin-verified by the stage script (which also verifies the
# prototype model sources against the manifest pins and stages the ONNX
# Runtime into jniLibs), then named by its own hash.
info "Building the spine pack"
SPINE_PACK_OUT="$TMP_DIR/spine-pack.zst" "$HERE/stage-spine-android-assets.sh"
SPINE_PACK_SHA256="$(sha256_of "$TMP_DIR/spine-pack.zst")"
SPINE_PACK_NAME="$SPINE_BUNDLE_ID-${SPINE_PACK_SHA256:0:16}.zst"
SPINE_PACK_FILE="$TMP_DIR/$SPINE_PACK_NAME"
mv "$TMP_DIR/spine-pack.zst" "$SPINE_PACK_FILE"
info "Spine pack: $SPINE_PACK_NAME ($(stat -c%s "$SPINE_PACK_FILE") bytes, sha256 $SPINE_PACK_SHA256)"

# ---- updater manifest ----------------------------------------------------
# shellcheck source=android-env.sh
source "$HERE/android-env.sh"
[[ -n "${POCKETLIBRARY_UPDATER_KEY:-}" && -r "${POCKETLIBRARY_UPDATER_KEY}" ]] \
  || die "updater key missing; see docs/updates.md"
info "Signing the updater manifest"
node scripts/make-latest.mjs --apk "$STAGED_APK" --notes-file "$NOTES" --out latest.json

# ---- tag + release -------------------------------------------------------
if ! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
  info "Tagging $TAG"
  git tag "$TAG"
  git push origin "$TAG"
fi

if gh release view "$TAG" >/dev/null 2>&1; then
  info "Release $TAG exists; replacing the APK and manifest"
  # Packs are content-addressed and immutable: never clobber one. A pack
  # already on this release under the same name and size is left untouched;
  # the same name at a different size is a hard refusal. The pack upload
  # below never passes --clobber.
  PACK_UPLOAD_NEEDED=1
  EXISTING_PACK_SIZE="$(
    gh release view "$TAG" --json assets \
      --jq ".assets[] | select(.name == \"$PACK_NAME\") | .size" | head -1
  )"
  if [[ -n "$EXISTING_PACK_SIZE" ]]; then
    [[ "$EXISTING_PACK_SIZE" == "$(stat -c%s "$PACK_FILE")" ]] \
      || die "pack $PACK_NAME already exists on $TAG at a different size; refusing to overwrite a content-addressed pack"
    info "Pack $PACK_NAME is already on $TAG; leaving the immutable asset untouched"
    PACK_UPLOAD_NEEDED=0
  fi
  SPINE_PACK_UPLOAD_NEEDED=1
  EXISTING_SPINE_PACK_SIZE="$(
    gh release view "$TAG" --json assets \
      --jq ".assets[] | select(.name == \"$SPINE_PACK_NAME\") | .size" | head -1
  )"
  if [[ -n "$EXISTING_SPINE_PACK_SIZE" ]]; then
    [[ "$EXISTING_SPINE_PACK_SIZE" == "$(stat -c%s "$SPINE_PACK_FILE")" ]] \
      || die "pack $SPINE_PACK_NAME already exists on $TAG at a different size; refusing to overwrite a content-addressed pack"
    info "Pack $SPINE_PACK_NAME is already on $TAG; leaving the immutable asset untouched"
    SPINE_PACK_UPLOAD_NEEDED=0
  fi
  gh release upload "$TAG" "$STAGED_APK" latest.json --clobber
  if [[ $PACK_UPLOAD_NEEDED -eq 1 ]]; then
    gh release upload "$TAG" "$PACK_FILE"
  fi
  if [[ $SPINE_PACK_UPLOAD_NEEDED -eq 1 ]]; then
    gh release upload "$TAG" "$SPINE_PACK_FILE"
  fi
  gh release edit "$TAG" --notes-file "$NOTES" --latest
else
  info "Creating release $TAG"
  gh release create "$TAG" "$STAGED_APK" latest.json "$PACK_FILE" "$SPINE_PACK_FILE" \
    --title "PocketLibrary $VERSION" \
    --notes-file "$NOTES" \
    --latest
fi

# ---- verify the public updater path -------------------------------------
info "Verifying the public updater endpoint"
node --input-type=module - "$VERSION" "$STAGED_APK" "$PACK_FILE" "$PACK_NAME" "$SPINE_PACK_FILE" "$SPINE_PACK_NAME" <<'NODE'
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";

const [version, apk, packFile, packName, spinePackFile, spinePackName] = process.argv.slice(2);
const manifestUrl =
  "https://github.com/YeahItsMeAgain/PocketLibrary/releases/latest/download/latest.json";
const expectedUrl = `https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/v${version}/PocketLibrary-${version}.apk`;

const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let manifest;
let lastStatus = "no response";
for (let attempt = 0; attempt < 10; attempt += 1) {
  const response = await fetch(manifestUrl, { redirect: "follow" });
  lastStatus = String(response.status);
  if (response.ok) {
    const candidate = await response.json();
    if (candidate.version === version) {
      manifest = candidate;
      break;
    }
    lastStatus = `stale manifest ${candidate.version}`;
  }
  await delay(2000);
}
if (!manifest) {
  throw new Error(`latest.json did not publish ${version}: ${lastStatus}`);
}
const size = statSync(apk).size;
const sha256 = createHash("sha256").update(readFileSync(apk)).digest("hex");

const problems = [];
if (manifest.version !== version) problems.push(`version ${manifest.version} != ${version}`);
if (manifest.size !== size) problems.push(`size ${manifest.size} != ${size}`);
if (manifest.sha256 !== sha256) problems.push(`sha256 ${manifest.sha256} != ${sha256}`);
if (manifest.url !== expectedUrl) problems.push(`url ${manifest.url} != ${expectedUrl}`);
if (!String(manifest.signature).startsWith("dW50cnVzdGVkIGNvbW1lbnQ6")) {
  problems.push("signature is not a Tauri/minisign signature");
}
if (problems.length > 0) throw new Error(problems.join("; "));

const asset = await fetch(manifest.url, { method: "HEAD", redirect: "follow" });
if (!asset.ok) throw new Error(`APK returned ${asset.status}`);

// The packs are content-addressed: each name must carry the first 16 hex
// of its built pack's own SHA-256, and its public URL must answer.
const packSummaries = [];
for (const [file, name] of [
  [packFile, packName],
  [spinePackFile, spinePackName],
]) {
  const packSha256 = createHash("sha256").update(readFileSync(file)).digest("hex");
  const packSize = statSync(file).size;
  if (!name.endsWith(`-${packSha256.slice(0, 16)}.zst`)) {
    throw new Error(`pack name ${name} does not carry its sha256 prefix`);
  }
  const packUrl = `https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/v${version}/${name}`;
  let packStatus = "no response";
  let packOk = false;
  for (let attempt = 0; attempt < 10; attempt += 1) {
    const response = await fetch(packUrl, { method: "HEAD", redirect: "follow" });
    packStatus = String(response.status);
    if (response.ok) {
      packOk = true;
      break;
    }
    await delay(2000);
  }
  if (!packOk) throw new Error(`pack ${packUrl} returned ${packStatus}`);
  packSummaries.push(`pack ${name} ${packSize} bytes sha256 ${packSha256}; pack 200`);
}
console.log(
  `latest.json ${version}; sha256 ${sha256}; asset 200; ${packSummaries.join("; ")}`,
);
NODE

RELEASE_URL="$(gh release view "$TAG" --json url --jq .url)"
info "Released $RELEASE_URL"
