#!/usr/bin/env bash
#
# scripts/lib/lock.sh through a small locked script in a temp directory, on lock files of its
# own. With one slot: the re-run runs the script under the lock with its arguments and exit code;
# a chain (the locked script starting itself again) holds one lock and does not deadlock; a run
# that cannot get the lock gives up with 199, one that cannot get the memory with 198; and
# RC_LOCK_HELD is trusted only from an ancestor that holds the lock - a stale `1`, a live PID
# that is no ancestor, or an ancestor while the lock is free all take the lock like any other
# run. With three slots (RC-120-58): the first free one is taken in order, a chain stays in its
# slot, a run waits only when all are taken, and a script's own exit 199 is not run again.
# RC_NO_SCCACHE=1 exports an empty RUSTC_WRAPPER, so a `build.rustc-wrapper` in a cargo config
# cannot put sccache back in front of rustc (RC-120-36). With sccache installed (a stand-in), its
# base directory is the git checkout the script lies in, with CARGO_MANIFEST_DIR kept verbatim;
# outside a checkout there is none, and a caller's SCCACHE_BASEDIRS is theirs (RC-120-59).
# A TERM or HUP to the shell that holds the slot leaves the slot taken while the script runs; the
# same to the process group, or a Ctrl+C, ends both and frees it (RC-130-42).
#
# bash and flock (util-linux); some seconds, most of them the one-second waits. check.sh
# --preflight runs it.
#
#   scripts/tests/lock.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
holder=""
holders=()
release_holder() {
    local child one
    for one in $holder "${holders[@]}"; do
        for child in $(ps -o pid= --ppid "$one" 2> /dev/null); do kill "$child" 2> /dev/null || true; done
        kill "$one" 2> /dev/null || true
        wait "$one" 2> /dev/null || true
    done
    holder=""
    holders=()
}
# Holds the lock file $1 in the background until release_holder, and returns once it is held.
hold() {
    flock -o "$1" sleep 30 &
    holders+=($!)
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        flock -n "$1" true 2> /dev/null || break
        sleep 0.1
    done
}
trap 'release_holder; rm -rf "$SCRATCH"' EXIT

# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"

# Run by `check.sh --full`, the test inherits the slot that check holds (RC_LOCK_HELD,
# RC_LOCK_SLOT): with them a "stale" RC_LOCK_HELD below would name a real holder of a real slot
# and skip this test's own lock files. The test starts as a run nobody locked (RC-120-60).
unset RC_LOCK_HELD RC_LOCK_SLOT

if ! command -v flock > /dev/null 2>&1; then
    echo "skip: flock is not installed"
    finish_tests lock
    exit 0
fi

unset RC_LOCK_HELD RC_NO_LOCK RUSTC_WRAPPER
export RC_LOCK_FILE="$SCRATCH/build.lock" RC_MIN_FREE_MB=0 RC_NO_SCCACHE=1 RC_LOCK_WAIT=2
export RC_BUILD_SLOTS=1
SLOT2="$SCRATCH/build-2.lock"
SLOT3="$SCRATCH/build-3.lock"
LOCKED="$SCRATCH/locked.sh"
cat > "$LOCKED" <<EOF
#!/usr/bin/env bash
set -euo pipefail
source "$ROOT/scripts/lib/lock.sh"
rc_take_lock "\$@"
if flock -n "\$RC_LOCK_FILE" true; then echo "lock: free"; else echo "lock: held"; fi
echo "args: \$# [\${1:-}]"
echo "slot: \${RC_LOCK_SLOT:-none}"
echo run >> "$SCRATCH/runs"
bash -c 'echo "wrapper: [\${RUSTC_WRAPPER-unset}]"'
echo "cache dir: [\${SCCACHE_DIR-unset}]"
echo "basedirs: [\${SCCACHE_BASEDIRS-unset}] verbatim: [\${SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS-unset}]"
case "\${1:-}" in
    chain) "\$0" inner ;;
    fail) exit 7 ;;
    gave-up) exit 199 ;;
    slow) echo "\$\$" > "$SCRATCH/child"; sleep "\$2"; echo end > "$SCRATCH/ended"; exit 5 ;;
esac
echo "done: \${1:-}"
EOF
chmod +x "$LOCKED"

run_status "$LOCKED" "a b" c
expect_status "a locked script runs" 0
expect_output "it runs under the lock" "lock: held"
expect_output "its arguments survive the re-exec" "args: 2 [a b]"
expect_output "RC_NO_SCCACHE=1 exports an empty RUSTC_WRAPPER" "wrapper: []"
RUSTC_WRAPPER=/bin/true run_status "$LOCKED"
expect_output "a RUSTC_WRAPPER the caller set is theirs" "wrapper: [/bin/true]"
run_status "$LOCKED" fail
expect_status "its exit code comes back" 7
run_status "$LOCKED" chain
expect_status "a chain does not deadlock" 0
expect_output "the inner script ran" "done: inner"
expect_true "the inner script did not wait" '! grep -qF "waiting for" <<< "$output"'

