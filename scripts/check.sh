#!/usr/bin/env bash
# The single verification gate for PocketLibrary.
#
# Usage:
#   ./scripts/check.sh            # fast gate (what CI runs on every push/PR)
#   ./scripts/check.sh full       # fast + full Playwright suite + Android cross-check
#   ./scripts/check.sh android    # build the arm64 APK via scripts/android-build.sh
#
# Build policy: artifacts are release-only (the Android build, the APK and the
# web bundle), and host Rust builds use a per-checkout subdirectory of one
# target root outside the checkout (POCKETLIBRARY_TARGET_DIR, default
# /mnt/ssd2/Projects/cargo-target) so worktrees neither grow a private target/
# nor share build artifacts with each other. Tests still run in the dev profile on purpose: release
# tests disable debug_assert! and overflow checks, which would hide failures.
# Set POCKETLIBRARY_TEST_RELEASE=1 to opt into `cargo test --release`.
#
# Formatting is checked first, then the independent web, core and spine groups
# run in parallel. A failing stage prints its name and the tail of its log and
# fails its group; the gate exits non-zero when any group fails. Logs are kept
# in a temporary directory (or CHECK_LOG_DIR when set) for inspection.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Three groups run at once, so give each Cargo invocation a share of the cores.
# At full width the groups oversubscribe the host: one group alone peaks above
# 8 GiB, and three of them put a 6-core/24 GiB box at load 32. The share is a
# default; CARGO_BUILD_JOBS and PLAYWRIGHT_WORKERS still override it.
CORES="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
CARGO_SHARE=$((CORES / 3))
[ "$CARGO_SHARE" -lt 1 ] && CARGO_SHARE=1
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$CARGO_SHARE}"
PLAYWRIGHT_SHARE=$((CORES / 2))
[ "$PLAYWRIGHT_SHARE" -lt 1 ] && PLAYWRIGHT_SHARE=1
[ "$PLAYWRIGHT_SHARE" -gt 4 ] && PLAYWRIGHT_SHARE=4
PLAYWRIGHT_WORKERS="${PLAYWRIGHT_WORKERS:-$PLAYWRIGHT_SHARE}"

MODE="${1:-fast}"
case "$MODE" in
  fast | full | android) ;;
  -h | --help | help)
    sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    printf '\nStages, in the order the script declares them:\n'
    grep -E '^[[:space:]]*run_stage "' "$0" | grep -v 'grep -' \
      | sed 's/^[[:space:]]*run_stage "/  - /; s/".*$//'
    exit 0
    ;;
  *)
    printf 'error: unknown mode %q (expected fast, full or android)\n' "$MODE" >&2
    exit 2
    ;;
esac

LOG_DIR="${CHECK_LOG_DIR:-$(mktemp -d "${TMPDIR:-/tmp}/pocketlibrary-check.XXXXXX")}"
mkdir -p "$LOG_DIR"

# Host Rust builds (core, spine) use one target root outside the checkout, so
# a worktree does not grow a private 7-8G target/. Each crate gets its own
# subdirectory so the core and spine groups still compile in parallel, and
# each subdirectory is keyed by this checkout's path: two worktrees sharing a
# plain <root>/core let one checkout's pocketlibrary_core artifacts pass
# cargo's freshness check in the other, whose Api surface may differ (seen as
# "no method named `shelf_room`" in tests/downloads.rs). Falls back to the
# per-checkout target/ when the shared root is not writable.
TARGET_ROOT="${POCKETLIBRARY_TARGET_DIR:-/mnt/ssd2/Projects/cargo-target}"
if [[ -n "$TARGET_ROOT" ]] && mkdir -p "$TARGET_ROOT" 2>/dev/null; then
  :
else
  printf 'warning: %s is not writable; host builds use per-checkout target/\n' "$TARGET_ROOT" >&2
  TARGET_ROOT=""
fi

# Debug builds keep line tables (test backtraces still name file:line) but drop
# full DWARF, which is most of target/debug. The default lives in each crate's
# [profile.dev] so a bare `cargo test`/`cargo build` gets it too; set
# CARGO_PROFILE_DEV_DEBUG to override for one run.

CHECKOUT_KEY="$(basename "$ROOT")-$(printf '%s' "$ROOT" | cksum | cut -d' ' -f1)"

host_cargo() {
  local crate="$1"
  shift
  if [[ -n "$TARGET_ROOT" ]]; then
    CARGO_TARGET_DIR="$TARGET_ROOT/$crate-$CHECKOUT_KEY" "$@"
  else
    "$@"
  fi
}

# Opt-in: run the heavy Rust tests against the release profile. Off by default
# because release disables debug_assert! and overflow checks.
TEST_PROFILE_ARGS=()
if [[ "${POCKETLIBRARY_TEST_RELEASE:-0}" == "1" ]]; then
  TEST_PROFILE_ARGS=(--release)
fi

cleanup() {
  local status=$?
  trap - EXIT
  if [[ $status -eq 0 ]]; then
    rm -rf "$LOG_DIR"
  else
    printf '\nLogs kept in %s\n' "$LOG_DIR" >&2
  fi
  exit "$status"
}
trap cleanup EXIT

