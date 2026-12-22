#!/usr/bin/env bash
#
# The ignored tests that need nothing but the machine (RC-120-36), in one nextest run in the Cargo
# profile `release-test`: every plugin's 100 MiB document (`a_100_mib_document_stays_bounded`, too
# slow in a debug build) and, where 7-Zip (`$RC_7ZIP`, `7zz` or `7z`) and GNU tar are installed,
# rc-ops' archives against them (`external_tools::`). live.yml runs it every week on GitHub
# (RC-120-93), scripts/nightly.sh after its check. The live servers (scripts/live-tests.sh), UnRAR,
# the RDM export and the throughput measurement stay by hand.
#
# Without 7-Zip or GNU tar the archives are left out with a line that says so; in CI (`CI` set, as
# GitHub's runners do) that is a failure, so a green run has run them.
#
# Usage:
#   scripts/ignored-tests.sh
#
# Takes the build lock (scripts/lib/lock.sh) - never wrap it in flock. Parallelism:
# scripts/lib/jobs.sh (RC_JOBS, RC_TEST_THREADS).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"
[[ $# -eq 0 ]] || { echo "usage: scripts/ignored-tests.sh" >&2; exit 2; }
rc_take_lock "$@"
cd "$ROOT"

packages=()
filter='test(/a_100_mib_document_stays_bounded$/)'
for dir in plugins/*/; do
    grep -qs 'fn a_100_mib_document_stays_bounded' "$dir"src/*_tests.rs || continue
    packages+=(-p "$(sed -n '/^name = /{s/^name = "\(.*\)"/\1/p;q}' "$dir/Cargo.toml")")
done
if { [[ -n "${RC_7ZIP:-}" ]] || command -v 7zz > /dev/null 2>&1 || command -v 7z > /dev/null 2>&1; } \
    && [[ "$(tar --version 2> /dev/null)" == *"GNU tar"* ]]; then
    packages+=(-p rc-ops)
    filter="$filter | (package(rc-ops) & test(/^external_tools::/))"
else
    echo "ignored tests: no 7-Zip or no GNU tar, rc-ops' external_tools:: left out"
    [[ -z "${CI:-}" ]] || { echo "!! CI needs both" >&2; exit 1; }
fi
CARGO_BUILD_JOBS="$JOBS" cargo nextest run --locked --cargo-profile release-test \
    --run-ignored only --no-fail-fast --test-threads "$TEST_THREADS" "${packages[@]}" -E "$filter"
