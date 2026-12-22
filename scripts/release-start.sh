#!/usr/bin/env bash
#
# Starts scripts/release-pipeline.sh detached, so the chain survives the terminal, the editor and
# the agent that started it (RC-100-32, as rDownloader). The chain writes its own PID to a file,
# so waiting on it is `kill -0` on a number, never a pattern.
#
# Before anything detaches it refuses, in seconds and compiling nothing, a tree the chain would
# stop on later, each finding named with what fixes it: not on development, a dirty tree, the tag
# taken, the documents (scripts/lib/release-docs.sh, the docs-gate's own check, before the bump).
# With --push also the remotes the chain pushes to at its end (RC-110-33): `git ls-remote` of
# origin and, where the public clone exists (RC_PUBLIC_DIR), of its origin - one that does not
# answer within RC_RELEASE_REMOTE_TIMEOUT seconds (30) or that has the tag already.
# And who writes in public (RC-120-98, scripts/lib/public-identity.sh): both public clones exist and
# carry the identity of the last public release, and with --push `gh` is signed in as the owner of
# the public repository.
# A --resume continues a stopped run as it stands; its tree is the bumped one, so only the
# version and who writes in public are checked.
#
# Nothing here takes the build lock: the pipeline takes it. Never wrap this in flock.
#
# Usage:
#   scripts/release-start.sh 0.9.0              # start; prints where the log and the PID are
#   scripts/release-start.sh 0.9.0 --push       # ... and hand --push to the pipeline: the
#                                               # public CI checks and packages the release
#   scripts/release-start.sh 0.9.0 --push --local
#                                               # ... the checks and packages here as well
#   scripts/release-start.sh 0.9.0 --push --hold-push
#                                               # ... and end before the push, the refs named
#   scripts/release-start.sh 0.9.0 --resume     # continue the stopped run, detached
#   scripts/release-start.sh 0.9.0-beta.1       # a pre-release
#
# Files, under /tmp/claude-<uid>/release-<version>/ (RC_RELEASE_RUN_DIR overrides it):
#   chain.log   everything the chain prints; the evidence log is the pipeline's, in artifacts/
#   pid         the PID of the detached chain, written by the chain itself
#   exit        the chain's exit code, written when it ends; absent while it runs
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
# ~/.local/bin on PATH for the chain, as for check.sh (the reason is beside the function).
# shellcheck source=lib/tool-versions.sh
source "$ROOT/scripts/lib/tool-versions.sh"
rc_user_tools_path
# shellcheck source=lib/release-tag.sh
source "$ROOT/scripts/lib/release-tag.sh"
# shellcheck source=lib/release-docs.sh
source "$ROOT/scripts/lib/release-docs.sh"
# shellcheck source=lib/public-identity.sh
source "$ROOT/scripts/lib/public-identity.sh"

chain=0
version=""
flags=()
for argument in "$@"; do
    case "$argument" in
        --chain) chain=1 ;;
        --push | --local | --hold-push | --resume) flags+=("$argument") ;;
        -h | --help) rc_help_from_header "$0"; exit 0 ;;
        -*) echo "unknown argument: $argument" >&2; exit 2 ;;
        *) version="$argument" ;;
    esac
done
if ! rc_release_version "$version"; then
    echo "usage: scripts/release-start.sh <X.Y.Z | X.Y.Z-beta.N> [--push [--local] [--hold-push]] [--resume]" >&2
    exit 2
fi

run_dir="$(rc_tmp_dir RC_RELEASE_RUN_DIR "release-$version")"
log="$run_dir/chain.log"
pid_file="$run_dir/pid"
exit_file="$run_dir/exit"

# --- the chain itself, detached ------------------------------------------------------------------
if [[ "$chain" -eq 1 ]]; then
    printf '%s\n' "$$" > "$pid_file"
    cd "$ROOT"
    echo "==> [release-start] scripts/release-pipeline.sh $version ${flags[*]} ($(date -Is))"
    status=0
    scripts/release-pipeline.sh "$version" "${flags[@]}" || status=$?
    echo
    echo "==> [release-start] chain ended with exit $status ($(date -Is))"
    printf '%s\n' "$status" > "$exit_file"
    exit "$status"
