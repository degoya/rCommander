# shellcheck shell=bash
#
# The stages of scripts/check.sh and the lanes that run them side by side (RC-120-36). Sourced
# by check.sh once LOGS and mode are set; nothing here takes the lock or compiles.
#
#     source "$ROOT/scripts/lib/stages.sh"
#     stage <name> <command...>        # one stage, its output in $LOGS/<name>.log
#     advise <name> <command...>       # likewise, but never a failure: a `warn` line
#     rc_lane_start <lane> <command...>; ...; rc_lane_join <lane>
#     rc_beside <command...>; ...; rc_beside_join   # stages side by side, read in call order
#
# A stage's summary line goes into $LOGS/summary.<LANE> (LANE, default `2-main`); the run's
# `summary` is those files in their names' order (rc_summary), so a lane that ran beside another
# still reads in its place. A failure is a line in $LOGS/failures and a skip a `skip` line of the
# summary, both files, so a stage in a lane (a subshell) counts like one in the main shell.
#
# A lane is a command in the background: its output goes to $LOGS/lane-<lane>.out and is printed
# when it is joined. A lane whose shell ends other than 0 is a failure of its own.
#
# Inside one phase, rc_beside runs `<command...>` (a `stage ...`) in the background, at most
# rc_beside_limit at a time (RC-130-42); with the limit at 1, the default, it is the command
# itself, one after the other. Each has a part of its own of the summary and of the failures,
# `<LANE>.<nn>`, and its output is printed in the order of the calls, whichever ended first.
#
# check.sh --stage <name> (RC-120-37) sets `only_stage`: every other stage, skip and failure is
# passed over without a line, the one stage's output goes to the console as well, and a skip of
# it is a failure - a stage asked for by name runs.
#
# Environment:
#   RC_MEMINFO  the file MemAvailable is read from (default /proc/meminfo; a script test points
#               it elsewhere). A system without it is never short of memory here.
#
# Bash 3.2 as well (macOS's, where ci.yml runs `check.sh --stage`): no empty array under `set -u`.

LANE="${LANE:-2-main}"
FAILURES="$LOGS/failures"
: > "$FAILURES"

# Whether stage <name> runs: always, unless check.sh --stage names another one.
rc_selected() {
    [[ -z "${only_stage:-}" || "$1" == "$only_stage" ]]
}

# Runs one stage: `stage <name> <command...>`, its output into <name>.log. A failure is recorded
# and its log's end printed; the run goes on.
stage() {
    local name="$1" started status=0
    shift
    rc_selected "$name" || return 0
    started="$(date +%s)"
    echo "--> $name"
    if [[ -n "${only_stage:-}" ]]; then
        "$@" 2>&1 | tee "$LOGS/$name.log" || status=$?
    else
        "$@" > "$LOGS/$name.log" 2>&1 || status=$?
    fi
    local took=$(($(date +%s) - started))
    if [[ "$status" -eq 0 ]]; then
        printf '  ok   %-14s %4ss\n' "$name" "$took" | tee -a "$LOGS/summary.$LANE"
    else
        printf '  FAIL %-14s %4ss  exit %s  %s\n' "$name" "$took" "$status" "$LOGS/$name.log" \
            | tee -a "$LOGS/summary.$LANE"
        echo "$name exit $status $LOGS/$name.log" >> "$FAILURES"
        # Under --stage the whole output is on the console already.
        [[ -z "${only_stage:-}" ]] || return 0
        echo "     --- last 30 lines of $name.log ---"
        tail -n 30 "$LOGS/$name.log" | sed 's/^/     /'
    fi
}

