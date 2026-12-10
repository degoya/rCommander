# shellcheck shell=bash
#
# What many scripts share (RC-120-38), each written once: the --help a script's header comment
# is, where a tool's logs go, and the main checkout and the wiki seen from a linked worktree.
#
#   source "$ROOT/scripts/lib/common.sh"
#   rc_help_from_header "$0"                 # the header comment as --help
#   LOGS="$(rc_log_dir RC_FUZZ_LOGS fuzz-x)" # $RC_FUZZ_LOGS or /tmp/claude-<uid>/fuzz-x, then
#                                            # <time>-<pid> below it
#   OUT="$(rc_tmp_dir RC_COVERAGE_DIR coverage)"
#   rc_main_checkout "$ROOT"                 # the main checkout, also from a worktree
#   rc_wiki_dir "$ROOT"                      # RC_WIKI, else rcommander.wiki beside it

# The header comment of script $1 without its comment marks: from the second line to the line
# before the first `set -`.
rc_help_from_header() {
    sed -n '2,/^set -/p' "$1" | sed '$d; s/^# \{0,1\}//'
}

# A tool's directory below the session's scratch root (AGENTS.md): the one the variable named $1
# holds, else /tmp/claude-<uid>/$2.
rc_tmp_dir() {
    printf '%s\n' "${!1:-/tmp/claude-$(id -u)/$2}"
}

# A run's own log directory: <time>-<pid> below rc_tmp_dir $1 $2, so two runs never share one.
# The pid is the calling script's ($$ is the same in a command substitution).
rc_log_dir() {
    printf '%s/%s-%s\n' "$(rc_tmp_dir "$1" "$2")" "$(date +%Y%m%d-%H%M%S)" "$$"
}

# The common git directory of checkout $1 - the main checkout's .git, also from a linked
# worktree - or $1/.git where git cannot tell.
rc_git_common_dir() {
    git -C "$1" rev-parse --path-format=absolute --git-common-dir 2> /dev/null || printf '%s/.git\n' "$1"
}

# The main checkout of checkout $1, also from a linked worktree: the parent of the common git
# directory. The wiki, the website and the worktrees lie beside it.
rc_main_checkout() {
    dirname "$(rc_git_common_dir "$1")"
}

# The wiki's checkout for checkout $1: RC_WIKI, else rcommander.wiki beside the main checkout.
rc_wiki_dir() {
    if [[ -n "${RC_WIKI:-}" ]]; then
        printf '%s\n' "$RC_WIKI"
        return 0
    fi
    printf '%s/rcommander.wiki\n' "$(dirname "$(rc_main_checkout "$1")")"
}
