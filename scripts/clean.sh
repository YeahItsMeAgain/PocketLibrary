#!/usr/bin/env bash
# Reclaim disk from build output without touching anything that is in use.
#
# Usage:
#   ./scripts/clean.sh                 # debug build output in the main checkout
#   ./scripts/clean.sh --dry-run       # print the plan and the total, delete nothing
#   ./scripts/clean.sh --shared        # also the shared host cargo target's debug dirs
#   ./scripts/clean.sh --worktrees     # also retire merged, clean, idle worktrees
#   ./scripts/clean.sh --tmp           # also old APK copies / cargo caches in $TMPDIR
#   ./scripts/clean.sh --all           # default + --shared + --worktrees + --tmp
#
# What it removes:
#   default      core/target/debug, spine/target/debug, src-tauri/target/debug,
#                src-tauri/target/aarch64-linux-android/debug, test-results/,
#                playwright-report/. Release profiles are never touched.
#   --shared     <target root>/core/debug and <target root>/spine/debug, the
#                cache every worktree builds into (docs/build.md section 0).
#                Skipped while a cargo process holds the build lock, so a
#                concurrent build is never removed under another agent.
#   --worktrees  build output (target/, node_modules/, dist/, test-results/,
#                Android app/build and .gradle) inside a linked worktree whose
#                branch is merged into master and whose tree is clean, then the
#                worktree itself. The branch is kept. Worktrees with a running
#                process, uncommitted/untracked changes or an unmerged branch
#                are reported and skipped.
#   --tmp        PocketLibrary-*.apk copies older than 7 days and orphaned
#                *-target/ cargo caches under $TMPDIR/opencode.
#
# Safety rules:
#   - in this checkout and the shared target only debug profiles are deleted:
#     target/release and aarch64-linux-android/release are never touched;
#   - .scratch/, docs/, .git, tracked files and every release APK are never
#     deleted. Retiring a merged worktree (--worktrees) removes its ignored
#     build output, including its own release target, because the branch is
#     already in master; the published APK lives outside the worktree;
#   - only paths inside this checkout, a linked worktree, the shared target
#     root or the temp root are deleted; anything else is refused;
#   - a directory is skipped when a process holds it open or has its cwd in it;
#   - the shared target's debug dirs are removed while holding cargo's own
#     build lock, so a build cannot start in the directory being removed;
#   - no --dry-run: everything is printed as it goes, with the bytes freed;
#   - re-running is a no-op once the output is gone (idempotent).
#
# Exit status is 0 even when everything was skipped; read the report.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DRY_RUN=0
DO_WORKTREES=0
DO_TMP=0
DO_SHARED=0
BASE_BRANCH="${POCKETLIBRARY_CLEAN_BASE:-master}"
TMP_ROOT="${POCKETLIBRARY_TMP_CLEAN:-${TMPDIR:-/tmp}/opencode}"
APK_AGE_DAYS="${POCKETLIBRARY_TMP_APK_AGE_DAYS:-7}"
IDLE_HOURS="${POCKETLIBRARY_CLEAN_IDLE_HOURS:-6}"
# Keep in sync with the default in scripts/check.sh.
SHARED_TARGET_ROOT="${POCKETLIBRARY_TARGET_DIR:-/mnt/ssd2/Projects/cargo-target}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --worktrees) DO_WORKTREES=1 ;;
    --tmp) DO_TMP=1 ;;
    --shared) DO_SHARED=1 ;;
    --all) DO_WORKTREES=1; DO_TMP=1; DO_SHARED=1 ;;
    -h | --help)
      sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) printf 'error: unknown option: %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done

TOTAL=0
SKIPPED=()
REMOVED=()

human() {
  local bytes="$1"
  if (( bytes >= 1073741824 )); then
    printf '%.1fG' "$(awk -v b="$bytes" 'BEGIN{print b/1073741824}')"
  elif (( bytes >= 1048576 )); then
    printf '%.0fM' "$(awk -v b="$bytes" 'BEGIN{print b/1048576}')"
  else
    printf '%sK' "$((bytes / 1024))"
  fi
}

