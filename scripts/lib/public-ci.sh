# shellcheck shell=bash
#
# The public CI run of scripts/public-ci.sh (RC-100-31, adapted from rDownloader's
# scripts/lib/public-ci.sh and lib/verified.sh, without their adoption of earlier runs, the
# release workflows and the documentation-only tree comparison): export a tree to the public
# repository as a ci/ branch, let GitHub's runners check it on the systems this machine cannot,
# wait, and delete the branch on green. A red run keeps its branch, so the failure can be read
# next to its tree (scripts/ci-log.sh).
#
# Sourced, never run. Every function returns non-zero on a failure instead of exiting, so a
# caller without errexit (the release pipeline's step) reads the status itself.
#
# A green run is recorded per runner image and tree in rc-verified-ci of the repository's common
# git directory - one file for every worktree - and a tree green on an image is not run there
# again. A red run records nothing.
#
# Environment:
#   RC_PUBLIC_DIR, RC_PUBLIC_REPO  the local clone and the GitHub repository (public-identity.sh)
#   RC_PUBLIC_CI_TIMEOUT  seconds to wait for a run to appear at all (900)
#   RC_PUBLIC_CI_CEILING  seconds after which an attempt of a run still going is given up (21600,
#                         the six hours a hosted job may run; every job of ci.yml has its own
#                         timeout); it counts anew from every restart
#   RC_PUBLIC_CI_RUNNER_HOURS  hours a run whose only red jobs never got a runner is started again
#                         for, from the first such end on (12; GitHub allows 50 restarts of a
#                         run, about as many as fit). Apart from the ceiling above: waiting
#                         for a runner uses up this one, and the end names which was reached
#   RC_PUBLIC_CI_POLL     seconds between two looks (60)
#   RC_PUBLIC_CI_RERUNS   how often such a run is started again at most (unset: as often as the
#                         hours allow, RC-130-07; 0: it is red at once, as before RC-110-32)
#   RC_PUBLIC_CI_CLOCK    tests only: a file whose number is the clock both limits are read on, in
#                         place of bash's SECONDS; the tests' stand-in gh moves it

# shellcheck source=common.sh
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"
# PUBLIC_DIR and PUBLIC_REPO, and the account that may write there.
# shellcheck source=public-identity.sh
source "$(dirname "${BASH_SOURCE[0]}")/public-identity.sh"

PUBLIC_CI_TIMEOUT="${RC_PUBLIC_CI_TIMEOUT:-900}"
PUBLIC_CI_CEILING="${RC_PUBLIC_CI_CEILING:-21600}"
PUBLIC_CI_POLL="${RC_PUBLIC_CI_POLL:-60}"
PUBLIC_CI_RERUNS="${RC_PUBLIC_CI_RERUNS:-}"
PUBLIC_CI_RUNNER_HOURS="${RC_PUBLIC_CI_RUNNER_HOURS:-12}"
# Restarts GitHub refuses in a row before the run is given up.
PUBLIC_CI_REFUSALS=5
# Every system ci.yml checks; read by the script that sources this file.
# shellcheck disable=SC2034
RC_PUBLIC_CI_ALL="linux,windows,macos"
# One run as a line, "<id> <status> <conclusion or -> <url> <name>", from `gh run list`'s JSON.
RC_PUBLIC_CI_RUN_JQ='.[] | "\(.databaseId) \(.status) \(if (.conclusion // "") == "" then "-" else .conclusion end) \(.url) \(.name)"'

# gh usable for github.com: 0 yes; 2 no gh, or gh's own answer that nobody is signed in or the
# token is invalid; 1 when `gh auth status` failed three times otherwise - a timeout or the
# network, seen in a freshly detached session - which is "not finished", not a missing login.
rc_public_ci_gh_ready() {
    command -v gh > /dev/null || { echo "gh is required to watch the public CI" >&2; return 2; }
    local attempt out=""
    for attempt in 1 2 3; do
        [[ $attempt -eq 1 ]] || sleep "${RC_PUBLIC_CI_AUTH_PAUSE:-10}"
        out="$(timeout "${RC_PUBLIC_CI_AUTH_TIMEOUT:-30}" gh auth status --hostname github.com 2>&1)" \
            && return 0
        if grep -qiE 'not logged in|token .* is invalid' <<< "$out"; then
            echo "gh is not signed in to github.com (gh auth login)" >&2
            return 2
        fi
    done
    echo "gh auth status failed three times, not for want of a login (timeout or network?):" >&2
    printf '%s\n' "${out:-(no output; timed out after ${RC_PUBLIC_CI_AUTH_TIMEOUT:-30} s)}" >&2
    return 1
}

