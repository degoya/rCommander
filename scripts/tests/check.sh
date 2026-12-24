#!/usr/bin/env bash
#
# scripts/check.sh in a throwaway repository, compiling nothing (RC-120-36): check.sh and its
# libraries are copied beside stand-ins for every script a stage calls, and stand-ins for cargo,
# rustup, shellcheck, actionlint and gitleaks on PATH record when each compiling stage starts and
# ends. --full runs the preflight as a lane beside clippy and still writes one summary in the
# stages' order, with the wall time and the lowest memory seen; the Windows lane runs beside the
# tests by default (RC_CHECK_WINDOWS=parallel), unless RC_MIN_FREE_MB is not available then, and
# after them with RC_CHECK_WINDOWS=serial; a failure in either lane fails the run and is named while every other stage
# still runs; the fuzz stage is `fuzz.sh --check`, the Windows lane's last with its jobs
# (RC-130-42); an RC_CHECK_WINDOWS other than serial or
# parallel is refused; --preflight alone compiles nothing and runs its stages side by side, with
# the summary, the output and the failures in the stages' order, a killed stage red and nothing
# left running when it is ended itself (RC-130-42). --stage <name> runs that one stage,
# its output on the console, the lock only for a compiling one; a skip of it fails, an unknown
# name is exit 2; every `--stage` of ci.yml is a stage check.sh has (RC-120-37).
#
# bash, git and flock; about twenty seconds, most of it the stand-ins' pauses that make the
# lanes' overlap visible. check.sh --preflight runs it.
#
#   scripts/tests/check.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
REPO="$SCRATCH/repo"
CALLS="$SCRATCH/calls"

# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=../lib/tool-versions.sh
source "$ROOT/scripts/lib/tool-versions.sh"
# shellcheck source=../lib/generators.sh
source "$ROOT/scripts/lib/generators.sh"

mkdir -p "$REPO/scripts/lib" "$REPO/scripts/tests" "$SCRATCH/bin" "$SCRATCH/home"
cp "$ROOT/scripts/check.sh" "$REPO/scripts/"
cp "$ROOT/scripts/lib/jobs.sh" "$ROOT/scripts/lib/lock.sh" "$ROOT/scripts/lib/stages.sh" \
    "$ROOT/scripts/lib/tool-versions.sh" "$ROOT/scripts/lib/generators.sh" "$ROOT/scripts/lib/common.sh" "$REPO/scripts/lib/"

# Every script a preflight stage calls, passing; fuzz.sh records how it was called.
stand_in() {
    printf '#!/usr/bin/env bash\n%s\n' "$2" > "$1"
    chmod +x "$1"
}
for script in migration-pin.sh set-version.sh check-sdk-templates.sh; do
    stand_in "$REPO/scripts/$script" 'exit 0'
done
# With FAKE_KILL it kills the shell that runs its stage.
stand_in "$REPO/scripts/archive-jobs.sh" '[[ -z "${FAKE_KILL:-}" ]] || kill -9 "$PPID"
echo "archive-jobs $*"'
for row in "${RC_GENERATORS[@]}"; do
    rc_generator_fields "$row"
    stand_in "$REPO/$gen_script" 'exit 0'
done
# Two script tests: they record their start, FAKE_TEST_EXIT fails one, FAKE_HANG holds the other.
stand_in "$REPO/scripts/tests/passes.sh" "echo \"\$(date +%s.%N) start passes\" >> \"$CALLS\"
exit \"\${FAKE_TEST_EXIT:-0}\""
stand_in "$REPO/scripts/tests/release-pipeline.sh" "echo \"\$(date +%s.%N) start longest\" >> \"$CALLS\"
[[ -z \"\${FAKE_HANG:-}\" ]] || { echo \"\$\$\" > \"$SCRATCH/hanging\"; sleep 30; }"
stand_in "$REPO/scripts/fuzz.sh" "echo \"\$(date +%s.%N) start fuzz \$* jobs \$RC_JOBS\" >> \"$CALLS\""

# cargo: each compiling stage is a line `<time> start|end <stage>` around a pause, so two stages
# overlap in the calls when they ran side by side. FAKE_FMT_EXIT and FAKE_XWIN_EXIT fail the
# preflight's first stage and the Windows lane's.
cat > "$SCRATCH/bin/cargo" << EOF
#!/usr/bin/env bash
pause=0
code=0
case "\$*" in
    "deny --version" | "xwin --version") exit 0 ;;
    +*" fuzz --version") echo "cargo-fuzz $RC_CARGO_FUZZ_VERSION"; exit 0 ;;
    "fmt --all --check") label=fmt pause=0.4 code="\${FAKE_FMT_EXIT:-0}" ;;
    "deny --offline check") label=deny ;;
    "xwin clippy"*--all-targets*) label=windows-clippy pause=0.4 code="\${FAKE_XWIN_EXIT:-0}" ;;
    "xwin clippy"*) label=windows-lib pause=0.4 ;;
    clippy*--workspace*) label=clippy pause=0.6 ;;
    clippy*wasm32*) label=wasm32 ;;
    "nextest run"*) label=tests pause=2 ;;
    *) echo "unexpected: cargo \$*" >&2; exit 99 ;;