# Runs `<command...>` as an advice: one that ends other than 0 is a `warn` line of the summary
# with the last line it printed, its output on the console; neither a failure nor a skip.
advise() {
    local name="$1"
    shift
    rc_selected "$name" || return 0
    echo "--> $name"
    if "$@" > "$LOGS/$name.log" 2>&1; then
        printf '  ok   %s\n' "$name" | tee -a "$LOGS/summary.$LANE"
    else
        sed 's/^/     /' "$LOGS/$name.log"
        printf '  warn %-14s       %s\n' "$name" "$(tail -n 1 "$LOGS/$name.log")" \
            | tee -a "$LOGS/summary.$LANE"
    fi
}

skip() {
    rc_selected "$1" || return 0
    if [[ -n "${only_stage:-}" ]]; then
        fail_stage "$1" "$2 (skipped, but asked for by name)"
        return 0
    fi
    printf '  skip %-14s       %s\n' "$1" "$2" | tee -a "$LOGS/summary.$LANE"
}

# A stage that could not run counted as a failed one: `fail_stage <name> <reason>`.
fail_stage() {
    rc_selected "$1" || return 0
    printf '  FAIL %-14s       %s\n' "$1" "$2" | tee -a "$LOGS/summary.$LANE"
    echo "$1 $2" >> "$FAILURES"
}

# A stage whose tool is missing or not at its pinned version: a skip under --preflight alone, a
# failure under --full and --stage, so the gate never passes with a stage that did not run.
missing() {
    local name="$1" reason="$2"
    # shellcheck disable=SC2154  # mode is check.sh's
    if [[ "$mode" == --full || -n "${only_stage:-}" ]]; then
        fail_stage "$name" "$reason"
    else
        skip "$name" "$reason (a failure under --full)"
    fi
}

# MiB of MemAvailable, or nothing where the system has no meminfo.
rc_memory_available() {
    local file="${RC_MEMINFO:-/proc/meminfo}"
    [[ -r "$file" ]] || return 0
    awk '/^MemAvailable:/ { print int($2 / 1024) }' "$file"
}

# Whether RC_MIN_FREE_MB (scripts/lib/lock.sh's threshold) is available now; a system without
# meminfo and RC_MIN_FREE_MB=0 always pass.
rc_memory_enough() {
    local minimum="${RC_MIN_FREE_MB:-6144}" available
    available="$(rc_memory_available)"
    [[ "$minimum" -eq 0 || -z "$available" || "$available" -ge "$minimum" ]]
}

# The lowest MemAvailable while the run lasts, sampled every 5 s into $LOGS/memory-low, so a
# summary says what a lane side by side cost (rc_memory_watch_stop ends it).
rc_memory_watch_start() {
    [[ -n "$(rc_memory_available)" ]] || return 0
    (
        lowest=""
        while :; do
            now="$(rc_memory_available)"
            if [[ -n "$now" && (-z "$lowest" || "$now" -lt "$lowest") ]]; then
                lowest="$now"
                echo "$lowest" > "$LOGS/memory-low"
            fi
            sleep 5
        done
    ) > /dev/null 2>&1 < /dev/null &
    rc_memory_watch_pid=$!
}

rc_memory_watch_stop() {
    [[ -n "${rc_memory_watch_pid:-}" ]] || return 0
    kill "$rc_memory_watch_pid" 2> /dev/null || true
    wait "$rc_memory_watch_pid" 2> /dev/null || true
    rc_memory_watch_pid=""
}

# Starts `<command...>` as lane <lane> in the background, its stages under that LANE.
rc_lane_start() {
    local lane="$1"
    shift
    (
        LANE="$lane"
        "$@"
    ) > "$LOGS/lane-$lane.out" 2>&1 < /dev/null &
    printf -v "rc_lane_pid_${lane//-/_}" '%s' "$!"
    rc_lanes+=("$lane")
}

