#!/usr/bin/env bash
#
# scripts/lib/common.sh and the two Python modules the generators and the export guards share
# (RC-120-38): rc_help_from_header on a made-up script and through scripts that use it, no script
# left with a --help of its own; rc_tmp_dir and rc_log_dir with and without their variable, no
# script left writing /tmp/claude-<uid> itself; rc_git_common_dir, rc_main_checkout and
# rc_wiki_dir from a main checkout, a linked worktree and a directory outside git; page_io's
# write_or_check (written, current, stale, the name shown); public_exclude's reading of the list.
#
#   scripts/tests/common.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=../lib/common.sh
source "$ROOT/scripts/lib/common.sh"
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

# --- rc_help_from_header -----------------------------------------------------------------------
printf '%s\n' '#!/usr/bin/env bash' '#' '# Does a thing.' '#' '# Usage:' '#   demo.sh [--x]' \
    'set -uo pipefail' 'echo body' '# set -e in a comment' > "$SCRATCH/demo.sh"
expect "the header without its marks, up to the first set" \
    "$(printf '%s\n' '' 'Does a thing.' '' 'Usage:' '  demo.sh [--x]')" \
    "$(rc_help_from_header "$SCRATCH/demo.sh")"
for script in ci-log.sh public-ci.sh update-website.sh; do
    run_status "$ROOT/scripts/$script" --help
    expect_status "$script --help" 0
    expect "prints its header" "$(rc_help_from_header "$ROOT/scripts/$script")" "$output"
done
found="$(cd "$ROOT" && grep -rlF "sed -n '2,/" scripts --exclude-dir=tests \
    | grep -vx -e 'scripts/lib/common.sh' || true)"
expect "no script reads its header itself" "" "$found"

# --- rc_tmp_dir, rc_log_dir --------------------------------------------------------------------
expect "the scratch root without the variable" "/tmp/claude-$(id -u)/coverage" \
    "$(env -u RC_DEMO_DIR bash -c 'source "$1"; rc_tmp_dir RC_DEMO_DIR coverage' _ "$ROOT/scripts/lib/common.sh")"
expect "the variable's directory" "/x/y" "$(RC_DEMO_DIR=/x/y rc_tmp_dir RC_DEMO_DIR coverage)"
expect "an empty variable is none" "/tmp/claude-$(id -u)/coverage" "$(RC_DEMO_DIR='' rc_tmp_dir RC_DEMO_DIR coverage)"
# shellcheck disable=SC2034  # read by expect_true
log="$(RC_DEMO_LOGS=/x/logs rc_log_dir RC_DEMO_LOGS fuzz-x)"
expect_true "a run's directory is <time>-<pid> below it" \
    '[[ "${log%-*}" =~ ^/x/logs/[0-9]{8}-[0-9]{6}$ && "${log##*-}" == "$$" ]]'
# shellcheck disable=SC2034  # read by expect_true
mapfile -t got < <(env -u RC_DEMO_LOGS bash -c 'source "$1"; rc_log_dir RC_DEMO_LOGS fuzz-x; echo "$$"' \
    _ "$ROOT/scripts/lib/common.sh")
expect_true "the calling script's pid, below the scratch root" \
    '[[ "${got[0]}" == "/tmp/claude-$(id -u)/fuzz-x/"*"-${got[1]}" ]]'
found="$(cd "$ROOT" && grep -rlF 'claude-$(id -u)' scripts --exclude-dir=tests \
    | grep -vx -e 'scripts/lib/common.sh' || true)"
expect "no script writes the scratch root itself" "" "$found"

# --- rc_git_common_dir, rc_main_checkout, rc_wiki_dir ------------------------------------------
main="$SCRATCH/place/main"
mkdir -p "$main"
git -C "$main" init -q -b main
git -C "$main" commit -q --allow-empty -m start
git -C "$main" worktree add -q -b feature "$SCRATCH/place/wt/feature"
main="$(cd "$main" && pwd -P)"
expect "the common git directory" "$main/.git" "$(rc_git_common_dir "$main")"
expect "the main checkout from itself" "$main" "$(rc_main_checkout "$main")"
expect "the main checkout from a worktree" "$main" "$(rc_main_checkout "$SCRATCH/place/wt/feature")"
expect "outside git: the directory itself" "$SCRATCH/plain" "$(rc_main_checkout "$SCRATCH/plain")"
expect "the wiki beside the main checkout, from a worktree" "$(dirname "$main")/rcommander.wiki" \
    "$(RC_WIKI='' rc_wiki_dir "$SCRATCH/place/wt/feature")"
expect "RC_WIKI names it" "/x/wiki" "$(RC_WIKI=/x/wiki rc_wiki_dir "$main")"

# --- page_io.write_or_check --------------------------------------------------------------------
page() {
    python3 -B -c 'import sys; sys.path.insert(0, sys.argv[1]); from pathlib import Path
from page_io import write_or_check
sys.exit(write_or_check(Path(sys.argv[2]), "page\n", sys.argv[3] == "check", "scripts/demo.sh", *sys.argv[4:]))' \
        "$ROOT/scripts/lib" "$@"
}
target="$SCRATCH/pages/sub/page.md"
run_status page "$target" check
expect_status "a missing page is stale" 1
expect_output "and names its script" "$target is stale: run scripts/demo.sh"
run_status page "$target" write
expect_status "written" 0
expect "with its folder" "page" "$(cat "$target")"
run_status page "$target" write
expect_output "a second time it was current" "==> $target was already current"
run_status page "$target" check
expect_status "--check on the written page" 0
echo old > "$target"
run_status page "$target" check shown.md
expect_status "a changed page is stale" 1
expect_output "under the name given" "shown.md is stale"
expect "and --check wrote nothing" "old" "$(cat "$target")"

# --- public_exclude ----------------------------------------------------------------------------
printf '%s\n' '# a comment' 'docs/' '' 'scripts/x.sh  # why' '.claude' > "$SCRATCH/exclude.txt"
expect "the entries, comments and trailing slashes gone" "['docs', 'scripts/x.sh', '.claude']" \
    "$(python3 -B -c 'import sys; sys.path.insert(0, sys.argv[1])
from public_exclude import excluded_paths; print(excluded_paths(sys.argv[2]))' "$ROOT/scripts/lib" "$SCRATCH/exclude.txt")"
expect "an entry leaves itself and what is below it out, nothing beside it" "docs docs None None" \
    "$(python3 -B -c 'import sys; sys.path.insert(0, sys.argv[1])
from public_exclude import excluded_by
e = ["docs", "scripts/x.sh"]
print(*(excluded_by(p, e) for p in ["docs", "docs/a/b.md", "docsx/a.md", "scripts/x.shx"]))' "$ROOT/scripts/lib")"

finish_tests common