flock -o "$RC_LOCK_FILE" sleep 30 &
holder=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do
    flock -n "$RC_LOCK_FILE" true 2> /dev/null || break
    sleep 0.1
done
RC_LOCK_WAIT=1 run_status "$LOCKED"
expect_status "a run that cannot get the lock gives up with 199" 199
expect_output "and says so" "gave up after 1s waiting for one of 1 build slots"
expect_output "after saying that it waits" "waiting for a build slot: all 1 are taken"
RC_LOCK_HELD=1 RC_LOCK_WAIT=1 run_status "$LOCKED"
expect_status "a stale RC_LOCK_HELD=1 does not skip the lock" 199
expect_output "and is named" "RC_LOCK_HELD=1 is no caller holding"
RC_LOCK_HELD="$holder" RC_LOCK_WAIT=1 run_status "$LOCKED"
expect_status "the PID of a holder that is no ancestor does not skip the lock" 199
release_holder

RC_LOCK_HELD=$$ run_status "$LOCKED"
expect_status "an ancestor while the lock is free: the run takes the lock" 0
expect_output "and runs under it" "lock: held"
expect_output "after saying why" "RC_LOCK_HELD=$$ is no caller holding"

RC_MIN_FREE_MB=lots run_status "$LOCKED"
expect_status "RC_MIN_FREE_MB that is no number is refused" 2
if [[ -r /proc/meminfo ]]; then
    RC_MIN_FREE_MB=999999999 RC_LOCK_WAIT=0 run_status "$LOCKED"
    expect_status "a run that cannot get the memory gives up with 198" 198
fi

# Three slots.
export RC_BUILD_SLOTS=3
run_status "$LOCKED"
expect_output "three slots, all free: slot 1, the old lock file" "slot: $RC_LOCK_FILE"
expect_output "and the run names its slot" "build slot 1 of 3 ($RC_LOCK_FILE)"
hold "$RC_LOCK_FILE"
run_status "$LOCKED" chain
expect_status "slot 1 taken: the run does not wait" 0
expect_output "it takes slot 2" "build slot 2 of 3 ($SLOT2)"
expect_output "and runs under it" "slot: $SLOT2"
expect_true "without waiting" '! grep -qF "waiting for" <<< "$output"'
expect "a chain stays in its slot" 1 "$(grep -cF "build slot" <<< "$output")"
expect_output "the inner script ran" "done: inner"
expect_true "slot 2 is free afterwards" 'flock -n "$SLOT2" true'
hold "$SLOT2"
run_status "$LOCKED"
expect_output "slots 1 and 2 taken: slot 3" "slot: $SLOT3"
hold "$SLOT3"
RC_LOCK_WAIT=1 run_status "$LOCKED"
expect_status "all three taken: the run gives up with 199" 199
expect_output "and names the number" "waiting for one of 3 build slots"
RC_BUILD_SLOTS=2 RC_LOCK_WAIT=0 run_status "$LOCKED"
expect_status "RC_BUILD_SLOTS=2 does not look at slot 3" 199
release_holder
hold "$SLOT2"
run_status "$LOCKED"
expect_output "a free slot before a taken one is the one taken" "slot: $RC_LOCK_FILE"
release_holder

: > "$SCRATCH/runs"
run_status "$LOCKED" gave-up
expect_status "a script's own exit 199 comes back" 199
expect "and the script ran once" 1 "$(wc -l < "$SCRATCH/runs" | tr -d ' ')"

# A signal while the script runs. `set -m` gives the run a process group of its own, whose leader
# is the shell that holds the slot; python3 gives it the signals' default back, which a run under
# nohup (HUP) or in the background (INT) has lost for good.
defaults='import os, signal, sys
for one in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
    signal.signal(one, signal.SIG_DFL)
os.execv(sys.argv[1], sys.argv[1:])'
start_slow() {
    rm -f "$SCRATCH/child" "$SCRATCH/ended"
    set -m
    python3 -c "$defaults" "$LOCKED" slow "$1" > /dev/null 2>&1 &
    holder=$!
    set +m
    for _ in {1..50}; do [[ ! -s "$SCRATCH/child" ]] || break; sleep 0.1; done
}
# The run's exit status, once the shell that holds the slot has ended.
end_slow() {
    status=0
    wait "$holder" 2> /dev/null || status=$?
    holder=""
}
for signal in TERM HUP; do
    start_slow 2
    kill -"$signal" "$holder"
    sleep 0.5
    expect_true "a $signal to the shell alone: the script runs on" 'kill -0 "$(cat "$SCRATCH/child")"'
    expect_true "and its slot stays taken" '! flock -n "$RC_LOCK_FILE" true'
    end_slow
    expect_true "the script ran to its end" '[[ -e "$SCRATCH/ended" ]]'
    expect "with its own exit code" 5 "$status"
    expect_true "the slot is free afterwards" 'flock -n "$RC_LOCK_FILE" true'