# Waits for lane <lane> and prints what it wrote; a lane that ended other than 0 is a failure.
rc_lane_join() {
    local lane="$1" variable status=0
    variable="rc_lane_pid_${lane//-/_}"
    [[ -n "${!variable:-}" ]] || return 0
    wait "${!variable}" || status=$?
    echo "==> lane $lane (ran beside the others)"
    cat "$LOGS/lane-$lane.out"
    if [[ "$status" -ne 0 ]]; then
        echo "lane-$lane exit $status $LOGS/lane-$lane.out" >> "$LOGS/failures"
        printf '  FAIL %-14s       exit %s  %s\n' "lane-$lane" "$status" "$LOGS/lane-$lane.out" \
            >> "$LOGS/summary.$lane"
    fi
    printf -v "$variable" '%s' ""
}

# Runs `<command...>`, a stage of the phase running now, beside the ones called before and after it.
# A process group of its own (`set -m`) lets rc_stages_cleanup end it with all it started: a
# background job of a script ignores Ctrl+C.
rc_beside() {
    local part
    if [[ "$rc_beside_limit" -le 1 ]]; then
        "$@"
        return 0
    fi
    while [[ "$(jobs -rp | wc -l)" -ge "$rc_beside_limit" ]]; do sleep 0.1; done
    printf -v part '%s.%02d' "$LANE" "${#rc_beside_pids[@]}"
    set -m
    (
        set +m
        LANE="$part"
        FAILURES="$LOGS/failures.$part"
        "$@"
    ) > "$LOGS/beside-$part.out" 2>&1 < /dev/null &
    rc_beside_pids+=("$!")
    set +m
}

# Waits for every stage rc_beside started and prints each one's output, in the order of the calls.
# One that ended without its own verdict (killed) is a failure.
rc_beside_join() {
    local part status i
    for ((i = 0; i < ${#rc_beside_pids[@]}; i++)); do
        printf -v part '%s.%02d' "$LANE" "$i"
        status=0
        wait "${rc_beside_pids[i]}" || status=$?
        cat "$LOGS/beside-$part.out"
        if [[ "$status" -ne 0 ]]; then
            echo "beside-$part exit $status $LOGS/beside-$part.out" >> "$LOGS/failures.$part"
            printf '  FAIL %-14s       exit %s  %s\n' "beside-$part" "$status" "$LOGS/beside-$part.out" \
                | tee -a "$LOGS/summary.$part"
        fi
        [[ ! -s "$LOGS/failures.$part" ]] || cat "$LOGS/failures.$part" >> "$FAILURES"
    done
    rc_beside_pids=()
}

# On the way out, however it is taken: the sampler, the stages rc_beside started and the shell of
# any lane not joined yet are ended (what a lane's shell started finishes on its own).
rc_stages_cleanup() {
    local lane variable pid
    rc_memory_watch_stop
    for pid in ${rc_beside_pids[@]+"${rc_beside_pids[@]}"}; do
        kill -- "-$pid" 2> /dev/null || true
    done
    for lane in ${rc_lanes[@]+"${rc_lanes[@]}"}; do
        variable="rc_lane_pid_${lane//-/_}"
        [[ -z "${!variable:-}" ]] || kill "${!variable}" 2> /dev/null || true
    done
}
rc_lanes=()
rc_beside_pids=()
rc_beside_limit=1

# Writes $LOGS/summary from the lanes' parts, in their names' order, with the wall time and the
# lowest memory seen, and prints it.
rc_summary() {
    local started="$1" part
    : > "$LOGS/summary"
    for part in "$LOGS"/summary.*; do
        [[ -e "$part" ]] && cat "$part" >> "$LOGS/summary"
    done
    printf '  %-19s %4ss\n' "wall time" "$(($(date +%s) - started))" >> "$LOGS/summary"
    if [[ -s "$LOGS/memory-low" ]]; then
        printf '  %-19s %s MiB lowest MemAvailable (RC_MIN_FREE_MB %s)\n' "memory" \
            "$(cat "$LOGS/memory-low")" "${RC_MIN_FREE_MB:-6144}" >> "$LOGS/summary"
    fi
    cat "$LOGS/summary"
}

# How many stages were skipped, read from the summary.
rc_skipped() {
    grep -c '^  skip ' "$LOGS/summary" || true
}
