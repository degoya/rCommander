#!/usr/bin/env bash
#
# Whether a release changes the database schema (RC-100-04): prints `true` or `false` for the
# update manifest's `schema_change`.
#
# Usage:
#   scripts/update-schema-change.sh <tag> [<repository>]
#
# The comparison is `crates/rc-db/migrations/` between <tag> and the release before it on its
# channel: for a plain vX.Y.Z the highest plain tag below it, for a vX.Y.Z-beta.N the highest beta
# below it. Anything this cannot tell - no earlier release, a tag that is not in the repository,
# git failing - prints `true`, the side that asks for the database copy anyway. <tag> may also be
# a commit-ish not yet tagged (HEAD) when the release is signed before it is tagged.
#
# Copied and adapted from rDownloader's scripts/update-schema-change.sh at commit 26c8592a6.
set -euo pipefail

[[ $# -ge 1 && $# -le 2 ]] || {
    echo "usage: scripts/update-schema-change.sh <tag> [<repository>]" >&2
    exit 2
}
# shellcheck source=lib/release-tag.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/release-tag.sh"
TAG="$1"
REPO="${2:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
MIGRATIONS="crates/rc-db/migrations"

changed() {
    echo true
    [[ -n "${1:-}" ]] && echo "schema change: $1" >&2
    exit 0
}

git -C "$REPO" rev-parse --verify --quiet "$TAG^{commit}" > /dev/null \
    || changed "$TAG is no commit here"

# The release tags (`v` and lib/release-tag.sh's forms) among the lines of stdin.
release_tags() {
    local tag
    while read -r tag; do
        if [[ "$tag" == v* ]] && rc_release_version "${tag#v}"; then echo "$tag"; fi
    done
}

# The release before $TAG on its channel, by SemVer precedence of the tag names; for an untagged
# commit-ish, the channel of the version given as RC_SCHEMA_VERSION.
target="${RC_SCHEMA_VERSION:-$TAG}"
previous=""
if [[ -n "$(release_tags <<< "$target")" ]]; then
    previous="$(git -C "$REPO" tag --list 'v*' | release_tags | python3 -c '
import sys
def key(tag):
    core, _, beta = tag[1:].partition("-beta.")
    major, minor, patch = core.split(".")
    return (int(major), int(minor), int(patch), 0 if beta else 1, int(beta or 0))
tag = sys.argv[1]
beta = "-beta." in tag
earlier = [line.strip() for line in sys.stdin if ("-beta." in line) == beta and key(line.strip()) < key(tag)]
if earlier:
    print(max(earlier, key=key))
' "$target")" || changed "the tags could not be read"
fi
[[ -n "$previous" ]] || changed "no release before $TAG on its channel"

if git -C "$REPO" diff --quiet "$previous" "$TAG" -- "$MIGRATIONS"; then
    echo "no schema change since $previous" >&2
    echo false
else
    echo "the migrations changed since $previous" >&2
    echo true
fi