fi

# Whether the remote `origin` of the repository $2 answers and has no tag v$version yet; $1 names
# it in the refusal. What git or ssh says beside the listing (a host key notice) is no tag: it is
# kept apart, for the message alone.
remote_ready() {
    local name="$1" dir="$2" listed errors status=0
    errors="$(mktemp)"
    listed="$(timeout "${RC_RELEASE_REMOTE_TIMEOUT:-30}" git -C "$dir" ls-remote --tags origin \
        "refs/tags/v$version" 2> "$errors")" || status=$?
    if [[ "$status" -ne 0 ]]; then
        echo "$name does not answer (git -C $dir ls-remote origin: exit $status); --push needs it:" >&2
        sed -n '1,3s/^/    /p' "$errors" >&2
        rm -f "$errors"
        return 1
    fi
    rm -f "$errors"
    if [[ -n "$listed" ]]; then
        echo "$name already has tag v$version; a release takes a new version" >&2
        return 1
    fi
}

# --- the preconditions ---------------------------------------------------------------------------
refused=0
cd "$ROOT"
if [[ " ${flags[*]} " != *" --resume "* ]]; then
    branch="$(git rev-parse --abbrev-ref HEAD)"
    if [[ "$branch" != "${RC_RELEASE_BRANCH:-development}" ]]; then
        echo "on '$branch'; a release is cut from '${RC_RELEASE_BRANCH:-development}' (git switch it)" >&2
        refused=1
    fi
    if [[ -n "$(git status --porcelain)" ]]; then
        echo "the working tree is not clean; commit what belongs to the release (git status):" >&2
        git status --short >&2
        refused=1
    fi
    if git rev-parse -q --verify "refs/tags/v$version" > /dev/null; then
        echo "tag v$version already exists; a release takes a new version" >&2
        refused=1
    fi
    rc_release_docs_check "$version" --before-bump >&2 || refused=1
    if [[ " ${flags[*]} " == *" --push "* ]]; then
        remote_ready "origin" "$ROOT" || refused=1
        [[ ! -d "$PUBLIC_DIR/.git" ]] || remote_ready "the public repository" "$PUBLIC_DIR" || refused=1
    fi
fi
push=0
[[ " ${flags[*]} " != *" --push "* ]] || push=1
rc_public_ready "$version" "$push" || refused=1
if [[ "$refused" -ne 0 ]]; then
    echo "release $version not started; fix the above, then run scripts/release-start.sh $version again" >&2
    exit 1
fi

# --- the launcher --------------------------------------------------------------------------------
mkdir -p "$run_dir"
if [[ -f "$pid_file" ]] && kill -0 "$(cat "$pid_file")" 2> /dev/null && [[ ! -f "$exit_file" ]]; then
    echo "a release chain for $version is already running as PID $(cat "$pid_file")" >&2
    echo "  log: $log" >&2
    exit 1
fi
rm -f "$pid_file" "$exit_file"

setsid nohup "$0" --chain "$version" "${flags[@]}" > "$log" 2>&1 < /dev/null &
disown || true

# The chain writes its own PID; setsid may fork, so `$!` is not guaranteed to be it.
for _ in $(seq 1 50); do
    [[ -s "$pid_file" ]] && break
    sleep 0.1
done
if [[ ! -s "$pid_file" ]]; then
    echo "the chain did not start; see $log" >&2
    exit 1
fi
pid="$(cat "$pid_file")"
cat << INFO
==> release chain for $version started, detached, as PID $pid${flags[*]:+ (${flags[*]})}
    log:   $log
    pid:   $pid_file
    exit:  $exit_file (written when the chain ends)

    follow: tail -f $log
    wait:   while kill -0 $pid 2> /dev/null; do sleep 30; done; cat $exit_file
INFO