bytes_of() {
  [[ -e "$1" ]] || { echo 0; return; }
  du -sb --apparent-size "$1" 2>/dev/null | cut -f1 || echo 0
}

# The only trees this script may delete from: this checkout, every linked
# worktree, the shared host target root and the temp root.
ALLOWED_ROOTS=("$ROOT" "$TMP_ROOT")
while IFS= read -r wt; do
  [[ -n "$wt" ]] && ALLOWED_ROOTS+=("$wt")
done < <(git worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p')
if [[ -n "$SHARED_TARGET_ROOT" ]] &&
  [[ "$(realpath -m "$SHARED_TARGET_ROOT")" != "$(realpath -m "$ROOT")" &&
    "$(realpath -m "$SHARED_TARGET_ROOT")" != "$(realpath -m "$ROOT")"/* ]]; then
  ALLOWED_ROOTS+=("$SHARED_TARGET_ROOT")
else
  # Inside the checkout: the default scope already covers it.
  SHARED_TARGET_ROOT=""
fi

# True when a process has its cwd at $1 or below it.
cwd_in_use() {
  local real d target
  real="$(realpath -m "$1" 2>/dev/null || printf '%s' "$1")"
  for d in /proc/[0-9]*/cwd; do
    target="$(readlink -f "$d" 2>/dev/null || true)"
    [[ -n "$target" && ( "$target" == "$real" || "$target" == "$real"/* ) ]] && return 0
  done
  return 1
}

# True when any process holds a file under $1 or has its cwd there.
path_in_use() {
  local real
  real="$(realpath -m "$1" 2>/dev/null || printf '%s' "$1")"
  cwd_in_use "$real" && return 0
  if command -v lsof >/dev/null 2>&1; then
    [[ -n "$(lsof +D "$real" 2>/dev/null | sed -n '2p')" ]] && return 0
  fi
  return 1
}

path_allowed() {
  local real root
  real="$(realpath -m "$1" 2>/dev/null || printf '%s' "$1")"
  for root in "${ALLOWED_ROOTS[@]}"; do
    root="$(realpath -m "$root")"
    [[ "$real" == "$root" || "$real" == "$root"/* ]] && return 0
  done
  return 1
}

# Only delete paths we can name and that live in an allowed tree.
remove_path() {
  local path="$1" label="${2:-$1}" bytes
  [[ -e "$path" ]] || return 0
  if ! path_allowed "$path"; then
    printf '  refuse %-58s outside the checkout, worktrees and temp root\n' "$label"
    SKIPPED+=("$label (refused: outside allowed roots)")
    return 0
  fi
  if path_in_use "$path"; then
    printf '  skip   %-58s in use by a running process\n' "$label"
    SKIPPED+=("$label (in use)")
    return 0
  fi
  bytes="$(bytes_of "$path")"
  if (( DRY_RUN )); then
    printf '  would  %-58s %s\n' "$label" "$(human "$bytes")"
  else
    rm -rf -- "$path"
    printf '  freed  %-58s %s\n' "$label" "$(human "$bytes")"
    REMOVED+=("$label $(human "$bytes")")
  fi
  TOTAL=$((TOTAL + bytes))
}

printf 'clean: %s (%s)\n' "$ROOT" "$([[ $DRY_RUN -eq 1 ]] && echo 'dry run' || echo 'reclaiming')"

# ---- default scope: debug build output in this checkout --------------------
printf '\n== debug build output\n'
for rel in \
  core/target/debug \
  spine/target/debug \
  src-tauri/target/debug \
  src-tauri/target/aarch64-linux-android/debug \
  test-results \
  playwright-report; do
  [[ -d "$rel" && ! -L "$rel" ]] && remove_path "$ROOT/$rel" "$rel"
done

# ---- shared host cargo target ----------------------------------------------
# Cargo serialises builds per profile dir with an flock on <dir>/.cargo-lock.
# Hold that lock while deleting, so a build cannot start in the directory we
# are removing, and skip when another build already holds it.
remove_shared_debug() {
  local dir="$1" label="$2" before after freed lockfd=""
  [[ -d "$dir" && ! -L "$dir" ]] || return 0
  if cwd_in_use "$dir"; then
    printf '  skip   %-58s in use by a running process\n' "$label"
    SKIPPED+=("$label (in use)")
    return 0
  fi
  if command -v flock >/dev/null 2>&1; then
    [[ -f "$dir/.cargo-lock" ]] || : >"$dir/.cargo-lock"
    exec {lockfd}>"$dir/.cargo-lock"
    if ! flock -n "$lockfd"; then
      printf '  skip   %-58s cargo is building there (lock held)\n' "$label"
      SKIPPED+=("$label (cargo lock held)")
      exec {lockfd}>&-
      return 0
    fi
  elif path_in_use "$dir"; then
    printf '  skip   %-58s in use by a running process\n' "$label"
    SKIPPED+=("$label (in use)")
    return 0
  fi

  before="$(bytes_of "$dir")"
  if (( DRY_RUN )); then
    printf '  would  %-58s %s\n' "$label" "$(human "$before")"
    TOTAL=$((TOTAL + before))
  else
    find "$dir" -mindepth 1 -maxdepth 1 \
      ! -name '.cargo-lock' ! -name '.cargo-build-lock' \
      -exec rm -rf -- {} + 2>/dev/null || true
    after="$(bytes_of "$dir")"
    freed=$((before - after))
    printf '  freed  %-58s %s\n' "$label" "$(human "$freed")"
    REMOVED+=("$label $(human "$freed")")
    TOTAL=$((TOTAL + freed))
  fi
  [[ -n "$lockfd" ]] && exec {lockfd}>&-
  return 0
}

if (( DO_SHARED )); then
  if [[ -z "$SHARED_TARGET_ROOT" ]]; then
    printf '\n== shared host cargo target: not configured outside the checkout\n'
  elif [[ ! -d "$SHARED_TARGET_ROOT" ]]; then
    printf '\n== shared host cargo target (%s): absent\n' "$SHARED_TARGET_ROOT"
  else
    printf '\n== shared host cargo target (%s)\n' "$SHARED_TARGET_ROOT"
    for crate in core spine; do
      # check.sh keys each crate dir by checkout (<crate>-<name>-<hash>);
      # also cover the legacy plain <crate> dir.
      for dir in "$SHARED_TARGET_ROOT/$crate" "$SHARED_TARGET_ROOT/$crate"-*/; do
        [[ -d "$dir" ]] || continue
        remove_shared_debug "${dir%/}/debug" "shared/$(basename "$dir")/debug"
      done
    done
  fi
fi

# ---- worktrees -------------------------------------------------------------
if (( DO_WORKTREES )); then
  printf '\n== linked worktrees (merged into %s, clean, idle)\n' "$BASE_BRANCH"
  if ! git rev-parse --verify -q "$BASE_BRANCH" >/dev/null; then
    printf '  base branch %s not found; skipping worktrees\n' "$BASE_BRANCH"
    DO_WORKTREES=0
  fi
fi

if (( DO_WORKTREES )); then
  current=""
  first=1
  while IFS= read -r line; do
    case "$line" in
      "worktree "*)
        current="${line#worktree }"
        if (( first )); then
          # The main checkout is cleaned by the default scope, never removed.
          main_worktree="$(realpath -m "$current")"
          first=0
        fi
        ;;
      "detached")
        printf '  skip   %-58s detached HEAD, not a branch\n' "$(basename "$current")"
        SKIPPED+=("$(basename "$current") (detached)")
        ;;
      "branch "*)
        branch="${line#branch refs/heads/}"
        [[ -d "$current" ]] || continue
        # Never remove the checkout this script runs from, nor the main one.
        [[ "$(realpath -m "$current")" == "$(realpath -m "$ROOT")" ]] && continue
        [[ "$(realpath -m "$current")" == "${main_worktree:-}" ]] && continue

        name="$(basename "$current")"
        if [[ -n "$(git -C "$current" status --porcelain 2>/dev/null)" ]]; then
          printf '  skip   %-58s uncommitted or untracked changes\n' "$name"
          SKIPPED+=("$name (dirty)")
          continue
        fi
        if ! git merge-base --is-ancestor "$branch" "$BASE_BRANCH" 2>/dev/null; then
          printf '  skip   %-58s %s is not merged into %s\n' "$name" "$branch" "$BASE_BRANCH"
          SKIPPED+=("$name (unmerged: $branch)")
          continue
        fi
        if path_in_use "$current"; then
          printf '  skip   %-58s in use by a running process\n' "$name"
          SKIPPED+=("$name (in use)")
          continue
        fi
        # A freshly created worktree is merged (nothing committed yet) and
        # clean, so also require that nobody touched it for IDLE_HOURS.
        if [[ -n "$(find "$current" \( -name target -o -name node_modules -o -name .git \) -prune \
              -o -type f -newermt "-${IDLE_HOURS} hours" -print -quit 2>/dev/null)" ]]; then
          printf '  skip   %-58s modified in the last %s hours\n' "$name" "$IDLE_HOURS"
          SKIPPED+=("$name (recent activity)")
          continue
        fi

        printf '  %s: %s\n' "$name" "$branch"
        for rel in \
          target core/target spine/target src-tauri/target \
          node_modules dist test-results playwright-report \
          src-tauri/gen/android/app/build src-tauri/gen/android/.gradle \
          src-tauri/gen/android/.tauri; do
          [[ -d "$current/$rel" && ! -L "$current/$rel" ]] \
            && remove_path "$current/$rel" "$name/$rel"
        done

        if (( DRY_RUN )); then
          printf '  would  remove worktree %-36s after the output above, branch %s kept\n' "$name" "$branch"
          continue
        fi
        # Whatever is left is the checkout itself (tracked .scratch, prototype);
        # removing the worktree frees it, restoring it needs a checkout.
        leftover="$(bytes_of "$current")"
        if git worktree remove "$current" 2>/dev/null; then
          TOTAL=$((TOTAL + leftover))
          printf '  removed worktree %-43s %s, branch %s kept\n' "$name" "$(human "$leftover")" "$branch"
          REMOVED+=("$name (worktree) $(human "$leftover")")
        else
          printf '  keep   %-58s ignored files remain; remove by hand or with --force\n' "$name"
          SKIPPED+=("$name (ignored files remain)")
        fi
        ;;
    esac
  done < <(git worktree list --porcelain)
fi

# ---- temp build output -----------------------------------------------------
if (( DO_TMP )); then
  printf '\n== %s (older than %s days)\n' "$TMP_ROOT" "$APK_AGE_DAYS"
  if [[ -d "$TMP_ROOT" ]]; then
    while IFS= read -r -d '' apk; do
      remove_path "$apk" "tmp/$(basename "$apk")"
    done < <(find "$TMP_ROOT" -maxdepth 1 -type f \
      \( -name 'PocketLibrary-*.apk' -o -name 'downloaded.apk' \) \
      -mtime "+$APK_AGE_DAYS" -print0 2>/dev/null)

    # Orphaned cargo target caches only; never a directory holding sources.
    while IFS= read -r -d '' dir; do
      remove_path "$dir" "tmp/$(basename "$dir")"
    done < <(find "$TMP_ROOT" -maxdepth 1 -type d -name '*-target' \
      -not -newermt '-2 days' -print0 2>/dev/null)
  else
    printf '  nothing at %s\n' "$TMP_ROOT"
  fi
fi

# ---- report ----------------------------------------------------------------
printf '\n== summary\n'
printf '  reclaimed: %s%s\n' "$(human "$TOTAL")" "$([[ $DRY_RUN -eq 1 ]] && echo ' (dry run, nothing deleted)')"
if (( ${#REMOVED[@]} > 0 )); then
  printf '  removed:   %s\n' "${#REMOVED[@]} paths"
fi
if (( ${#SKIPPED[@]} > 0 )); then
  printf '  skipped:\n'
  for s in "${SKIPPED[@]}"; do printf '    - %s\n' "$s"; done
fi
printf '  free now:  %s\n' "$(df -h "$ROOT" | awk 'NR==2{print $4}')"
