#!/usr/bin/env bash
#
# What a run of ci.yml checks (RC-120-93; the green trees after rDownloader's ci-tree-greens.sh):
# its `gate` job writes three outputs, each a JSON value, that the other jobs read.
#
#   platforms      the runner images of the `rust` job, `[]` for none
#   plugins        whether the `plugins` job runs
#   codegen-units  the codegen-units `windows-codegen` measures, `[]` for none
#
# A push to `main` is a release's: the release chain had the same tree checked as ci/<version>
# minutes before - another commit, one per release, but the same tree. An image is left out when a
# successful run of ci.yml has a head commit with this very tree and a successful `rust (<image>)`
# job, `plugins` likewise. Nothing else counts: no tree that differs in a byte, no red run, no image
# such a run did not take, and no pull request, whose run checks the merge with main and not its
# head commit. When GitHub does not answer, everything runs: the safe side is the full run.
#
# A dispatch with CODEGEN_UNITS or with SCAN_MEASURE=true (ci.yml's `scan-measure`, RC-130-61) only
# measures: no image, no plugins.
#
# Usage, in ci.yml with GH_TOKEN (`actions: read`):
#   PLATFORMS='["ubuntu-24.04"]' CODEGEN_UNITS= scripts/ci-gate.sh >> "$GITHUB_OUTPUT"
#
# GITHUB_EVENT_NAME, GITHUB_REF and GITHUB_REPOSITORY are the runner's.
set -euo pipefail

# The items of JSON list $1, one per line; exit 1 unless it is a non-empty list of runner images
# ($2 `image`) or of numbers from 1 to 256 ($2 `units`).
items() {
    python3 -I -c '
import json, re, sys
try:
    items = json.loads(sys.argv[1])
except ValueError:
    sys.exit(1)
if not isinstance(items, list) or not items:
    sys.exit(1)
for item in items:
    if sys.argv[2] == "image":
        good = isinstance(item, str) and re.fullmatch(r"[a-z0-9.-]+", item)
    else:
        good = type(item) is int and 1 <= item <= 256
    if not good:
        sys.exit(1)
    print(item)' "$1" "$2"
}

json_list() {
    local out="" word
    for word in "$@"; do out+="${out:+,}\"$word\""; done
    printf '[%s]\n' "$out"
}

# The names of the successful jobs of every successful run of ci.yml whose head commit has tree $1.
green_jobs() {
    local repo="$GITHUB_REPOSITORY" runs run sha tree jobs
    runs="$(gh api "repos/$repo/actions/workflows/ci.yml/runs?status=success&per_page=50" \
        --jq '.workflow_runs[] | select(.event != "pull_request") | "\(.id) \(.head_sha)"')" || return 1
    while read -r run sha; do
        [[ -n "$run" ]] || continue
        tree="$(gh api "repos/$repo/git/commits/$sha" --jq .tree.sha 2> /dev/null)" || continue
        [[ "$tree" == "$1" ]] || continue
        jobs="$(gh api "repos/$repo/actions/runs/$run/jobs?per_page=100" \
            --jq '.jobs[] | select(.conclusion == "success") | .name' 2> /dev/null)" || continue
        echo "ci-gate: run $run checked tree ${1:0:12}" >&2
        printf '%s\n' "$jobs"
    done <<< "$runs"
}

platforms="${PLATFORMS:?the runner images as a JSON list}"
units="${CODEGEN_UNITS:-}"
images="$(items "$platforms" image)" \
    || { echo "::error::platforms is no JSON list of runner images: $platforms" >&2; exit 1; }
plugins=true
if [[ -n "$units" ]]; then
    items "$units" units > /dev/null \
        || { echo "::error::windows-codegen-units is no JSON list of numbers from 1 to 256: $units" >&2; exit 1; }
    platforms="[]"
    plugins=false
elif [[ "${SCAN_MEASURE:-}" == true ]]; then
    platforms="[]"
    plugins=false
elif [[ "${GITHUB_EVENT_NAME:-}" == push && "${GITHUB_REF:-}" == refs/heads/main ]]; then
    if green="$(green_jobs "$(git rev-parse 'HEAD^{tree}')")"; then
        missing=()
        while IFS= read -r image; do
            if grep -qxF "rust ($image)" <<< "$green"; then
                echo "ci-gate: $image is green for this tree" >&2
            else
                missing+=("$image")
            fi
        done <<< "$images"
        platforms="$(json_list "${missing[@]}")"
        if grep -qxF plugins <<< "$green"; then plugins=false; fi
    else
        echo "::warning::ci-gate: the runs of ci.yml could not be listed; everything is checked" >&2
    fi
fi
echo "platforms=$platforms"
echo "plugins=$plugins"
echo "codegen-units=${units:-[]}"
