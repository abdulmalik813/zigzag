#!/usr/bin/env bash
# Apply the version overlay folders, run cargo build with the arguments given,
# then restore the original files.
# Example: modifications/build.sh --locked --profile trial --features gui --bin zigzag-studio
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
"$root/modifications/apply.sh" apply

restore() {
  "$root/modifications/apply.sh" revert >/dev/null 2>&1 || true
}
trap restore EXIT INT TERM

cd "$root"
status=0
cargo build "$@" || status=$?
exit "$status"