esac
echo "\$(date +%s.%N) start \$label" >> "$CALLS"
echo "output of \$label"
sleep "\$pause"
echo "\$(date +%s.%N) end \$label" >> "$CALLS"
exit "\$code"
EOF
cat > "$SCRATCH/bin/rustup" << EOF
#!/usr/bin/env bash
echo "$RC_FUZZ_NIGHTLY-x86_64-unknown-linux-gnu"
EOF
stand_in "$SCRATCH/bin/shellcheck" "[[ \"\${1:-}\" != --version ]] || echo 'version: $RC_SHELLCHECK_VERSION'"
stand_in "$SCRATCH/bin/actionlint" "[[ \"\${1:-}\" != --version ]] || echo '$RC_ACTIONLINT_VERSION'"
stand_in "$SCRATCH/bin/gitleaks" 'exit 0'
chmod +x "$SCRATCH/bin/cargo" "$SCRATCH/bin/rustup"
printf 'MemTotal: 1024 kB\nMemAvailable: 0 kB\n' > "$SCRATCH/meminfo-low"

git -C "$REPO" init -q
git -C "$REPO" add -A
git -C "$REPO" -c user.name=test -c user.email=test@example.invalid commit -q -m fixture

export PATH="$SCRATCH/bin:$PATH" HOME="$SCRATCH/home" RC_CHECK_LOGS="$SCRATCH/logs" \
    RC_LOCK_FILE="$SCRATCH/build.lock" RC_BUILD_SLOTS=1 RC_LOCK_WAIT=30 RC_MIN_FREE_MB=1 RC_NO_SCCACHE=1 RC_JOBS=2 RC_CLIPPY_JOBS=1 \
    GITLEAKS="$SCRATCH/bin/gitleaks"
unset RC_LOCK_HELD RC_CHECK_WINDOWS RC_MEMINFO RC_FUZZ_TOOLCHAIN NEXTEST_PROFILE
# The release chain's preflight sets it, and these tests run in there too (RC-130-71).
unset RC_ARCHIVE_DUE_OK
CHECK="$REPO/scripts/check.sh"

# The time stage $2 of the calls logged $1 (start or end).
at() { awk -v what="$1" -v stage="$2" '$2 == what && $3 == stage { print $1; exit }' "$CALLS"; }
# Whether time $1 is before time $2.
before() { awk -v a="$1" -v b="$2" 'BEGIN { exit !(a < b) }'; }
# The stage names of the last run's summary, in its order.
stages() {
    awk '$1 == "ok" || $1 == "FAIL" || $1 == "skip" { print $2 }' \
        "$(sed -n 's/^    logs: //p' <<< "$output")/summary" | tr '\n' ' '
}

# shellcheck disable=SC2034  # read by the expect_true conditions
compiled="clippy tests wasm32-clippy windows-clippy windows-lib fuzz-check "

rm -f "$CALLS"
run_status "$CHECK" --full
expect_status "a --full whose stages all pass passes" 0
expect_output "and says so" "==> all requested checks passed"
expect_true "the preflight ran as a lane beside clippy" 'before "$(at start clippy)" "$(at end fmt)"'
expect_output "by default the Windows lane runs beside the tests" "the windows lane runs beside the tests"
expect_true "the Windows lane ran beside the tests" \
    'before "$(at start windows-clippy)" "$(at end tests)" && before "$(at start tests)" "$(at end windows-lib)"'
