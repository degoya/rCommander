#!/usr/bin/env bash
#
# scripts/prune-target.sh on a made-up target directory in cargo's layout (RC-120-93): the newest
# build of each program and everything it was made with stays, across profiles; the ones before it
# and what only they used go, with the incremental caches; --keep, --dry-run; the lanes are pruned
# as target directories of their own; a build whose fingerprint does not read stays; a held build
# slot stops the run and cargo's own lock leaves the directory alone.
#
# bash, python3 and flock; a second. check.sh --preflight runs it.
#
#   scripts/tests/prune-target.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
PRUNE="$ROOT/scripts/prune-target.sh"
T="$SCRATCH/target"
export CARGO_TARGET_DIR="$T" RC_LOCK_FILE="$SCRATCH/build.lock" RC_BUILD_SLOTS=1
unset RC_NO_LOCK RC_LOCK_HELD

# build <profile> <package> <number> <minute> <features> [<number of a dependency>...]
build() {
    local dir unit="lib-$2"
    dir="$T/$1/build/$2/$(printf '%016x' "$3")"
    mkdir -p "$dir/out" "$dir/fingerprint"
    echo output > "$dir/out/lib$2.rlib"
    python3 -I - "$dir/fingerprint/$unit" "$3" "$2" "$5" "${@:6}" << 'EOF'
import json, sys
file, number, package, features = sys.argv[1:5]
deps = [[0, "dep", False, int(dep)] for dep in sys.argv[5:]]
unit = {"path": package, "target": 1, "features": features, "profile": 2, "compile_kind": 0, "deps": deps}
open(file + ".json", "w").write(json.dumps(unit))
open(file, "w").write(int(number).to_bytes(8, "little").hex())
EOF
    touch -d "2026-12-01 10:$4" "$dir/fingerprint/"*
}
left() { (cd "$T" && find . -path '*/build/*' -name fingerprint | sed 's|^\./||; s|/fingerprint$||; s|/build/|:|; s|/0*\([0-9a-f]*\)$|\1|' | sort | tr '\n' ' '); }
make_target() {
    rm -rf "$T"
    # Two versions of the program, each with its own build of serde; the build script's serde of
    # the host is used by the program of the target triple. An old dependency nobody uses is an
    # end of its own and stays.
    build debug serde 1 01 std
    build debug serde 2 05 std
    build debug app 3 02 "" 1
    build debug app 4 06 "" 2
    build debug app 5 03 extra 2
    build triple/debug app 6 07 "" 2
    build lanes/windows/debug app 7 01 ""
    build lanes/windows/debug app 8 02 ""
    mkdir -p "$T/debug/incremental/app-1" "$T/debug/deps"
    echo state > "$T/debug/incremental/app-1/state"
    echo program > "$T/debug/app"
    touch "$T/debug/.cargo-lock"
}

make_target
before="$(left)"
run_status "$PRUNE" --dry-run
expect_status "a dry run passes" 0
expect_output "it says what would go" "$T: would remove 2 of 6 builds"
expect "and removes nothing" "$before" "$(left)"

run_status "$PRUNE"
expect_status "a run passes" 0
expect "the newest of each program and what it was made with stay, in the lanes too" \
    "debug:app4 debug:app5 debug:serde2 lanes/windows/debug:app8 triple/debug:app6 " "$(left)"
expect_true "the incremental caches are gone, the program is there" \
    '[[ ! -e "$T/debug/incremental" && -f "$T/debug/app" ]]'
run_status "$PRUNE"
expect_output "a second run finds nothing" "$T: removed 0 of 4 builds"

make_target
run_status "$PRUNE" --keep 2
expect "--keep 2 keeps the two newest" "$before" "$(left)"

make_target
echo "no json" > "$T/debug/build/app/0000000000000003/fingerprint/lib-app.json"
run_status "$PRUNE"
expect_true "a build whose fingerprint does not read stays" '[[ -d "$T/debug/build/app/0000000000000003" ]]'

make_target
exec {slot}> "$RC_LOCK_FILE"
flock "$slot"
run_status "$PRUNE"
expect_status "beside a build it gives up" 199
expect "and has removed nothing" "$before" "$(left)"
run_status "$PRUNE" --dry-run
expect_status "a dry run needs no slot" 0
exec {slot}>&-
exec {cargo}< "$T/debug/.cargo-lock"
flock "$cargo"
run_status "$PRUNE"
expect_output "a directory a cargo builds in is left alone" "a cargo is building in $T/debug; left alone"
expect_true "whole" '[[ -d "$T/debug/build/app/0000000000000003" && -d "$T/debug/incremental" ]]'
exec {cargo}<&-

run_status "$PRUNE" --keep 0
expect_status "--keep 0 is refused" 2
run_status "$PRUNE" --all
expect_status "an unknown argument is refused" 2
CARGO_TARGET_DIR="$SCRATCH/none" run_status "$PRUNE"
expect_status "no target directory is nothing to do" 0

finish_tests prune-target
