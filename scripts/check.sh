#!/usr/bin/env bash
#
# The checks of the repository, one mode per occasion. Every stage runs even after another one
# failed; the summary lists them all and the run ends with `REAL EXIT: <n>`, and with
# `==> all requested checks passed` only when every stage was green.
#
# Usage:
#   scripts/check.sh --preflight   # compiles nothing: cargo fmt --check, bash -n, shellcheck
#                                  # (at the pinned version), actionlint over the workflows
#                                  # (likewise), the script tests, gitleaks,
#                                  # git diff --check, the job layout, the file length,
#                                  # cargo deny --offline check, the migration pins
#                                  # (migration-pin.sh --check: also against development),
#                                  # set-version.sh --check, check-sdk-templates.sh and
#                                  # the --check form of every generator in
#                                  # scripts/lib/generators.sh (licences, MCP coverage,
#                                  # keyboard, settings and contract reference, plugin
#                                  # manifests, symbol font; scripts/regen.sh writes
#                                  # them); no lock. Five stages at a time, the summary
#                                  # and the output in the stages' order all the same
#   scripts/check.sh --rust        # clippy over the workspace (-D warnings), every test
#                                  # (--no-fail-fast: every failing test is named), and clippy
#                                  # for wasm32-unknown-unknown over the plugins and the crates
#                                  # they share (lib only, in target/lanes/wasm32)
#   scripts/check.sh --windows     # cargo xwin clippy for x86_64-pc-windows-msvc (-D warnings),
#                                  # all targets, then the libraries alone with the features
#                                  # they ship with; in target/lanes/windows
#   scripts/check.sh --full        # all three (also the default without a mode), and after the
#                                  # Windows lane's stages `fuzz-check`: scripts/fuzz.sh --check, the fuzz
#                                  # targets of fuzz/ type-checked on their pinned nightly, not
#                                  # built or run (RC-110-33, RC-120-36; the build and the runs
#                                  # are scripts/nightly.sh's); a skip, named, on a machine
#                                  # without that nightly or cargo-fuzz. Also `outdated`
#                                  # (scripts/outdated.sh, RC-120-68): direct dependencies with
#                                  # a newer major version, a `warn` line and never a failure
#   scripts/check.sh --stage <name> # one stage of the modes above by its summary name (clippy,
#                                  # tests, wasm32-clippy, fmt, actionlint, ...), its output on
#                                  # the console as well as in its log; the lock only for a
#                                  # compiling one. A skip is a failure here, an unknown name
#                                  # exit 2. ci.yml runs clippy, tests and wasm32-clippy this
#                                  # way, so the local gate and the CI run one command (RC-120-37)
#
# --full runs the preflight as a lane beside `clippy` and the tests (it needs neither the lock
# nor much CPU), and the Windows lane beside `tests` as well (RC-120-36, the default
# RC_CHECK_WINDOWS=parallel: 288 s against 536 s serial, 27 GiB still free at the lowest): it has a
# target directory of its own, but the memory of a second build. The lane starts only while
# RC_MIN_FREE_MB (scripts/lib/lock.sh) is available, else it runs after the tests, as it always
# does with RC_CHECK_WINDOWS=serial. `fuzz-check` is that lane's last stage (RC-130-42), beside the
# tests with RC_CLIPPY_JOBS jobs, after them with RC_JOBS. One summary either way, in the stages'
# order, with the wall time and the lowest MemAvailable the run saw (scripts/lib/stages.sh).
#
# A green --full on a clean tree leaves a stamp, HEAD's commit in `$(git rev-parse --git-path
# rc-check-full)` of that checkout (per worktree); `scripts/worktree.sh finish` warns when the
# branch it merges has none for its tip. The tests run in nextest's profile NEXTEST_PROFILE
# (nextest's own variable; the nightly run, scripts/nightly.sh, sets `ci`, .config/nextest.toml).
#
# A tool a preflight stage needs (shellcheck, actionlint, gitleaks, cargo-deny) that is not
# installed, or a ShellCheck or actionlint other than the version scripts/lib/tool-versions.sh
# pins, is a visible skip under
# --preflight and a failure under --full, the gate. ~/.local/bin, where the pinned ShellCheck is
# installed, is put on PATH here (rc_user_tools_path), whatever the caller's shell had.
#
# RC_ARCHIVE_DUE_OK=1 names finished job files that are not archived yet without failing: the
# release chain sets it for its preflight, its archive-jobs step moves them (RC-130-71).
#
# Logs: one directory per run, $RC_CHECK_LOGS/<time>-<pid>/ (default RC_CHECK_LOGS is
# /tmp/claude-<uid>/check-<checkout>), one log per stage plus `failures` and `summary`.
# Parallelism: scripts/lib/jobs.sh (RC_JOBS, RC_CLIPPY_JOBS, RC_TEST_THREADS); RC_CHECK_WINDOWS
# above. The compiling modes take the build lock (scripts/lib/lock.sh) - never wrap this script
# in flock.
# shellcheck disable=SC2317,SC2329  # the stage functions are called through stage(), not directly
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
WINDOWS_TARGET="x86_64-pc-windows-msvc"
LIMIT=500