expect_true "the fuzz stage only type-checks the targets" 'grep -q "start fuzz --check jobs" "$CALLS"'
expect_true "it ends the Windows lane, still beside the tests" \
    'before "$(at end windows-lib)" "$(at start fuzz)" && before "$(at start fuzz)" "$(at end tests)"'
expect_true "with that lane's jobs" 'grep -q "start fuzz --check jobs 1$" "$CALLS"'
expect_true "one summary: the preflight's stages first, then the compiling ones in their order" \
    '[[ "$(stages)" == "fmt syntax shellcheck actionlint script-tests gitleaks "* && "$(stages)" == *" sdk-templates "*"$compiled" ]]'
expect_output "with the wall time" "  wall time "
expect_output "and the lowest memory the run saw" "lowest MemAvailable"
expect_output "a green --full on a clean tree leaves its stamp" "green stamp for"

rm -f "$CALLS"
RC_CHECK_WINDOWS=serial run_status "$CHECK" --full
expect_status "with RC_CHECK_WINDOWS=serial it passes too" 0
expect_true "the Windows lane ran after the tests" '! before "$(at start windows-clippy)" "$(at end tests)"'
expect_true "the fuzz stage after it, with the build jobs" \
    'before "$(at end windows-lib)" "$(at start fuzz)" && grep -q "start fuzz --check jobs 2$" "$CALLS"'
expect_true "and the summary keeps the stages' order" '[[ "$(stages)" == *"$compiled" ]]'

rm -f "$CALLS"
RC_CHECK_WINDOWS=parallel FAKE_FMT_EXIT=1 FAKE_XWIN_EXIT=1 run_status "$CHECK" --full
expect_status "a failure in the preflight lane and the Windows lane fails the run" 1
expect_output "the preflight's failure is named" "FAIL fmt"
expect_output "and the Windows lane's" "FAIL windows-clippy"
expect_true "both are among the failed stages" \
    'grep -q "^   fmt exit 1" <<< "$output" && grep -q "^   windows-clippy exit 1" <<< "$output"'
expect_true "every other stage still ran" 'grep -q "ok   tests" <<< "$output" && grep -q "ok   windows-lib" <<< "$output" && grep -q "ok   fuzz-check" <<< "$output"'
expect_true "and a failed run leaves no stamp" '! grep -q "green stamp" <<< "$output"'

rm -f "$CALLS"
RC_CHECK_WINDOWS=parallel RC_MEMINFO="$SCRATCH/meminfo-low" run_status "$CHECK" --full
expect_status "without RC_MIN_FREE_MB available the run still passes" 0
expect_output "it says why the Windows lane waits" "the windows lane runs after the tests: 0 MiB available"
expect_true "the fuzz stage still runs, with the build jobs" 'grep -q "start fuzz --check jobs 2$" "$CALLS"'
expect_true "and runs it after the tests" '! before "$(at start windows-clippy)" "$(at end tests)"'

RC_CHECK_WINDOWS=both run_status "$CHECK" --full
expect_status "an RC_CHECK_WINDOWS other than serial or parallel is refused" 2
expect_output "and named" "RC_CHECK_WINDOWS must be serial or parallel, not 'both'"

rm -f "$CALLS"
run_status "$CHECK" --preflight
expect_status "--preflight alone passes" 0
expect_true "and compiles nothing" '! grep -qE "start (clippy|tests|windows|fuzz)" "$CALLS"'
expect_true "its summary holds the preflight's stages" '[[ "$(stages)" == "fmt syntax "* && "$(stages)" != *clippy* ]]'

archive_log() { cat "$(sed -n 's/^    logs: //p' <<< "$output")/archive-jobs.log"; }
expect_true "a finished job that is not archived fails it" '[[ "$(archive_log)" == *"archive-jobs --check" ]]'
RC_ARCHIVE_DUE_OK=1 run_status "$CHECK" --preflight
expect_true "in the release chain it is only named" '[[ "$(archive_log)" == *"archive-jobs --check --due-ok" ]]'

expect_true "its stages run side by side" 'before "$(at start longest)" "$(at end fmt)"'

