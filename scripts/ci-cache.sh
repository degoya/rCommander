#!/usr/bin/env bash
#
# One generation of each GitHub Actions cache (RC-120-93, adapted from rDownloader's script of the
# same name). A cache never changes: a new Cargo.lock or toolchain saves a new key beside the old
# one, which stays until nobody has read it for seven days. Two generations of the test cache fill
# the repository's 10 GB, and GitHub then drops what a run still needs (0.43.0: macos-15 built
# everything). Of each family this deletes all but the newest. A family is the key without its
# trailing hashes and run ids: `v0-rust-rust-tests-Linux-x64-800c92ec-db577214` is of
# `v0-rust-rust-tests-Linux-x64`, `fuzz-corpus-50607802466` of `fuzz-corpus`; a run restores the
# newest one through the prefix.
#
# Usage, in ci-cache.yml with GH_TOKEN (`actions: write`):
#   scripts/ci-cache.sh prune <owner/repository> <ref>
#   scripts/ci-cache.sh stale < caches   # "<id> <created> <key>" lines in, "<id> <key>" out
set -euo pipefail

stale() {
    python3 -I -c '
import re, sys
families = {}
for line in sys.stdin:
    if not line.strip():
        continue
    number, created, key = line.strip().split(None, 2)
    parts = key.split("-")
    while len(parts) > 1 and re.fullmatch(r"[0-9a-f]{8,}", parts[-1]):
        parts.pop()
    families.setdefault("-".join(parts), []).append((created, int(number), key))
for members in families.values():
    for _, number, key in sorted(members)[:-1]:
        print(number, key)'
}

prune() {
    local repository="$1" ref="$2" listed doomed id key
    listed="$(gh api --paginate "repos/$repository/actions/caches?per_page=100&ref=$ref" \
        --jq '.actions_caches[] | "\(.id) \(.created_at) \(.key)"')"
    doomed="$(stale <<< "$listed")"
    if [[ -z "$doomed" ]]; then
        echo "ci-cache: one generation of each cache on $ref; nothing to delete"
        return 0
    fi
    while read -r id key; do
        echo "ci-cache: deleting $key ($ref)"
        gh api --method DELETE "repos/$repository/actions/caches/$id" --silent \
            || echo "::warning::ci-cache: $key was not deleted"
    done <<< "$doomed"
}

case "$#:${1:-}" in
    3:prune) prune "$2" "$3" ;;
    1:stale) stale ;;
    *) echo "usage: scripts/ci-cache.sh prune <owner/repository> <ref> | stale < caches" >&2; exit 2 ;;
esac