run_stage() {
  local name="$1"
  shift
  local slug
  slug="$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]' | tr ' ()' '---' | tr -cd 'a-z0-9-')"
  local log="$LOG_DIR/$slug.log"
  local started=$SECONDS

  printf '\n==> %s\n' "$name"
  if "$@" >"$log" 2>&1; then
    printf '    ok (%ss) [%s]\n' "$((SECONDS - started))" "$name"
  else
    local status=$?
    printf '\nFAIL: %s (exit %d)\n' "$name" "$status" >&2
    printf 'log: %s\n' "$log" >&2
    printf -- '--- tail of %s ---\n' "$name" >&2
    tail -n 80 "$log" >&2
    printf -- '--- end %s ---\n' "$name" >&2
    exit "$status"
  fi
}

# Playwright's config starts both the dev server and the production-preview
# server. The subset runs in parallel at half the cores (set PLAYWRIGHT_WORKERS
# to override); four workers on a box already running three Cargo builds is what
# made the reader specs time-sensitive.
PLAYWRIGHT_FAST_SPECS=(
  tests/e2e/smoke.spec.ts
  tests/e2e/search-form.spec.ts
  tests/e2e/audio-preview.spec.ts
  tests/e2e/pairing.spec.ts
  tests/e2e/playback.spec.ts
  tests/e2e/listen.spec.ts
  tests/e2e/follow.spec.ts
  tests/e2e/spine-queue.spec.ts
  tests/e2e/spine-renderer.spec.ts
  tests/e2e/spine-layout.spec.ts
  tests/e2e/spine-presentation.spec.ts
  tests/e2e/spine-studio.spec.ts
  tests/e2e/shelf-lean.spec.ts
  tests/e2e/shelf-wear.spec.ts
  tests/e2e/pdf-reader.spec.ts
  tests/e2e/reader.spec.ts
  tests/e2e/reader-listen.spec.ts
  tests/e2e/reader-csp.spec.ts
  tests/e2e/reader-layout.spec.ts
)

playwright_fast() {
  npx playwright test --workers="$PLAYWRIGHT_WORKERS" "${PLAYWRIGHT_FAST_SPECS[@]}"
}

playwright_full() {
  npx playwright test
}

android_cross_check() {
  # shellcheck source=android-env.sh
  source "$ROOT/scripts/android-env.sh"
  (
    cd "$ROOT/src-tauri"
    # Release profile: writes into the release output the APK build already
    # owns, instead of keeping a second ~5G aarch64 debug tree that ships
    # nowhere. Dependencies are still checked (rmeta), not rebuilt as rlibs.
    cargo check --release --target aarch64-linux-android -p pocketlibrary
  )
}

web_group() {
  run_stage "TypeScript" npx tsc --noEmit
  run_stage "Unit" node --test tests/unit/*.test.ts
  run_stage "Docs" node scripts/check-docs.mjs
  run_stage "Contract" node scripts/check-contract.mjs
  run_stage "Structure" node scripts/check-structure.mjs
  run_stage "Guards" node scripts/check-guards.mjs
  run_stage "Web build" npm run build
  run_stage "Playwright (fast)" playwright_fast
  run_stage "Android patch check" "$ROOT/scripts/android-patch.sh" check
}

core_group() {
  run_stage "Rust clippy (core)" \
    host_cargo core cargo clippy --manifest-path core/Cargo.toml --all-targets -- -D warnings
  run_stage "Rust test (core)" \
    host_cargo core cargo test --manifest-path core/Cargo.toml "${TEST_PROFILE_ARGS[@]}"
}

spine_group() {
  run_stage "Rust clippy (spine)" \
    host_cargo spine cargo clippy --manifest-path spine/Cargo.toml --all-targets -- -D warnings
  run_stage "Rust test (spine)" \
    host_cargo spine cargo test --manifest-path spine/Cargo.toml "${TEST_PROFILE_ARGS[@]}"
}

if [[ "$MODE" == "android" ]]; then
  run_stage "android build" "$ROOT/scripts/android-build.sh"
  printf '\ncheck: android build passed\n'
  exit 0
fi

printf 'PocketLibrary check (%s)\n' "$MODE"

# Cheap, fast-failing checks first, before any compilation.
run_stage "Rust fmt (core)" cargo fmt --manifest-path core/Cargo.toml --check
run_stage "Rust fmt (spine)" cargo fmt --manifest-path spine/Cargo.toml --check
run_stage "Rust fmt (src-tauri)" cargo fmt --manifest-path src-tauri/Cargo.toml --check

web_group & WEB_PID=$!
core_group & CORE_PID=$!
spine_group & SPINE_PID=$!

failed=0
for pid in "$WEB_PID" "$CORE_PID" "$SPINE_PID"; do
  set +e
  wait "$pid"
  status=$?
  set -e
  if [[ $status -ne 0 ]]; then
    failed=1
  fi
done

if [[ $failed -ne 0 ]]; then
  printf '\ncheck: %s gate failed (see FAIL stages above)\n' "$MODE" >&2
  exit 1
fi

if [[ "$MODE" == "full" ]]; then
  run_stage "Playwright (full)" playwright_full
  run_stage "Android cross-check" android_cross_check
fi

printf '\ncheck: %s gate passed\n' "$MODE"
