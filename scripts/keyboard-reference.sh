#!/usr/bin/env bash
#
# Writes the wiki's two keyboard pages. reference/keyboard-shortcuts.md: every key of the keymap
# (crates/rc-engine/keymap/default.json) by task (scripts/lib/keyboard_reference_groups.py) and the
# keys inside dialogs (crates/rc-engine/keymap/contexts.md). reference/commands-without-a-key.md:
# how each command without a key is reached (crates/rcommander/src/app/palette/reach.json).
#
# Generated, never kept by hand. It compiles nothing - scripts/lib/keyboard_reference.py reads
# the data - so --check runs in check.sh --preflight. The wiki is the checkout beside the main
# repository (../rcommander.wiki, found from a worktree too) or RC_WIKI; without one, --check
# still holds the data together and skips the pages.
#
# The wiki is one checkout for all branches: a stale page fails --check on main, development and
# an integration branch, and is a notice on every other one (scripts/lib/generators.sh,
# rc_wiki_generator; RC_WIKI_STRICT=1|0 decides it by hand). The coordinator writes the pages
# after a merge (scripts/regen.sh).
#
# Usage:
#   scripts/keyboard-reference.sh            # rewrite the pages
#   scripts/keyboard-reference.sh --check    # exit 1 if a page is stale, 2 if the data does not fit
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/generators.sh
source "$ROOT/scripts/lib/generators.sh"
status=0
rc_wiki_generator "$ROOT" python3 -B "$ROOT/scripts/lib/keyboard_reference.py" "$ROOT" "$(rc_wiki_dir "$ROOT")" "$@" \
    || status=$?
exit "$status"
