#!/usr/bin/env bash
#
# scripts/public-ci.sh without the network (RC-100-31): a scratch repository with the script and
# its libraries, a stand-in scripts/export-public.sh that commits onto the ci/ branch of a local
# "public" clone and pushes it to a bare origin, and a stand-in `gh` on PATH that answers from
# files and moves the clock the limits are read on. Checked: the platform names and their runner
# images, the export's arguments for a local branch and for a ci/ name, the dispatch with the
# images still to run, a green run recorded per image and tree with its branch deleted, a second
# call for the same tree running nothing, a red run and a red job ending the wait with the branch
# kept and nothing recorded, no run within the timeout, `gh auth status` timing out (retried,
# exit 1) apart from gh not signed in or somebody else's (exit 2), a run of the same tree another call
# started waited for instead of exported again (and when not), a run whose jobs never got a runner
# started again until they run, up to a number or a ceiling in hours (RC-110-32, RC-130-07), which
# job counts as one of those, the Release run of a tag watched the same way, a red run started again by hand waited for by the
# next call (RC-120-50), a wrong platform and a wrong ref.
#
# Pure bash and git, with jq for the job lists; a few seconds.
#
#   scripts/tests/public-ci.sh
# shellcheck disable=SC2016,SC2034  # the conditions are single-quoted on purpose: expect_true
# evaluates them, and reads the variables they name
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
TREE="$SCRATCH/repo"
PUBLIC="$SCRATCH/public"
ORIGIN="$SCRATCH/origin.git"
FAKE="$SCRATCH/fake"
BIN="$SCRATCH/bin"

# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=../lib/public-ci.sh
source "$ROOT/scripts/lib/public-ci.sh"

git_quiet() { git -c user.name=test -c user.email=test@example.invalid -c init.defaultBranch=main "$@"; }

mkdir -p "$TREE/scripts/lib" "$FAKE" "$BIN"
cp "$ROOT/scripts/public-ci.sh" "$TREE/scripts/"
printf '%s\n' '#!/usr/bin/env bash' 'echo "$*" >> "$RC_FAKE/ci-log.log"' > "$TREE/scripts/ci-log.sh"
cp "$ROOT/scripts/lib/public-ci.sh" "$ROOT/scripts/lib/workspace-version.sh" "$ROOT/scripts/lib/common.sh" \
    "$ROOT/scripts/lib/release-tag.sh" "$ROOT/scripts/lib/public-identity.sh" "$TREE/scripts/lib/"
cat > "$TREE/scripts/export-public.sh" << 'SH'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$RC_FAKE/export.log"
branch=""
while [[ $# -gt 0 ]]; do
    case "$1" in --branch) branch="$2"; shift 2 ;; *) shift ;; esac