done
for signal in TERM HUP INT; do
    start_slow 30
    kill -"$signal" -- "-$holder"
    end_slow
    expect "a $signal to the process group ends the run" "$((128 + $(kill -l "$signal")))" "$status"
    expect_true "the script with it" '! kill -0 "$(cat "$SCRATCH/child")" 2> /dev/null'
    expect_true "and frees the slot" 'flock -n "$RC_LOCK_FILE" true'
done

RC_LOCK_FILE="$SCRATCH/plain" run_status "$LOCKED"
expect_true "a lock file without .lock gets the slot number at its end" '[[ -e "$SCRATCH/plain" ]]'
hold "$SCRATCH/plain"
RC_LOCK_FILE="$SCRATCH/plain" run_status "$LOCKED"
expect_output "as slot 2" "slot: $SCRATCH/plain-2"
release_holder
for bad in 0 three -1; do
    RC_BUILD_SLOTS="$bad" run_status "$LOCKED"
    expect_status "RC_BUILD_SLOTS=$bad is refused" 2
done
RC_LOCK_WAIT=soon run_status "$LOCKED"
expect_status "RC_LOCK_WAIT that is no number is refused" 2

# sccache's base directory (RC-120-59), with a stand-in sccache on PATH.
unset RC_NO_SCCACHE SCCACHE_BASEDIRS SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS
mkdir -p "$SCRATCH/bin" "$SCRATCH/repo/scripts"
printf '#!/bin/sh\nexit 0\n' > "$SCRATCH/bin/sccache"
chmod +x "$SCRATCH/bin/sccache"
git -C "$SCRATCH/repo" init -q
cp "$LOCKED" "$SCRATCH/repo/scripts/locked.sh"
IN_REPO="$SCRATCH/repo/scripts/locked.sh"
repo="$(git -C "$SCRATCH/repo" rev-parse --show-toplevel)"
PATH="$SCRATCH/bin:$PATH" run_status "$IN_REPO"
expect_output "sccache is put in front of rustc" "wrapper: [$SCRATCH/bin/sccache]"
expect_output "its base directory is the checkout, the manifest directory verbatim" \
    "basedirs: [$repo] verbatim: [CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH]"
expect_output "and the run names it" "base directory $repo)"
# The cache's directory goes with its size: the one sccache's config file names, where it exists.
export SCCACHE_CONF="$SCRATCH/sccache.conf"
mkdir -p "$SCRATCH/cache"
printf '%s\n' '[cache.redis]' 'dir = "/other"' '[cache.disk]' "dir = \"$SCRATCH/cache\"" \
    'size = 1' '[dist]' 'dir = "/other"' > "$SCCACHE_CONF"
PATH="$SCRATCH/bin:$PATH" run_status env -u SCCACHE_DIR "$IN_REPO"
expect_output "the cache directory is the config file's" "cache dir: [$SCRATCH/cache]"
PATH="$SCRATCH/bin:$PATH" SCCACHE_DIR=/elsewhere run_status "$IN_REPO"
expect_output "a caller's cache directory is theirs" "cache dir: [/elsewhere]"
printf '%s\n' '[cache.disk]' 'dir = "/no/such/folder"' > "$SCCACHE_CONF"
PATH="$SCRATCH/bin:$PATH" run_status env -u SCCACHE_DIR "$IN_REPO"
expect_output "a directory that is not there is left alone" "cache dir: [unset]"
rm "$SCCACHE_CONF"
PATH="$SCRATCH/bin:$PATH" run_status env -u SCCACHE_DIR "$IN_REPO"
expect_output "without a config file it is left alone too" "cache dir: [unset]"
PATH="$SCRATCH/bin:$PATH" run_status "$LOCKED"
expect_output "a script outside a checkout gets no base directory" "basedirs: [unset] verbatim: [unset]"
PATH="$SCRATCH/bin:$PATH" SCCACHE_BASEDIRS=/elsewhere run_status "$IN_REPO"
expect_output "a caller's base directory is theirs" "basedirs: [/elsewhere] verbatim: [unset]"
PATH="$SCRATCH/bin:$PATH" SCCACHE_BASEDIRS="" run_status "$IN_REPO"
expect_output "also an empty one, which switches it off" "basedirs: [] verbatim: [unset]"
PATH="$SCRATCH/bin:$PATH" SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS="" run_status "$IN_REPO"
expect_output "a caller's verbatim list is theirs" "basedirs: [$repo] verbatim: []"

finish_tests lock