usage() {
    echo "usage: scripts/check.sh [--preflight|--rust|--windows|--full|--stage <name>]" >&2
    exit 2
}

mode="${1:---full}"
# The one stage of --stage; empty for every other mode (scripts/lib/stages.sh reads it).
only_stage=""
case "$mode" in
    --preflight | --rust | --windows | --full) [[ $# -le 1 ]] || usage ;;
    --stage)
        [[ $# -eq 2 && "$2" =~ ^[a-z0-9][a-z0-9-]*$ ]] || usage
        only_stage="$2"
        ;;
    -h | --help) rc_help_from_header "$0"; exit 0 ;;
    *) usage ;;
esac

# The phase a stage of --stage belongs to: the compiling ones by name, every other one is the
# preflight's (its generators' names come from scripts/lib/generators.sh).
stage_phase() {
    case "$1" in
        clippy | tests | wasm32-clippy) echo rust ;;
        windows-clippy | windows-lib) echo windows ;;
        fuzz-check) echo fuzz_check ;;
        *) echo preflight ;;
    esac
}
phase=""
[[ -z "$only_stage" ]] || phase="$(stage_phase "$only_stage")"
WINDOWS_LANE="${RC_CHECK_WINDOWS:-parallel}"
case "$WINDOWS_LANE" in
    serial | parallel) ;;
    *) echo "RC_CHECK_WINDOWS must be serial or parallel, not '$WINDOWS_LANE'" >&2; exit 2 ;;
esac

# shellcheck source=lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=lib/tool-versions.sh
source "$ROOT/scripts/lib/tool-versions.sh"
# shellcheck source=lib/generators.sh
source "$ROOT/scripts/lib/generators.sh"
# The pinned shellcheck of ~/.local/bin, also from a shell started without the profile.
rc_user_tools_path
if [[ "$mode" != --preflight && "$phase" != preflight ]]; then
    # shellcheck source=lib/lock.sh
    source "$ROOT/scripts/lib/lock.sh"
    rc_take_lock "$@"
fi
cd "$ROOT"

LOGS="$(rc_log_dir RC_CHECK_LOGS "check-$(basename "$ROOT")")"
mkdir -p "$LOGS"
# shellcheck source=lib/stages.sh
source "$ROOT/scripts/lib/stages.sh"
trap rc_stages_cleanup EXIT
started_at="$(date +%s)"
echo "==> scripts/check.sh $mode${only_stage:+ $only_stage} in $ROOT (jobs $JOBS, clippy jobs $CLIPPY_JOBS, test threads $TEST_THREADS)"
echo "    logs: $LOGS"

# The commit a green --full may stamp: HEAD, when the tree is clean as the run starts.
stamp_head=""
if [[ "$mode" == --full ]] && git rev-parse -q --verify HEAD > /dev/null \
    && [[ -z "$(git status --porcelain)" ]]; then
    stamp_head="$(git rev-parse HEAD)"
