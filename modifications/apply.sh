#!/usr/bin/env bash
# Copy the version overlay folders (modifications/v1, v2, ...) into the repo,
# check them, or restore the original files.
# Run from anywhere; the repo root is found from this script's location.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
mods="modifications"
mode="${1:-apply}"

shopt -s nullglob

version_dirs() {
  local d
  for d in "$mods"/v*/; do
    [ -d "$d" ] && printf '%s\n' "${d%/}"
  done | sort -V
}

all_files() {
  local d
  while IFS= read -r d; do
    [ -n "$d" ] || continue
    find "$d" -type f | sort
  done < <(version_dirs)
}

rel_path() {
  local p="$1"
  p="${p#modifications/}"
  p="${p#v*/}"
  printf '%s\n' "$p"
}

unique_rels() {
  local f
  while IFS= read -r f; do
    rel_path "$f"
  done < <(all_files) | sort -u
}

final_file() {
  local rel="$1" d last=""
  while IFS= read -r d; do
    [ -n "$d" ] || continue
    if [ -f "$d/$rel" ]; then
      last="$d/$rel"
    fi
  done < <(version_dirs)
  printf '%s\n' "$last"
}

is_tracked() {
  git ls-files --error-unmatch -- "$1" >/dev/null 2>&1
}

is_applied() {
  local rel final
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    final="$(final_file "$rel")"
    cmp -s "$final" "$root/$rel" || return 1
  done < <(unique_rels)
  return 0
}

is_clean() {
  local rel
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if is_tracked "$rel"; then
      [ -f "$root/$rel" ] || return 1
      git diff --quiet HEAD -- "$rel" || return 1
    else
      [ ! -e "$root/$rel" ] || return 1
    fi
  done < <(unique_rels)
  return 0
}

if [ -z "$(version_dirs)" ]; then
  echo "No version folders in $mods/" >&2
  exit 1
fi

case "$mode" in
  apply)
    if is_applied; then
      echo "Overlays already applied."
      exit 0
    fi
    if ! is_clean; then
      echo "Some files that the overlays replace already have local changes." >&2
      echo "Restore them before applying: modifications/apply.sh revert" >&2
      exit 1
    fi
    while IFS= read -r f; do
      rel="$(rel_path "$f")"
      mkdir -p "$root/$(dirname "$rel")"
      cp "$f" "$root/$rel"
      echo "Overlaid: $rel (from $f)"
    done < <(all_files)
    ;;
  revert)
    if is_applied; then
      while IFS= read -r rel; do
        [ -n "$rel" ] || continue
        if is_tracked "$rel"; then
          git checkout HEAD -- "$rel"
        else
          rm -f "$root/$rel"
        fi
      done < <(unique_rels)
      echo "Restored original files."
    elif is_clean; then
      echo "Overlays not applied."
    else
      echo "Files outside the overlays have local changes; not touching them." >&2
      exit 1
    fi
    ;;
  status)
    while IFS= read -r rel; do
      [ -n "$rel" ] || continue
      final="$(final_file "$rel")"
      if cmp -s "$final" "$root/$rel"; then
        echo "applied     $rel"
      elif is_tracked "$rel" && [ -f "$root/$rel" ] && git diff --quiet HEAD -- "$rel"; then
        echo "not applied $rel"
      elif ! is_tracked "$rel" && [ ! -e "$root/$rel" ]; then
        echo "not applied $rel"
      else
        echo "conflict    $rel"
      fi
    done < <(unique_rels)
    ;;
  *)
    echo "Usage: $0 [apply|revert|status]" >&2
    exit 2
    ;;
esac
