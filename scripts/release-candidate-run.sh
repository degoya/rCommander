#!/usr/bin/env bash
#
# The release candidate's run whose packages release.yml publishes (RC-120-92, adapted from
# rDownloader's script of the same name), as the line `run-id=<id>` for $GITHUB_OUTPUT;
# `run-id=` when there is none, and release.yml builds the packages itself.
#
# The release chain exports its candidate as the very commit it tags afterwards
# (scripts/export-public.sh --candidate), so the binding is the commit itself: a run of ci.yml
# counts when it was dispatched on exactly the tag's commit, ended green - every test on every
# system - and still holds the package of every system, none of them expired. A run for fewer
# systems or without `candidate` lacks packages and is passed over.
#
# Anything else - no such run, an expired package, an API that does not answer - is no candidate:
# release.yml then builds as before, which costs time and nothing else. So this script ends with
# exit 0 whenever it could ask, and names its reason as a notice in the run.
#
#   GH_TOKEN=... scripts/release-candidate-run.sh <owner/repo> <40-hex commit> >> "$GITHUB_OUTPUT"
#   scripts/release-candidate-run.sh --packages     # the packages' artifact names, one per line
set -euo pipefail

# package.yml's table; scripts/tests/release-candidate.sh holds the two lists together.
RC_CANDIDATE_PACKAGES=(
    package-windows-x64
    package-linux-x64
    package-linux-arm64
    package-macos-aarch64
    package-macos-x86_64
)

if [[ "${1:-}" == --packages ]]; then
    printf '%s\n' "${RC_CANDIDATE_PACKAGES[@]}"
    exit 0
fi
repo="${1:-}"
sha="${2:-}"
if [[ ! "$repo" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ || ! "$sha" =~ ^[0-9a-f]{40}$ ]]; then
    echo "usage: scripts/release-candidate-run.sh <owner/repo> <40-hex commit> | --packages" >&2
    exit 2
fi

none() {
    echo "::notice::no release candidate to take over ($1); release.yml builds the packages itself" >&2
    echo "run-id="
    exit 0
}

runs="$(gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$sha&event=workflow_dispatch&status=success&per_page=20" \
    --jq ".workflow_runs[] | select(.head_sha == \"$sha\" and .event == \"workflow_dispatch\" and .conclusion == \"success\") | .id")" \
    || none "the runs of ci.yml could not be read"
[[ -n "$runs" ]] || none "no green ci.yml run on ${sha:0:12}"

# Newest first, as the API lists them.
while read -r id; do
    [[ "$id" =~ ^[0-9]+$ ]] || continue
    if ! names="$(gh api "repos/$repo/actions/runs/$id/artifacts?per_page=100" \
        --jq '.artifacts[] | select(.expired | not) | .name')"; then
        echo "run $id: its artifacts could not be read" >&2
        continue
    fi
    missing=()
    for artifact in "${RC_CANDIDATE_PACKAGES[@]}"; do
        grep -qxF -- "$artifact" <<< "$names" || missing+=("$artifact")
    done
    if [[ ${#missing[@]} -eq 0 ]]; then
        echo "::notice::publishing the packages of ci.yml run $id on ${sha:0:12}" >&2
        echo "run-id=$id"
        exit 0
    fi
    echo "run $id: missing or expired ${missing[*]}" >&2
done <<< "$runs"
none "no green run on ${sha:0:12} still holds all ${#RC_CANDIDATE_PACKAGES[@]} packages"