fi

# Every shell script of the repository, NUL-separated: the shipped shell integration of rc-term
# (crates/rc-term/src/integration/bash.sh) among them.
shell_scripts() {
    find scripts .claude/hooks crates -path '*/target' -prune -o -type f -name '*.sh' -print0 2> /dev/null
}

syntax() {
    local file status=0
    while IFS= read -r -d '' file; do
        bash -n "$file" || status=1
    done < <(shell_scripts)
    while IFS= read -r -d '' file; do
        python3 -c 'import ast, sys; ast.parse(open(sys.argv[1], encoding="utf-8").read(), sys.argv[1])' \
            "$file" || status=1
    done < <(find scripts .claude/hooks -type f -name '*.py' -print0 2> /dev/null)
    return "$status"
}

run_shellcheck() {
    local files=()
    while IFS= read -r -d '' file; do files+=("$file"); done < <(shell_scripts)
    shellcheck -x -P SCRIPTDIR "${files[@]}"
}

# The script tests, RC_JOBS at a time (RC-110-33; 32 s one after the other): each works in a
# scratch directory of its own, its output and exit kept per test in the run's log directory and
# printed here in the tests' order once all have ended. The one that takes longest by far starts
# first, so nothing waits for it at the end (RC-130-42).
script_tests() {
    local test name status=0 out="$LOGS/script-tests" longest=scripts/tests/release-pipeline.sh
    mkdir -p "$out"
    # shellcheck disable=SC2016  # $1 and $2 are the inner shell's
    {
        [[ ! -e "$longest" ]] || printf '%s\0' "$longest"
        for test in scripts/tests/*.sh; do
            [[ "$test" == "$longest" ]] || printf '%s\0' "$test"
        done
    } | xargs -0 -r -P "$JOBS" -I '{}' bash -c '
        name="$(basename "$1" .sh)"
        bash "$1" > "$2/$name.log" 2>&1
        echo "$?" > "$2/$name.exit"' _ '{}' "$out" || true
    for test in scripts/tests/*.sh; do
        [[ -e "$test" ]] || continue
        name="$(basename "$test" .sh)"
        echo "==> $test"
        cat "$out/$name.log" 2> /dev/null || true
        if [[ "$(cat "$out/$name.exit" 2> /dev/null)" != 0 ]]; then
            echo "!! $test failed (exit $(cat "$out/$name.exit" 2> /dev/null || echo "not run"))"
            status=1
        fi
    done
    return "$status"
}

# gitleaks over the tracked and the new (not ignored) files of the working tree, copied out and
# scanned from inside so that .gitleaks.toml applies and target/ is never read.
secret_scan() {
    local scanner="$1" copy status=0
    copy="$(mktemp -d)"
    git ls-files -z --cached --others --exclude-standard \
        | tar --null --ignore-failed-read -T - -cf - 2> /dev/null | tar -xf - -C "$copy" || status=$?
    if [[ "$status" -ne 0 || -z "$(find "$copy" -type f -print -quit)" ]]; then
        echo "!! copying the working tree for the scan failed (exit $status); nothing was scanned"
        rm -rf "$copy"
        return 1
    fi
    (cd "$copy" && "$scanner" dir . --no-banner --redact --exit-code 1) || status=$?
    rm -rf "$copy"
    [[ "$status" -eq 0 ]] || echo "!! a real secret is removed at the source; a fixture gets an entry in .gitleaks.toml"
    return "$status"
}

# Whitespace errors in the working tree against HEAD, or against the empty tree before the first
# commit, new files included. The new files are marked intent-to-add in a copy of the index, so
# the real one is never touched.
diff_check() {
    local base index status=0
    base="$(git rev-parse -q --verify HEAD || git hash-object -t tree /dev/null)"
    index="$(mktemp -u)"
    cp "$(git rev-parse --git-path index)" "$index" 2> /dev/null || true
    GIT_INDEX_FILE="$index" git add -A -N . || status=$?
    [[ "$status" -ne 0 ]] || GIT_INDEX_FILE="$index" git diff --check "$base" || status=$?
    rm -f "$index"
    return "$status"
}

# The 500-line rule for Rust sources and scripts, without compiling: the same rule as
# crates/rcommander/tests/repo_lints/file_length.rs, whose lists are empty. It reads the
# plugins and the SDK too, so a wave agent who compiles nothing still sees a long plugin file.
file_length() {
    local long
    # One `wc` over all files, not one per file (RC-110-33; 6 s before): its lines are
    # `<count> <path>`, and `total` once per batch of xargs.
    long="$(find crates plugins sdk scripts -path '*/target' -prune -o -type f \
        \( -name '*.rs' -o -name '*.sh' -o -name '*.py' \) -print0 2> /dev/null \
        | xargs -0 -r wc -l \
        | awk -v limit="$LIMIT" '{
            count = $1
            sub(/^ *[0-9]+ /, "")
            if ($0 != "total" && count > limit) print $0 ": " count " lines (limit " limit "; split it)"
        }')"
    [[ -z "$long" ]] && return 0
    printf '%s\n' "$long"
    return 1
}

# The installed ShellCheck's version; scripts/lib/tool-versions.sh pins one, since another
# version reads the scripts differently.
shellcheck_version() {
    shellcheck --version | sed -n 's/^version: //p'
}

# The installed actionlint's version, its first line (RC-120-35).
actionlint_version() {
    actionlint --version | sed -n '1p'
}

preflight() {
    echo "==> preflight"
    # Alone it runs five stages at a time (RC-130-42; 151 s one after the other, 67 of them one
    # script test's), so the longest, script-tests, starts with the first ones. As --full's lane it
    # stays one after the other: the Rust stages beside it take far longer.
    [[ "$mode" != --preflight ]] || rc_beside_limit=5
    rc_beside stage fmt cargo fmt --all --check
    rc_beside stage syntax syntax
    if command -v shellcheck > /dev/null 2>&1; then
        rc_beside stage shellcheck run_shellcheck
        local found
        found="$(shellcheck_version)"
        [[ "$found" == "$RC_SHELLCHECK_VERSION" ]] || rc_beside missing shellcheck-version \
            "$found installed, $RC_SHELLCHECK_VERSION pinned (docs/development.md)"
    else
        rc_beside missing shellcheck "not installed (docs/development.md)"
    fi
    # The workflows' `run:` blocks, through the same shellcheck (RC-120-35).
    if command -v actionlint > /dev/null 2>&1; then
        rc_beside stage actionlint actionlint
        local linter
        linter="$(actionlint_version)"
        [[ "$linter" == "$RC_ACTIONLINT_VERSION" ]] || rc_beside missing actionlint-version \
            "$linter installed, $RC_ACTIONLINT_VERSION pinned (docs/development.md)"
    else
        rc_beside missing actionlint "not installed (docs/development.md)"
    fi
    rc_beside stage script-tests script_tests
    local scanner
    scanner="${GITLEAKS:-$(command -v gitleaks || true)}"
    if [[ -n "$scanner" ]]; then
        rc_beside stage gitleaks secret_scan "$scanner"
    else
        rc_beside missing gitleaks "not installed (docs/development.md)"
    fi
    rc_beside stage diff-check diff_check
    if [[ -x scripts/archive-jobs.sh ]]; then
        local -a due_ok=()
        [[ "${RC_ARCHIVE_DUE_OK:-0}" == 1 ]] && due_ok=(--due-ok)
        rc_beside stage archive-jobs scripts/archive-jobs.sh --check "${due_ok[@]}"
    else
        rc_beside skip archive-jobs "scripts/archive-jobs.sh is missing"
    fi
    rc_beside stage file-length file_length
    if cargo deny --version > /dev/null 2>&1; then
        rc_beside stage deny cargo deny --offline check
    else
        rc_beside missing deny "cargo-deny is not installed (docs/development.md)"
    fi
    rc_beside stage migration-pins scripts/migration-pin.sh --check
    rc_beside stage version scripts/set-version.sh --check
    rc_beside stage sdk-templates scripts/check-sdk-templates.sh
    # The generated files' --check forms: the rows of scripts/lib/generators.sh, regen.sh's list.
    local row arguments
    for row in "${RC_GENERATORS[@]}"; do
        rc_generator_fields "$row"
        read -r -a arguments <<< "$gen_check"
        rc_beside stage "$gen_name" "$gen_script" "${arguments[@]}"
    done
    # Asks crates.io, so not under --preflight alone, which needs no network.
    [[ "$mode" == --preflight ]] || rc_beside advise outdated scripts/outdated.sh
    rc_beside_join
}

rust() {
    echo "==> rust"
    stage clippy env CARGO_BUILD_JOBS="$CLIPPY_JOBS" \
        cargo clippy --locked --workspace --all-targets -j "$CLIPPY_JOBS" -- -D warnings
    [[ "$mode" != --full ]] || windows_beside
    stage tests env CARGO_BUILD_JOBS="$JOBS" \
        cargo nextest run --locked --workspace --no-fail-fast --test-threads "$TEST_THREADS"
    stage wasm32-clippy wasm_clippy
}

# The guest code (`cfg(target_arch = "wasm32")`, src/guest.rs) of the plugins and the SDK's
# examples, and the crates they share, for the target they ship on: nothing else here compiles it.
# Lib only; the tests run natively.
wasm_clippy() {
    local packages=(-p rc-plugin-types -p rc-plugin-text -p rc-plugin-kit -p rc-plugin-api) manifest
    for manifest in plugins/*/Cargo.toml sdk/examples/*/Cargo.toml; do
        [[ -e "$manifest" ]] || continue
        packages+=(-p "$(sed -n '/^name = /{s/^name = "\(.*\)"/\1/p;q}' "$manifest")")
    done
    env CARGO_BUILD_JOBS="$CLIPPY_JOBS" CARGO_TARGET_DIR="$ROOT/target/lanes/wasm32" \
        cargo clippy --locked --target wasm32-unknown-unknown "${packages[@]}" -j "$CLIPPY_JOBS" \
        -- -D warnings
}

windows() {
    echo "==> windows"
    if ! cargo xwin --version > /dev/null 2>&1; then
        fail_stage windows-clippy "cargo-xwin is not installed (docs/development.md)"
        return 0
    fi
    stage windows-clippy env CARGO_BUILD_JOBS="$CLIPPY_JOBS" CARGO_TARGET_DIR="$ROOT/target/lanes/windows" \
        cargo xwin clippy --locked --target "$WINDOWS_TARGET" --workspace --all-targets \
        -j "$CLIPPY_JOBS" -- -D warnings
    # `--all-targets` builds the tests, which switches on the dev-dependencies' features
    # (`test-support`, `testkit`, `memory`, ...) in every library; the libraries as they ship are
    # linted only by this second run.
    stage windows-lib env CARGO_BUILD_JOBS="$CLIPPY_JOBS" CARGO_TARGET_DIR="$ROOT/target/lanes/windows" \
        cargo xwin clippy --locked --target "$WINDOWS_TARGET" --workspace -j "$CLIPPY_JOBS" \
        -- -D warnings
}

# The Windows lane and, at its end, the fuzz targets' check, which is the summary's last part.
windows_and_fuzz() {
    LANE=3-windows windows
    LANE=4-fuzz fuzz_check
}

# That lane beside the tests (RC_CHECK_WINDOWS=parallel), when the memory is there for a second
# build; otherwise it runs after them (`windows_after`).
windows_lane=0
windows_beside() {
    [[ "$WINDOWS_LANE" == parallel ]] || return 0
    if rc_memory_enough; then
        echo "==> the windows lane runs beside the tests"
        fuzz_jobs="$CLIPPY_JOBS" rc_lane_start 3-windows windows_and_fuzz
        windows_lane=1
    else
        echo "==> the windows lane runs after the tests: $(rc_memory_available) MiB available," \
            "RC_MIN_FREE_MB=${RC_MIN_FREE_MB:-6144} wanted"
    fi
}

windows_after() {
    if [[ "$windows_lane" -eq 1 ]]; then
        rc_lane_join 3-windows
    else
        windows_and_fuzz
    fi
}

# The fuzz targets, type-checked only (RC-110-33, RC-120-36): fuzz/ is a workspace of its own on
# a pinned nightly, which neither clippy nor the tests compile, so a parser's changed signature
# broke a target unseen until the nightly run. `cargo fuzz check` finds that without the
# release build, the sanitizer and the links of `--build`. A machine without the nightly or
# cargo-fuzz skips the stage, and the skip counts as every other one does: the run stays green
# and says so, a --full leaves no stamp. The directory is fuzz.sh's own (target/fuzz/build). Beside
# the tests it gets the Windows lane's CLIPPY_JOBS, on its own the build jobs (fuzz_jobs).
fuzz_jobs="$JOBS"
fuzz_check() {
    echo "==> fuzz"
    local toolchain="${RC_FUZZ_TOOLCHAIN:-$RC_FUZZ_NIGHTLY}"
    if [[ "$(rustup toolchain list 2> /dev/null)" == *"$toolchain"* ]] \
        && cargo "+$toolchain" fuzz --version > /dev/null 2>&1; then
        stage fuzz-check env RC_JOBS="$fuzz_jobs" scripts/fuzz.sh --check
    else
        skip fuzz-check "$toolchain or cargo-fuzz is not installed (docs/development.md)"
    fi
}

# The stamp of a green --full, for scripts/worktree.sh finish: only when the tree was clean from
# the start, HEAD is the commit it started on and nothing changed the tree on the way.
write_stamp() {
    local file
    if [[ -z "$stamp_head" ]]; then
        echo "    no green stamp: the tree had uncommitted changes when the run started"
        return 0
    fi
    if [[ "$(git rev-parse HEAD)" != "$stamp_head" || -n "$(git status --porcelain)" ]]; then
        echo "    no green stamp: HEAD or the tree changed during the run"
        return 0
    fi
    file="$(git rev-parse --path-format=absolute --git-path rc-check-full)"
    printf '%s %s %s\n' "$stamp_head" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$LOGS" > "$file"
    echo "    green stamp for ${stamp_head:0:12} in $file"
}

[[ "$mode" == --preflight ]] || rc_memory_watch_start
case "$mode" in
    --preflight) preflight ;;
    --rust) rust ;;
    --windows) windows ;;
    --full)
        rc_lane_start 1-preflight preflight
        LANE=2-rust rust
        rc_lane_join 1-preflight
        windows_after
        ;;
    --stage) "$phase" ;;
esac
rc_memory_watch_stop

echo
echo "==> summary ($mode${only_stage:+ $only_stage})"
rc_summary "$started_at"
if [[ -n "$only_stage" ]] && ! grep -qE "^  (ok|FAIL|skip|warn) +$only_stage( |$)" "$LOGS/summary"; then
    echo "!! no stage '$only_stage' ran: the names are the summary's of --full (scripts/check.sh --help)"
    echo "REAL EXIT: 2"
    exit 2
fi
failed=0
[[ ! -s "$LOGS/failures" ]] || failed=1
skipped="$(rc_skipped)"
if [[ "$failed" -eq 0 ]]; then
    [[ "$skipped" -eq 0 ]] || echo "    $skipped stage(s) skipped, see above"
    [[ "$mode" != --full || "$skipped" -ne 0 ]] || write_stamp
    echo "==> all requested checks passed"
else
    echo "!! failed stages (logs in $LOGS):"
    sed 's/^/   /' "$LOGS/failures"
fi
echo "REAL EXIT: $failed"
exit "$failed"
