#!/usr/bin/env bash
#
# Keeps target/ small (RC-120-93, adapted from rDownloader's script of the same name): cargo never
# removes a build it no longer needs, and every change of features, flags or versions adds one
# beside those before it. This removes the old ones and the incremental caches, in the checkout's
# target/ and the target directories inside it (target/lanes/*, target/fuzz/build).
#
# The rule (scripts/lib/prune_target.py): cargo writes beside each build which builds it was made
# with. Of what no other build uses - the programs, the tests, the checked crates - the newest of
# each stays (`--keep N`: the newest N) with everything it was made with; the rest is old and goes.
# What a next build still needs is therefore there, and where the rule errs, two sets of features
# taken in turns say, cargo compiles again: this costs time, never correctness. Programs, packages,
# the plugins' components and the fuzz corpus are not touched.
#
# Never beside a build: it holds every build slot (scripts/lib/lock.sh) while it deletes, and it
# does not wait for one - a run that finds a slot taken says so, deletes nothing and exits 199. A
# target directory a cargo outside the slots is building in (cargo's own lock) is left alone.
#
# Usage:
#   scripts/prune-target.sh              # prune
#   scripts/prune-target.sh --dry-run    # say what would go; deletes nothing, takes no slot
#   scripts/prune-target.sh --keep 2     # the newest two of each group stay
#
# CARGO_TARGET_DIR names another target directory, as it does for cargo; RC_NO_LOCK=1 takes no slot.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
# shellcheck source=lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"

dry_run=0
keep=1
while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run) dry_run=1; shift ;;
        --keep)
            [[ "${2:-}" =~ ^[1-9][0-9]*$ ]] || { echo "--keep wants a positive whole number" >&2; exit 2; }
            keep="$2"; shift 2 ;;
        -h | --help) rc_help_from_header "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
target="${CARGO_TARGET_DIR:-$ROOT/target}"
[[ -d "$target" ]] || { echo "no target directory at $target; nothing to prune"; exit 0; }

# Every slot, held by this shell's open descriptors until it ends.
if [[ "$dry_run" -eq 0 && "${RC_NO_LOCK:-0}" != 1 ]]; then
    command -v flock > /dev/null 2>&1 \
        || { echo "!! flock is not installed; with no build running, RC_NO_LOCK=1 prunes without it" >&2; exit 1; }
    for ((slot = 1; slot <= ${RC_BUILD_SLOTS:-3}; slot++)); do
        file="$(rc_lock_slot_file "$slot")"
        [[ -e "$file" ]] || : >> "$file"
        exec {fd}< "$file"
        flock -n "$fd" \
            || { echo "!! a build holds slot $slot ($file); nothing was pruned" >&2; exit 199; }
    done
fi

directories=("$target")
for inner in "$target"/lanes/*/ "$target"/fuzz/build/; do
    [[ ! -d "$inner" ]] || directories+=("${inner%/}")
done
python3 -I "$ROOT/scripts/lib/prune_target.py" "$keep" "$dry_run" "${directories[@]}"