# The runner images, one per line, of a comma-separated list of systems (linux, windows, macos)
# or runner images: the images of ci.yml's `platforms` default, a system being all of its images.
rc_public_ci_images() {
    local item
    local -a items
    IFS=',' read -r -a items <<< "$1"
    [[ ${#items[@]} -gt 0 ]] || { echo "no platform named" >&2; return 2; }
    for item in "${items[@]}"; do
        case "$item" in
            linux) printf '%s\n' ubuntu-24.04 ubuntu-24.04-arm ;;
            windows) printf '%s\n' windows-2025 ;;
            macos) printf '%s\n' macos-15 macos-15-intel ;;
            ubuntu-* | windows-* | macos-*) printf '%s\n' "$item" ;;
            *) echo "unknown platform: $item (linux, windows, macos or a runner image)" >&2; return 2 ;;
        esac
    done
}

# The JSON list ci.yml's `platforms` input takes, of the runner images $@.
rc_public_ci_json() {
    local image out=""
    for image in "$@"; do out+="${out:+,}\"$image\""; done
    printf '[%s]\n' "$out"
}

# The tree GitHub gets of commit $2 of checkout $1: the commit's tree without the paths its own
# scripts/public-exclude.txt names (the working tree's list for a commit from before it), as
# scripts/export-public.sh leaves them out. The greens are recorded for this tree (RC-110-33),
# not for the private one: a commit that changes only what is left out - a job file, a document -
# changes nothing a public runner sees and keeps the green. Without a list it is the commit's tree.
rc_public_tree() {
    local root="$1" commit="$2" scratch index list line path tree
    scratch="$(mktemp -d)" || return 1
    index="$scratch/index"
    if ! list="$(git -C "$root" show "$commit:scripts/public-exclude.txt" 2> /dev/null)"; then
        list="$(cat "$root/scripts/public-exclude.txt" 2> /dev/null || true)"
    fi
    if ! GIT_INDEX_FILE="$index" git -C "$root" read-tree "$commit"; then
        rm -rf "$scratch"
        return 1
    fi
    while IFS= read -r line || [[ -n "$line" ]]; do
        path="${line%%#*}"
        path="${path#"${path%%[![:space:]]*}"}"
        path="${path%"${path##*[![:space:]]}"}"
        path="${path%/}"
        [[ -n "$path" ]] || continue
        GIT_INDEX_FILE="$index" git -C "$root" rm -r -q --cached --ignore-unmatch -- ":(literal,top)$path" \
            > /dev/null 2>&1 || true
    done <<< "$list"
    tree="$(GIT_INDEX_FILE="$index" git -C "$root" write-tree)" || tree=""
    rm -rf "$scratch"
    [[ -n "$tree" ]] && printf '%s\n' "$tree"
}

# The file the greens are recorded in, for checkout $1.
rc_verified_ci_file() {
    printf '%s/rc-verified-ci\n' "$(rc_git_common_dir "$1")"
}

# Whether runner image $3 has a recorded green for the exported tree $2 (rc_public_tree) of
# checkout $1.
rc_ci_green() {
    local file
    file="$(rc_verified_ci_file "$1")"
    [[ -f "$file" ]] && awk -v tree="$2" -v image="$3" '$1 == tree && $2 == image { found = 1 } END { exit !found }' "$file"
}

# Records a green of tree $2 of checkout $1 on the runner images $3...: "<tree> <image> <time>".
rc_record_ci() {
    local root="$1" tree="$2" file image when
    shift 2
    file="$(rc_verified_ci_file "$root")" || return 1
    when="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    for image in "$@"; do printf '%s %s %s\n' "$tree" "$image" "$when" >> "$file"; done
}

# The marker of the run this machine started on public branch $1, in the public clone's git
# directory: "<public commit> <tree> <image>...", a candidate's with `candidate <commit>` behind. A second public-ci.sh of the same tree - the
# release chain's step beside a run started ahead of it - waits for that run instead of exporting
# again: the re-push would make GitHub's concurrency group cancel the run (0.10.0, 2026-10-30).
rc_public_ci_marker() {
    printf '%s/rc-ci-running/%s\n' "$(git -C "$PUBLIC_DIR" rev-parse --absolute-git-dir)" "${1//\//-}"
}

# Marks public branch $1 at commit $2 as running tree $3 on the runner images $4....
rc_public_ci_mark() {
    local file
    file="$(rc_public_ci_marker "$1")" || return 1
    mkdir -p "${file%/*}" && printf '%s\n' "${*:2}" > "$file"
}

# The public commit of a run of tree $2 on public branch $1 covering the runner images $3..., when
# this machine marked one, the branch still stands on it and none of its finished runs is red;
# nothing and non-zero otherwise.
rc_public_ci_running() {
    local branch="$1" tree="$2" file sha marked images image head listed
    shift 2
    file="$(rc_public_ci_marker "$branch" 2> /dev/null)" && [[ -f "$file" ]] || return 1
    read -r sha marked images < "$file"
    [[ -n "$sha" && "$marked" == "$tree" ]] || return 1
    for image in "$@"; do [[ " $images " == *" $image "* ]] || return 1; done
    head="$(git -C "$PUBLIC_DIR" ls-remote origin "refs/heads/$branch" 2> /dev/null)" || return 1
    [[ "${head%%[[:space:]]*}" == "$sha" ]] || return 1
    listed="$(gh run list --repo "$PUBLIC_REPO" --branch "$branch" --commit "$sha" \
        --event workflow_dispatch --json databaseId,status,conclusion,url,name \
        --jq "$RC_PUBLIC_CI_RUN_JQ" 2> /dev/null < /dev/null)" || return 1
    ! awk '$2 == "completed" && $3 !~ /^(success|skipped|neutral)$/ { found = 1 } END { exit !found }' <<< "$listed" \
        || return 1
    printf '%s\n' "$sha"
}

# Starts ci.yml on public branch $1 for the platforms in JSON list $2; as a release candidate's
# run, with every package, when $3 is 1.
rc_public_ci_dispatch() {
    local -a extra=()
    [[ "${3:-0}" -eq 0 ]] || extra=(-f candidate=true)
    echo "starting ci.yml on $1 for $2${extra[*]:+ as the release candidate}"
    gh workflow run ci.yml --repo "$PUBLIC_REPO" --ref "$1" -f platforms="$2" "${extra[@]}"
}

# The clock the limits are read on: bash's SECONDS, or the number in RC_PUBLIC_CI_CLOCK.
rc_public_ci_now() {
    if [[ -n "${RC_PUBLIC_CI_CLOCK:-}" ]]; then cat "$RC_PUBLIC_CI_CLOCK"; else echo "$SECONDS"; fi
}

# Whether the restarts' two limits are numbers; checked before anything is exported or watched.
rc_public_ci_limits() {
    [[ "$PUBLIC_CI_RERUNS" =~ ^(0|[1-9][0-9]*)?$ && "$PUBLIC_CI_RUNNER_HOURS" =~ ^(0|[1-9][0-9]*)$ ]] && return 0
    echo "RC_PUBLIC_CI_RERUNS and RC_PUBLIC_CI_RUNNER_HOURS are whole numbers, not '$PUBLIC_CI_RERUNS' and '$PUBLIC_CI_RUNNER_HOURS'" >&2
    return 2
}

# The red jobs of run $1 (its latest attempt) in one line, or nothing: "<name>: <conclusion>
# (<url>)" for the first finished job that is not green and executed a step - a job red long
# before its run ends ends the wait at once - or "no-runner: <name>, <name>" when every red job
# was cancelled without one: GitHub gave it no runner and dropped it from the queue
# (macOS, after 15 minutes: ci/0.17.0, ci/0.18.1, ci/0.19.0). Non-zero when GitHub did not answer.
# shellcheck disable=SC2016  # $red is jq's
rc_public_ci_red_jobs() {
    local jobs
    jobs="$(gh run view "$1" --repo "$PUBLIC_REPO" --json jobs --jq '
        def starved: .conclusion == "cancelled"
            and ([(.steps // [])[] | select((.conclusion // "") != "" and .conclusion != "skipped")] | length) == 0;
        [.jobs[] | select(.status == "completed"
            and .conclusion != "success" and .conclusion != "skipped" and .conclusion != "neutral")] as $red
        | if ($red | length) == 0 then empty
          elif ($red | all(starved)) then "no-runner: " + ([$red[].name] | join(", "))
          else ($red | map(select(starved | not))[0] | "\(.name): \(.conclusion) (\(.url))")
          end' 2> /dev/null < /dev/null)" || return 1
    printf '%s' "${jobs%%$'\n'*}"
}

# The jobs of run $1 that still wait for a runner, "<name>, <name>"; nothing when there is none.
rc_public_ci_queued_jobs() {
    gh run view "$1" --repo "$PUBLIC_REPO" --json jobs \
        --jq '[.jobs[] | select(.status == "queued") | .name] | join(", ")' 2> /dev/null < /dev/null || true
}

# Whether run $1 may be started again: always without RC_PUBLIC_CI_RERUNS, else while fewer than
# that many of the ids $2... are its own.
rc_public_ci_rerun_left() {
    local id="$1" done=0 other
    [[ -n "$PUBLIC_CI_RERUNS" ]] || return 0
    shift
    for other in "$@"; do [[ "$other" != "$id" ]] || done=$((done + 1)); done
    ((done < PUBLIC_CI_RERUNS))
}

# Starts the failed jobs of run $1 again, by the public repository's owner alone: the account is
# asked for each time, hours after the caller checked it. 0 started; 1 not now, GitHub refused or
# did not answer; 2 another account.
rc_public_ci_rerun() {
    local account=0
    rc_public_account || account=$?
    [[ "$account" -eq 0 ]] || return "$account"
    gh run rerun "$1" --repo "$PUBLIC_REPO" --failed < /dev/null || return 1
}

# Decides about run $1, which ended with only jobs that never got a runner, described by $2:
# starts it again and says so in one line, or sets `red`. Works on the variables of
# rc_public_ci_wait, its only caller.
rc_public_ci_starved() {
    local id="$1" what="$2" status=0
    now="$(rc_public_ci_now)"
    [[ -n "$starved_since" ]] || starved_since="$now"
    if ! rc_public_ci_rerun_left "$id" "${reruns[@]}"; then
        red="$what; not started again, RC_PUBLIC_CI_RERUNS is $PUBLIC_CI_RERUNS"
        return 0
    fi
    if ((now - starved_since >= PUBLIC_CI_RUNNER_HOURS * 3600)); then
        red="$what; the ceiling for waiting for a runner is reached (RC_PUBLIC_CI_RUNNER_HOURS, $PUBLIC_CI_RUNNER_HOURS h) after ${#reruns[@]} restart(s)"
        return 0
    fi
    open=1
    rc_public_ci_rerun "$id" || status=$?
    if [[ "$status" -eq 0 ]]; then
        reruns+=("$id")
        grace+=" $id"
        refused=0 last=""
        # The new attempt has the whole time a run may take; the hours above go on.
        ceiling=$((now + PUBLIC_CI_CEILING))
        echo "  $(date +%H:%M:%S) $what; started again: restart ${#reruns[@]}, $(((now - starved_since) / 60)) min after the first end without a runner"
        return 0
    fi
    refused=$((refused + 1))
    if [[ "$status" -eq 2 ]]; then
        red="$what; not started again under another account"
    elif ((refused >= PUBLIC_CI_REFUSALS)); then
        red="$what; the restart was refused $refused times in a row, after ${#reruns[@]} restart(s)"
    else
        echo "  $(date +%H:%M:%S) $what; the restart was refused ($refused of $PUBLIC_CI_REFUSALS), tried again at the next look"
    fi
}

# Waits for the runs on public branch $1 at commit $2 to finish: the dispatched ones, or with $3
# those of workflow $3 its push started (release.yml, $1 the tag). Returns 0 when every
# one succeeded, 1 at once when a job or a run failed - its run's id then in RC_PUBLIC_CI_RED_RUN
# for scripts/ci-log.sh - when no run appeared within RC_PUBLIC_CI_TIMEOUT, or when an attempt was
# still going at RC_PUBLIC_CI_CEILING. A run whose only red jobs never got a runner is no failure:
# once it has ended, its failed jobs are started again (`gh run rerun --failed`) until they run,
# for RC_PUBLIC_CI_RUNNER_HOURS (RC-130-07). Prints what changed.
rc_public_ci_wait() {
    local branch="$1" sha="$2" what="the public CI" kept="; $1 is kept" now deadline ceiling listed last="" seen=0
    local id status conclusion url jobs open settling grace="" red line refused=0 starved_since="" queued
    local -a reruns=() filter=(--event workflow_dispatch)
    if [[ $# -gt 2 ]]; then
        what="$3" kept="" filter=(--workflow "$3" --event push)
    fi
    RC_PUBLIC_CI_RED_RUN=""
    rc_public_ci_limits || return 1
    echo "waiting for $what of $PUBLIC_REPO on $branch at ${sha:0:12} (for as long as it runs)"
    now="$(rc_public_ci_now)"
    deadline=$((now + PUBLIC_CI_TIMEOUT))
    ceiling=$((now + PUBLIC_CI_CEILING))
    while :; do
        listed="$(gh run list --repo "$PUBLIC_REPO" --branch "$branch" --commit "$sha" \
            "${filter[@]}" --json databaseId,status,conclusion,url,name \
            --jq "$RC_PUBLIC_CI_RUN_JQ" 2> /dev/null < /dev/null)" || listed=""
        if [[ -n "$listed" ]]; then
            seen=1
            if [[ "$listed" != "$last" ]]; then
                while IFS= read -r line; do echo "  $(date +%H:%M:%S) run $line"; done <<< "$listed"
                last="$listed"
            fi
            # The runs started again at the last look: the list may not say so yet, once.
            red="" open=0 settling="$grace" grace=""
            while [[ -z "$red" ]] && read -r id status conclusion url _; do
                if [[ "$status" != completed ]]; then
                    open=1
                    jobs="$(rc_public_ci_red_jobs "$id")" || continue
                    # Jobs without a runner wait for their run to end: only then can it run again.
                    if [[ "$jobs" != no-runner:* ]]; then
                        red="$jobs"
                    elif ! rc_public_ci_rerun_left "$id" "${reruns[@]}"; then
                        red="run $id: ${jobs#no-runner: } never got a runner ($url); RC_PUBLIC_CI_RERUNS is $PUBLIC_CI_RERUNS"
                    fi
                elif [[ ! "$conclusion" =~ ^(success|skipped|neutral)$ ]]; then
                    # Just started again, or GitHub does not say which jobs: the next look decides.
                    if [[ " $settling " == *" $id "* ]] || ! jobs="$(rc_public_ci_red_jobs "$id")"; then
                        open=1
                        continue
                    fi
                    if [[ "$jobs" == no-runner:* ]]; then
                        rc_public_ci_starved "$id" "run $id: $conclusion ($url); ${jobs#no-runner: } never got a runner"
                    else
                        red="run $id: $conclusion ($url)${jobs:+; $jobs}"
                    fi
                fi
                # shellcheck disable=SC2034  # read by scripts/public-ci.sh
                [[ -z "$red" ]] || RC_PUBLIC_CI_RED_RUN="$id"
            done <<< "$listed"
            if [[ -n "$red" ]]; then
                echo "$what is red: $red$kept${kept:+ for inspection}" >&2
                return 1
            fi
            if [[ "$open" -eq 0 ]]; then
                echo "$what is green on ${sha:0:12}$([[ ${#reruns[@]} -eq 0 ]] || echo " after ${#reruns[@]} restart(s) for want of a runner")"
                return 0
            fi
        fi
        now="$(rc_public_ci_now)"
        if [[ "$seen" -eq 0 ]] && ((now >= deadline)); then
            echo "no CI run appeared within ${PUBLIC_CI_TIMEOUT}s$kept" >&2
            # A run that never started is nothing the next call should wait for.
            rm -f "$(rc_public_ci_marker "$branch" 2> /dev/null)"
            return 1
        fi
        if ((now >= ceiling)); then
            echo "$what did not finish: the ceiling for one attempt is reached (RC_PUBLIC_CI_CEILING, ${PUBLIC_CI_CEILING}s) after ${#reruns[@]} restart(s)$kept" >&2
            while read -r id status _; do
                [[ -n "$id" && "$status" != completed ]] || continue
                queued="$(rc_public_ci_queued_jobs "$id")"
                [[ -z "$queued" ]] || echo "run $id: still waiting for a runner: $queued" >&2
            done <<< "$listed"
            return 1
        fi
        sleep "$PUBLIC_CI_POLL"
    done
}

# Deletes branch $1 from the public repository and from the local clone, and its run's marker. A
# branch already gone - deleted by the other call that waited for the same run - is no failure.
rc_public_ci_delete() {
    local status=0
    rm -f "$(rc_public_ci_marker "$1" 2> /dev/null)"
    git -C "$PUBLIC_DIR" ls-remote --exit-code --heads origin "refs/heads/$1" > /dev/null 2>&1 || status=$?
    case "$status" in
        0) rc_public_gh_git "$PUBLIC_DIR" push --quiet origin --delete "$1" || return 1 ;;
        2) ;;
        *) return 1 ;;
    esac
    # Before the first release the clone has no main to return to and still stands on the
    # branch; its local ref then stays until the next export.
    git -C "$PUBLIC_DIR" branch -D "$1" > /dev/null 2>&1 || true
    echo "$1 deleted"
}