done
git -C "$RC_PUBLIC_DIR" checkout -q -B "$branch"
git -C "$RC_PUBLIC_DIR" -c user.name=test -c user.email=test@example.invalid commit -q --allow-empty -m "export [skip ci]"
git -C "$RC_PUBLIC_DIR" push -q --force origin "$branch"
SH
printf '%s\n' '[workspace]' '' '[workspace.package]' 'version = "0.9.0-rc.1"' > "$TREE/Cargo.toml"
chmod +x "$TREE"/scripts/*.sh
git_quiet init -q "$TREE"
git_quiet -C "$TREE" add -A
git_quiet -C "$TREE" commit -qm tree
git_quiet -C "$TREE" branch integration/0.9-w1
git_quiet init -q --bare "$ORIGIN"
git_quiet clone -q "$ORIGIN" "$PUBLIC" 2> /dev/null
git_quiet -C "$PUBLIC" commit -q --allow-empty -m first
git_quiet -C "$PUBLIC" push -q origin HEAD:main

# The stand-in gh: `run list` prints $RC_FAKE/runs (already in the --jq shape), moves the
# clock by FAKE_TICK (10) seconds and then puts $RC_FAKE/runs.next, when there, in its place, its
# arguments in list.log; `run view <id> --json jobs` answers its --jq from $RC_FAKE/jobs-<id>.json
# when there, else prints $RC_FAKE/jobs-<id>, and fails once for $RC_FAKE/view-fails; `workflow run` is noted in dispatch.log; `run rerun
# <id>` fails while $RC_FAKE/refuse is there, else is noted in rerun.log, moves the next file of
# $RC_FAKE/attempts, when there, to runs (its jobs, <file>.json, to jobs-<id>.json) and puts $RC_FAKE/runs.rerun and jobs-<id>.rerun, when there, in
# the place of runs and jobs-<id> (else the run stays as it was).
cat > "$BIN/gh" << 'SH'
#!/usr/bin/env bash
case "$1 $2" in
    "auth status")
        [[ -e "$RC_FAKE/auth" ]] || exit 0
        echo "$(( $(cat "$RC_FAKE/auth-calls" 2> /dev/null || echo 0) + 1 ))" > "$RC_FAKE/auth-calls"
        cat "$RC_FAKE/auth" >&2; exit 1 ;;
    "api user")
        login="${FAKE_LOGIN:-degoya}"
        [[ ! -e "$RC_FAKE/login" ]] || { login="$(sed -n 1p "$RC_FAKE/login")"; sed -i 1d "$RC_FAKE/login"; }
        echo "$login" ;;
    "workflow run") echo "$*" >> "$RC_FAKE/dispatch.log" ;;
    "run list")
        echo "$*" >> "$RC_FAKE/list.log"
        echo $(( $(cat "$RC_PUBLIC_CI_CLOCK") + ${FAKE_TICK:-10} )) > "$RC_PUBLIC_CI_CLOCK"
        cat "$RC_FAKE/runs" 2> /dev/null || true
        [[ ! -e "$RC_FAKE/runs.next" ]] || mv "$RC_FAKE/runs.next" "$RC_FAKE/runs" ;;
    "run view")
        [[ ! -e "$RC_FAKE/view-fails" ]] || { rm "$RC_FAKE/view-fails"; exit 1; }
        if [[ -e "$RC_FAKE/jobs-$3.json" ]]; then
            jq -r "${!#}" "$RC_FAKE/jobs-$3.json"
        elif [[ "${!#}" != *queued* ]]; then
            cat "$RC_FAKE/jobs-$3" 2> /dev/null || true
        fi ;;
    "run rerun")
        [[ ! -e "$RC_FAKE/refuse" ]] || { echo "refused" | tee -a "$RC_FAKE/refuse" >&2; exit 1; }
        echo "$*" >> "$RC_FAKE/rerun.log"
        next="$(find "$RC_FAKE/attempts" -type f ! -name '*.json' 2> /dev/null | sort | sed -n 1p)"
        if [[ -n "$next" ]]; then
            mv "$next.json" "$RC_FAKE/jobs-$3.json"
            mv "$next" "$RC_FAKE/runs"
        fi
        [[ ! -e "$RC_FAKE/runs.rerun" ]] || mv "$RC_FAKE/runs.rerun" "$RC_FAKE/runs"
        [[ ! -e "$RC_FAKE/jobs-$3.rerun" ]] || mv "$RC_FAKE/jobs-$3.rerun" "$RC_FAKE/jobs-$3" ;;
    *) echo "unexpected gh $*" >&2; exit 9 ;;
esac
SH
chmod +x "$BIN/gh"

public_ci() {
    echo 0 > "$FAKE/clock"
    rm -f "$FAKE/export.log" "$FAKE/dispatch.log" "$FAKE/ci-log.log" "$FAKE/rerun.log" "$FAKE/list.log"
    run_status env PATH="$BIN:$PATH" RC_FAKE="$FAKE" RC_PUBLIC_DIR="$PUBLIC" RC_PUBLIC_CI_POLL=0 RC_PUBLIC_CI_AUTH_PAUSE=0 \
        RC_PUBLIC_CI_TIMEOUT=60 RC_PUBLIC_CI_CLOCK="$FAKE/clock" "$TREE/scripts/public-ci.sh" "$@"
}
remote_has() { git -C "$ORIGIN" rev-parse --verify --quiet "refs/heads/$1" > /dev/null; }
VERIFIED="$TREE/.git/rc-verified-ci"
TREE_ID="$(git -C "$TREE" rev-parse 'HEAD^{tree}')"

expect "linux is both Ubuntu images" "ubuntu-24.04 ubuntu-24.04-arm" "$(rc_public_ci_images linux | paste -sd' ' -)"
expect "macos both Mac images, a runner image itself" "macos-15 macos-15-intel windows-2025" \
    "$(rc_public_ci_images macos,windows-2025 | paste -sd' ' -)"
expect "the platforms input is a JSON list" '["windows-2025","macos-15"]' "$(rc_public_ci_json windows-2025 macos-15)"

echo "X Timeout trying to log in to github.com account someone (keyring)" > "$FAKE/auth"
public_ci integration/0.9-w1 --platforms windows
expect_status "gh auth status timing out is not finished, not a missing login" 1
expect "and it is tried three times" 3 "$(cat "$FAKE/auth-calls")"
expect_true "and nothing is exported" '[[ ! -e "$FAKE/export.log" ]]'
rm -f "$FAKE/auth-calls"
echo "You are not logged into any GitHub hosts. To log in, run: gh auth login" > "$FAKE/auth"
public_ci integration/0.9-w1 --platforms windows
expect_status "gh not signed in is no usable gh" 2
expect "and it is not tried again" 1 "$(cat "$FAKE/auth-calls")"
rm -f "$FAKE/auth" "$FAKE/auth-calls"
FAKE_LOGIN=somebody public_ci integration/0.9-w1 --platforms windows
expect_status "gh signed in as somebody else is refused (RC-120-98)" 2
expect_output "with both logins" "signed in as 'somebody', but only 'degoya' writes to degoya/rCommander"
expect_true "before an export or a start" '[[ ! -e "$FAKE/export.log" && ! -e "$FAKE/dispatch.log" ]]'

printf '%s\n' "101 completed success https://github.com/x/y/actions/runs/101 CI" > "$FAKE/runs"
public_ci integration/0.9-w1 --platforms windows
expect_status "a green run passes" 0
expect "the branch is exported as ci/ with its slashes flattened, the version without -rc" \
    "0.9.0 --ref $(git -C "$TREE" rev-parse HEAD) --branch ci/integration-0.9-w1 --skip-push-ci" \
    "$(cat "$FAKE/export.log")"
expect_true "ci.yml is started on it for windows-2025" \
    'grep -qF -- "workflow run ci.yml --repo degoya/rCommander --ref ci/integration-0.9-w1 -f platforms=[\"windows-2025\"]" "$FAKE/dispatch.log"'
expect_true "the green is recorded for the tree and the image" 'grep -q "^$TREE_ID windows-2025 " "$VERIFIED"'
expect_true "and the public branch is deleted" '! remote_has ci/integration-0.9-w1'

public_ci integration/0.9-w1 --platforms windows
expect_status "the same tree again" 0
expect_output "is green already" "nothing was run"
expect_true "without an export" '[[ ! -e "$FAKE/export.log" ]]'

printf '%s\n' "102 completed failure https://github.com/x/y/actions/runs/102 CI" > "$FAKE/runs"
public_ci ci/0.9.0 --platforms linux
expect_status "a red run fails" 1
expect_output "and names it" "run 102: failure (https://github.com/x/y/actions/runs/102)"
expect_true "a ci/ name exports HEAD under that name" \
    'grep -qF -- "--ref $(git -C "$TREE" rev-parse HEAD) --branch ci/0.9.0 --skip-push-ci" "$FAKE/export.log"'
expect_true "for both Linux images" \
    'grep -qF -- "platforms=[\"ubuntu-24.04\",\"ubuntu-24.04-arm\"]" "$FAKE/dispatch.log"'
expect_true "its failed jobs are read with ci-log.sh" 'grep -qx "102 --repo degoya/rCommander" "$FAKE/ci-log.log"'
expect_true "the red branch is kept" 'remote_has ci/0.9.0'
expect_true "and nothing is recorded" '! grep -q " ubuntu-24.04 " "$VERIFIED"'

printf '%s\n' "103 in_progress - https://github.com/x/y/actions/runs/103 CI" > "$FAKE/runs"
printf '%s\n' "rust (macos-15): failure (https://github.com/x/y/actions/runs/103/job/7)" > "$FAKE/jobs-103"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a red job ends the wait while its run goes on" 1
expect_output "and names the job" "rust (macos-15): failure"
expect_true "whose run's failures are read" 'grep -qx "103 --repo degoya/rCommander" "$FAKE/ci-log.log"'

: > "$FAKE/runs"
public_ci ci/0.9.0 --platforms macos-15
expect_status "no run within the timeout fails" 1
expect_output "and says so" "no CI run appeared within 60s"
expect_true "with no log to read" '[[ ! -e "$FAKE/ci-log.log" ]]'

# A run of the same tree that another call on this machine started is waited for, not exported
# again (0.10.0: the re-push made GitHub cancel it) - only while its branch still stands on the
# marked commit, the marked images cover the call's and none of its finished runs is red.
MARKER="$PUBLIC/.git/rc-ci-running/ci-0.9.0"
public_head() { git -C "$ORIGIN" rev-parse "refs/heads/$1"; }
mark() { mkdir -p "${MARKER%/*}"; printf '%s\n' "$*" > "$MARKER"; }
expect_true "a run that never appeared leaves no marker" '[[ ! -e "$MARKER" ]]'

mark "$(public_head ci/0.9.0) $TREE_ID macos-15-intel windows-2025"
printf '%s\n' "104 completed success https://github.com/x/y/actions/runs/104 CI" > "$FAKE/runs"
public_ci ci/0.9.0 --platforms macos-15-intel
expect_status "a run of the same tree started by another call is waited for" 0
expect_output "saying so" "waiting for it instead of exporting again"
expect_true "without an export" '[[ ! -e "$FAKE/export.log" ]]'
expect_true "or a dispatch" '[[ ! -e "$FAKE/dispatch.log" ]]'
expect_true "its green is recorded" 'grep -q "^$TREE_ID macos-15-intel " "$VERIFIED"'
expect_true "the branch goes" '! remote_has ci/0.9.0'
expect_true "and the marker" '[[ ! -e "$MARKER" ]]'

printf '%s\n' "105 completed failure https://github.com/x/y/actions/runs/105 CI" > "$FAKE/runs"
git -C "$PUBLIC" push -q origin HEAD:refs/heads/ci/0.9.0
mark "$(public_head ci/0.9.0) $TREE_ID macos-15-intel"
public_ci ci/0.9.0 --platforms macos-15
expect_true "a run for other images: exported" '[[ -e "$FAKE/export.log" ]]'
expect_true "and the new run marked" 'grep -q "^$(public_head ci/0.9.0) $TREE_ID macos-15$" "$MARKER"'

mark "$(public_head ci/0.9.0) 0123456789abcdef ubuntu-24.04"
public_ci ci/0.9.0 --platforms ubuntu-24.04
expect_true "a run of another tree: exported" '[[ -e "$FAKE/export.log" ]]'

mark "0000000000000000000000000000000000000000 $TREE_ID ubuntu-24.04"
public_ci ci/0.9.0 --platforms ubuntu-24.04
expect_true "a branch moved on since: exported" '[[ -e "$FAKE/export.log" ]]'

mark "$(public_head ci/0.9.0) $TREE_ID ubuntu-24.04"
public_ci ci/0.9.0 --platforms ubuntu-24.04
expect_true "a run already red: exported again" '[[ -e "$FAKE/export.log" ]]'

# RC-110-32: a job GitHub cancelled without a single step never got a runner (macOS, after 15
# minutes in the queue). Its run is started again once it has ended; a job that failed, or
# was cancelled while it ran, is red as before.
url=https://github.com/x/y/actions/runs
starved="no-runner: rust (macos-15), macos-package (aarch64)"
printf '%s\n' "106 completed cancelled $url/106 CI" > "$FAKE/runs"
printf '%s\n' "106 completed success $url/106 CI" > "$FAKE/runs.rerun"
printf '%s\n' "$starved" > "$FAKE/jobs-106"
: > "$FAKE/jobs-106.rerun"
public_ci ci/0.9.0 --platforms ubuntu-24.04-arm
expect_status "a run whose jobs never got a runner, green when run again" 0
expect "is started again once, its failed jobs only" "run rerun 106 --repo degoya/rCommander --failed" "$(cat "$FAKE/rerun.log")"
expect_output "saying which jobs" "rust (macos-15), macos-package (aarch64) never got a runner; started again: restart 1, 0 min after"
expect_true "its green is recorded" 'grep -q "^$TREE_ID ubuntu-24.04-arm " "$VERIFIED"'

printf '%s\n' "107 completed cancelled $url/107 CI" > "$FAKE/runs"
printf '%s\n' "$starved" > "$FAKE/jobs-107"
RC_PUBLIC_CI_RERUNS=1 public_ci ci/0.9.0 --platforms macos-15
expect_status "an explicit number limits the restarts: red after it" 1
expect "after one new start, not two" 1 "$(wc -l < "$FAKE/rerun.log")"
expect_output "named as that" "run 107: cancelled ($url/107); rust (macos-15), macos-package (aarch64) never got a runner; not started again, RC_PUBLIC_CI_RERUNS is 1"
expect_true "the branch is kept" 'remote_has ci/0.9.0'
expect_true "and nothing is recorded" '! grep -q " macos-15 " "$VERIFIED"'

printf '%s\n' "108 in_progress - $url/108 CI" > "$FAKE/runs"
printf '%s\n' "108 completed failure $url/108 CI" > "$FAKE/runs.next"
printf '%s\n' "108 completed success $url/108 CI" > "$FAKE/runs.rerun"
printf '%s\n' "$starved" > "$FAKE/jobs-108"
: > "$FAKE/jobs-108.rerun"
public_ci ci/0.9.0 --platforms ubuntu-24.04
expect_status "a job without a runner in a run still going is waited out, then started again" 0
expect "once the run has ended" 1 "$(wc -l < "$FAKE/rerun.log")"

printf '%s\n' "109 in_progress - $url/109 CI" > "$FAKE/runs"
printf '%s\n' "rust (windows-2025): failure ($url/109/job/3)" > "$FAKE/jobs-109"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a job that failed is red at once, as before" 1
expect_true "and nothing is started again" '[[ ! -e "$FAKE/rerun.log" ]]'

printf '%s\n' "110 completed cancelled $url/110 CI" > "$FAKE/runs"
printf '%s\n' "$starved" > "$FAKE/jobs-110"
RC_PUBLIC_CI_RERUNS=0 public_ci ci/0.9.0 --platforms macos-15
expect_status "RC_PUBLIC_CI_RERUNS=0: red at once" 1
expect_true "nothing is started again" '[[ ! -e "$FAKE/rerun.log" ]]'

# RC-120-50: that red run started again by hand (`gh run rerun 110 --failed`) and the script
# called anew, as the release chain's --resume does: the marker of the red call still stands, so
# the attempt is waited for - no export, no second run.
printf '%s\n' "110 in_progress - $url/110 CI" > "$FAKE/runs"
printf '%s\n' "110 completed success $url/110 CI" > "$FAKE/runs.next"
: > "$FAKE/jobs-110"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a red run started again by hand, green now" 0
expect_output "is waited for" "waiting for it instead of exporting again"
expect_true "without an export" '[[ ! -e "$FAKE/export.log" ]]'
expect_true "a dispatch" '[[ ! -e "$FAKE/dispatch.log" ]]'
expect_true "or a rerun of its own" '[[ ! -e "$FAKE/rerun.log" ]]'
expect_output "its green run named for the release chain" "run 110 completed success $url/110"
expect_true "and recorded" 'grep -q "^$TREE_ID macos-15 " "$VERIFIED"'
rm -f "$FAKE"/runs.* "$FAKE"/jobs-*

# RC-130-07: started again until the jobs run. Here the jobs are GitHub's own JSON, so what counts
# as "never got a runner" is the script's filter. job <name> <status> <conclusion> [<a step's
# conclusion>...]; attempt <number> <run line> <job>... is what the run is after that restart, 0 now.
job() {
    local name="$1" status="$2" conclusion="$3" steps="" step
    shift 3
    for step in "$@"; do steps+="${steps:+,}{\"conclusion\":\"$step\"}"; done
    printf '{"name":"%s","status":"%s","conclusion":"%s","url":"%s/job","steps":[%s]}' \
        "$name" "$status" "$conclusion" "$url" "$steps"
}
attempt() {
    local number="$1" run="$2" file="$FAKE/runs" jobs="$FAKE/jobs-120.json"
    shift 2
    if [[ "$number" -gt 0 ]]; then
        mkdir -p "$FAKE/attempts"
        file="$FAKE/attempts/$number" jobs="$FAKE/attempts/$number.json"
    fi
    printf '%s\n' "$run" > "$file"
    (IFS=,; printf '{"jobs":[%s]}\n' "$*") > "$jobs"
}
reruns() { wc -l 2> /dev/null < "$FAKE/rerun.log" || echo 0; }
green="$(job "checks" completed success success)"
norunner="$(job "rust (macos-15)" completed cancelled)"
# Listed steps, none of them executed.
norunner_steps="$(job "macos-package (x86_64)" completed cancelled skipped "")"
ended="120 completed cancelled $url/120 CI"
fresh_run() { rm -rf "$FAKE/attempts" "$FAKE/runs" "$FAKE"/jobs-* "$FAKE/refuse" "$FAKE/login"; : > "$VERIFIED"; }

fresh_run
attempt 0 "$ended" "$green" "$norunner" "$norunner_steps"
attempt 1 "$ended" "$green" "$norunner" "$norunner_steps"
attempt 2 "120 completed failure $url/120 CI" "$green" "$norunner"
attempt 3 "120 completed success $url/120 CI" "$green" "$(job "rust (macos-15)" completed success success)"
FAKE_TICK=600 public_ci ci/0.9.0 --platforms macos-15
expect_status "without a runner three times, then green" 0
expect "started again three times" 3 "$(reruns)"
expect_output "each restart is a line, the first" "rust (macos-15), macos-package (x86_64) never got a runner; started again: restart 1, 0 min after"
expect_output "and the third, with its time" "rust (macos-15) never got a runner; started again: restart 3, 40 min after"
expect_output "the end counts them" "after 3 restart(s) for want of a runner"

fresh_run
attempt 0 "$ended" "$norunner"
attempt 1 "$ended" "$norunner"
attempt 2 "120 in_progress - $url/120 CI" "$(job "rust (macos-15)" completed failure success failure)" "$(job "macos-package (x86_64)" queued "")"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a job that fails after a restart is red at once" 1
expect_output "and named" "rust (macos-15): failure ($url/job)"
expect "with no further restart" 2 "$(reruns)"

fresh_run
attempt 0 "120 completed failure $url/120 CI" "$norunner" "$(job "rust (windows-2025)" completed failure success failure)"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a failed job beside one without a runner is red" 1
expect_output "the failed one named" "rust (windows-2025): failure ($url/job)"
expect "and nothing started again" 0 "$(reruns)"

for red_job in "cancelled success cancelled" "timed_out success cancelled" "startup_failure"; do
    fresh_run
    read -r -a parts <<< "$red_job"
    attempt 0 "120 in_progress - $url/120 CI" "$norunner" "$(job "rust (macos-15-intel)" completed "${parts[@]}")"
    public_ci ci/0.9.0 --platforms macos-15
    expect_status "a job $red_job is red while its run goes on" 1
    expect_output "and named" "rust (macos-15-intel): ${parts[0]}"
    expect "and nothing started again" 0 "$(reruns)"
done

# Every attempt ends without a runner, ten minutes a look, and a restart takes two looks: the first
# end at 10 min, the last restart at 50 min, the ceiling of one hour at 70 min.
fresh_run
attempt 0 "$ended" "$norunner"
FAKE_TICK=600 RC_PUBLIC_CI_RUNNER_HOURS=1 RC_PUBLIC_CI_CEILING=1500 public_ci ci/0.9.0 --platforms macos-15
expect_status "without a runner up to the ceiling in hours: red" 1
expect_output "naming that ceiling" "the ceiling for waiting for a runner is reached (RC_PUBLIC_CI_RUNNER_HOURS, 1 h) after 3 restart(s)"
expect "after the restarts it says" 3 "$(reruns)"
expect_true "and not the ceiling of an attempt, which each restart sets anew" '[[ "$output" != *RC_PUBLIC_CI_CEILING* ]]'
expect_true "the branch is kept" 'remote_has ci/0.9.0'

fresh_run
attempt 0 "$ended" "$norunner"
attempt 1 "120 queued - $url/120 CI" "$(job "rust (macos-15)" queued "")"
FAKE_TICK=600 RC_PUBLIC_CI_CEILING=1500 public_ci ci/0.9.0 --platforms macos-15
expect_status "an attempt that never ends: not finished" 1
expect_output "naming the other ceiling" "the ceiling for one attempt is reached (RC_PUBLIC_CI_CEILING, 1500s) after 1 restart(s)"
expect_output "and who still waits" "run 120: still waiting for a runner: rust (macos-15)"

fresh_run
attempt 0 "$ended" "$norunner"
: > "$FAKE/view-fails"
attempt 1 "120 completed success $url/120 CI" "$green"
public_ci ci/0.9.0 --platforms macos-15
expect_status "GitHub not answering once about the jobs is no red run" 0

fresh_run
attempt 0 "$ended" "$norunner"
: > "$FAKE/refuse"
public_ci ci/0.9.0 --platforms macos-15
expect_status "a restart refused again and again: red" 1
expect "after five tries" 5 "$(wc -l < "$FAKE/refuse")"
expect_output "saying so" "the restart was refused 5 times in a row, after 0 restart(s)"

fresh_run
attempt 0 "$ended" "$norunner"
printf '%s\n' degoya somebody > "$FAKE/login"
public_ci ci/0.9.0 --platforms macos-15
expect_status "gh signed in as somebody else since the start: red" 1
expect_output "with the reason" "not started again under another account"
expect "and nothing started again" 0 "$(reruns)"

RC_PUBLIC_CI_RERUNS=often public_ci ci/0.9.0 --platforms macos-15
expect_status "a limit that is no number is a wrong call" 2
expect_true "before an export" '[[ ! -e "$FAKE/export.log" ]]'

# The Release run of the tag: watched by the same function, nothing exported, started or deleted.
fresh_run
public_ci --release 0.9.0
expect_status "no such tag in the public clone" 1
git_quiet -C "$PUBLIC" tag -a v0.9.0 -m "Release 0.9.0"
attempt 0 "$ended" "$norunner"
attempt 1 "$ended" "$norunner"
attempt 2 "120 completed success $url/120 Release" "$green"
public_ci --release 0.9.0
expect_status "a Release run without a runner twice, then green" 0
expect "started again each time" 2 "$(reruns)"
expect_true "it is release.yml's run of the tag" \
    'grep -qF -- "--branch v0.9.0 --commit $(git -C "$PUBLIC" rev-parse "v0.9.0^{commit}") --workflow release.yml --event push" "$FAKE/list.log"'
expect_true "nothing is exported or dispatched" '[[ ! -e "$FAKE/export.log" && ! -e "$FAKE/dispatch.log" ]]'
expect "or recorded" "" "$(cat "$VERIFIED")"
attempt 0 "120 completed failure $url/120 Release" "$green" "$(job "publish" completed failure success failure)"
public_ci --release 0.9.0
expect_status "a failed job makes it red" 1
expect_output "named" "release.yml is red: run 120: failure ($url/120); publish: failure ($url/job)"
expect_true "its log read" 'grep -qx "120 --repo degoya/rCommander" "$FAKE/ci-log.log"'
FAKE_LOGIN=somebody public_ci --release 0.9.0
expect_status "another account does not watch it, a restart would write" 2
public_ci --release 0.9.0 --platforms macos
expect_status "--release goes alone" 2
fresh_run

# The green belongs to the tree the export leaves (RC-110-33): a commit that changes only what
# scripts/public-exclude.txt names keeps it, one that changes anything else does not.
mkdir -p "$TREE/docs"
printf '%s\n' '# what the public repository does not get' 'docs/' 'AGENTS.md  # the working card' \
    > "$TREE/scripts/public-exclude.txt"
echo "one" > "$TREE/docs/notes.md"
git_quiet -C "$TREE" add -A && git_quiet -C "$TREE" commit -qm "the exclude list"
EXPORTED="$(rc_public_tree "$TREE" HEAD)"
expect_true "the exported tree is the commit's without docs/" \
    '[[ "$EXPORTED" != "$(git -C "$TREE" rev-parse "HEAD^{tree}")" ]] && ! git -C "$TREE" ls-tree -r --name-only "$EXPORTED" | grep -q "^docs/"'
printf '%s\n' "111 completed success $url/111 CI" > "$FAKE/runs"
public_ci ci/0.9.0 --platforms windows
expect_true "its green is recorded for the exported tree" '[[ $status -eq 0 ]] && grep -q "^$EXPORTED windows-2025 " "$VERIFIED"'
echo "two" > "$TREE/docs/notes.md"
echo "the card" > "$TREE/AGENTS.md"
git_quiet -C "$TREE" add -A && git_quiet -C "$TREE" commit -qm "documents only"
public_ci ci/0.9.0 --platforms windows
expect_status "a commit that changes only what the export leaves out" 0
expect_output "keeps the green" "nothing was run"
expect_true "without an export" '[[ ! -e "$FAKE/export.log" ]]'
expect "and the index of the checkout is untouched" "" "$(git -C "$TREE" status --porcelain)"
echo "three" > "$TREE/README.md"
git_quiet -C "$TREE" add -A && git_quiet -C "$TREE" commit -qm "a public file"
public_ci ci/0.9.0 --platforms windows
expect_true "a commit that changes a public file is run again" '[[ $status -eq 0 && -e "$FAKE/export.log" ]]'

public_ci ci/0.9.0 --platforms beos
expect_status "an unknown platform is a wrong call" 2
public_ci integration/none --platforms windows
expect_status "an unknown branch is a wrong call" 2

# RC-120-92: a release candidate runs on every image whatever is recorded, exported as the
# release's commit and dispatched as a candidate; a run that is none is not taken for it.
git -C "$PUBLIC" push -q origin HEAD:refs/heads/ci/0.9.0
mark "$(public_head ci/0.9.0) $TREE_ID ubuntu-24.04 ubuntu-24.04-arm windows-2025 macos-15 macos-15-intel"
printf '%s\n' "106 completed success https://github.com/x/y/actions/runs/106 CI" > "$FAKE/runs"
public_ci ci/0.9.0 --candidate
expect_status "a green candidate passes" 0
expect "exported as the release's commit" "0.9.0 --ref $(git -C "$TREE" rev-parse HEAD) --branch ci/0.9.0 --candidate" \
    "$(cat "$FAKE/export.log")"
expect_true "dispatched with every package, for every image" \
    'grep -qF -- "\"windows-2025\",\"macos-15\",\"macos-15-intel\"] -f candidate=true" "$FAKE/dispatch.log"'
public_ci ci/0.9.0 --candidate
expect_true "a second one runs again: a recorded green has no packages" '[[ -e "$FAKE/dispatch.log" ]]'
public_ci ci/0.9.0 --candidate --platforms windows
expect_status "a candidate for fewer systems is refused" 2
public_ci some-branch --candidate
expect_status "and one that is no ci/ name" 2

finish_tests public-ci