rm -f "$CALLS"
RC_JOBS=1 run_status "$CHECK" --preflight
expect_true "the longest script test starts first" 'before "$(at start longest)" "$(at start passes)"'

# fmt fails last of the two and is the first of them all the same.
FAKE_FMT_EXIT=1 FAKE_TEST_EXIT=3 run_status "$CHECK" --preflight
expect_status "a failing stage fails --preflight" 1
expect "the failures are listed in the stages' order" "fmt script-tests " \
    "$(sed -n 's/^   \([a-z-]*\) exit .*/\1/p' <<< "$output" | tr '\n' ' ')"
expect_output "with the failing script test's name" "!! scripts/tests/passes.sh failed (exit 3)"
expect "every stage ran, its output in the stages' order as well" "$(stages)" \
    "$(sed -n 's/^--> //p' <<< "$output" | tr '\n' ' ')"
expect_output "the last one among them" "ok   symbol-font"

FAKE_KILL=1 run_status "$CHECK" --preflight
expect_status "a stage that is killed fails the run" 1
expect_output "and is named with its exit" "exit 137"

FAKE_HANG=1 "$CHECK" --preflight > /dev/null 2>&1 &
running=$!
for _ in {1..100}; do [[ ! -s "$SCRATCH/hanging" ]] || break; sleep 0.1; done
kill "$running"
wait "$running" 2> /dev/null || true
for _ in {1..20}; do kill -0 "$(cat "$SCRATCH/hanging")" 2> /dev/null || break; sleep 0.1; done
expect_true "a --preflight that is ended leaves no stage running" \
    '! kill -0 "$(cat "$SCRATCH/hanging")" 2> /dev/null'

# --stage <name>: one stage, on the console as well as in its log.
rm -f "$CALLS"
run_status "$CHECK" --stage clippy
expect_status "--stage clippy passes" 0
expect_true "and ran clippy alone" '[[ "$(stages)" == "clippy " ]] && [[ "$(awk '"'"'$2 == "start" { print $3 }'"'"' "$CALLS")" == clippy ]]'
expect_output "its output is on the console" "output of clippy"

FAKE_FMT_EXIT=1 run_status "$CHECK" --stage fmt
expect_status "a failing stage fails --stage" 1
expect_output "named in the summary" "FAIL fmt"

RC_FUZZ_TOOLCHAIN=not-installed run_status "$CHECK" --stage fuzz-check
expect_status "a stage asked for by name that would be skipped fails" 1
expect_output "and says why" "(skipped, but asked for by name)"

run_status "$CHECK" --stage no-such-stage
expect_status "an unknown stage is exit 2" 2
expect_output "and named" "no stage 'no-such-stage' ran"
run_status "$CHECK" --stage 'clippy|tests'
expect_status "a name that is no stage name is the usage" 2

# The lock: held elsewhere, a preflight stage still runs and a compiling one waits for it.
flock "$SCRATCH/build.lock" sleep 4 &
holder=$!
sleep 0.5
run_status "$CHECK" --stage fmt
expect_status "a preflight stage takes no lock" 0
RC_NO_LOCK=0 RC_LOCK_WAIT=1 run_status "$CHECK" --stage tests
expect_status "a compiling one waits for the lock" 199
wait "$holder" || true

# The CI runs the gate's own stages: every --stage of ci.yml is one this check.sh has, and the
# commands those stages hold are not written out there again.
WORKFLOW="$ROOT/.github/workflows/ci.yml"
if [[ -f "$WORKFLOW" ]]; then
    named="$(sed -n 's/.*scripts\/check\.sh --stage \([a-z0-9-]*\).*/\1/p' "$WORKFLOW" | sort -u | tr '\n' ' ')"
    expect "ci.yml runs clippy, the tests and wasm32-clippy through check.sh --stage" \
        "clippy tests wasm32-clippy " "$named"
    for name in $named; do
        run_status "$CHECK" --stage "$name"
        expect_status "check.sh has the stage $name" 0
    done
    expect "ci.yml writes out no clippy over the workspace, nextest run or wasm32 clippy of its own" "" \
        "$(grep -nE 'cargo clippy --locked --workspace --all-targets|cargo nextest run|wasm32-unknown-unknown "\$\{packages' "$WORKFLOW" || true)"
else
    echo "skip .github/workflows/ci.yml is not in this tree"
fi

finish_tests check
