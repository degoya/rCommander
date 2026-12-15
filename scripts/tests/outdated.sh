#!/usr/bin/env bash
#
# scripts/outdated.sh with a cargo that prints a made-up report: a new major version is named, a
# new second number only below 1.0, a compatible one never; no network is exit 2. And `advise` of
# scripts/lib/stages.sh: such a run is a `warn` line of the summary, never a failure or a skip.
#
#   scripts/tests/outdated.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"

mkdir "$SCRATCH/bin"
cat > "$SCRATCH/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
[[ "$*" == "update --dry-run --verbose" ]] || exit 9
cat "$RC_TEST_REPORT" >&2
exit "${RC_TEST_EXIT:-0}"
CARGO
chmod +x "$SCRATCH/bin/cargo"
export PATH="$SCRATCH/bin:$PATH" RC_TEST_REPORT="$SCRATCH/report"

cat > "$RC_TEST_REPORT" <<'REPORT'
    Updating crates.io index
     Locking 1 package to latest compatible version
   Unchanged crypto-common v0.1.6 (available: v0.1.7)
   Unchanged ssh-key v0.7.0-rc.13 (available: v0.7.0)
    Updating tar v0.4.46 -> v0.4.47
   Unchanged serde v1.0.1 (available: v1.2.0)
REPORT
run_status "$ROOT/scripts/outdated.sh"
expect_status "compatible versions alone are no advice" 0
expect "and it says so" "no newer major version of a direct dependency" "$output"

cat >> "$RC_TEST_REPORT" <<'REPORT'
   Unchanged windows v0.62.2 (available: v0.101.0)
   Unchanged notify v8.0.0 (available: v9.0.0, requires Rust 1.200)
REPORT
run_status "$ROOT/scripts/outdated.sh"
expect_status "a newer major version is exit 1" 1
expect "each is named, then counted" "windows v0.62.2 -> v0.101.0
notify v8.0.0 -> v9.0.0
2 with a newer major version" "$output"

cat > "$RC_TEST_REPORT" <<'REPORT'
   Unchanged pulldown-cmark v0.12.2 (available: v0.13.6)
REPORT
run_status "$ROOT/scripts/outdated.sh"
expect_status "a crate held back is no advice" 0
expect_output "but named with its reason" "pulldown-cmark v0.12.2 -> v0.13.6 held: waits for iced"
cat >> "$RC_TEST_REPORT" <<'REPORT'
   Unchanged windows v0.62.2 (available: v0.101.0)
REPORT
run_status "$ROOT/scripts/outdated.sh"
expect_status "another crate beside it is" 1
expect_output "and counted alone" "1 with a newer major version"

export RC_TEST_EXIT=101
run_status "$ROOT/scripts/outdated.sh"
expect_status "crates.io not reached is exit 2" 2
expect_output "and said" "not checked: crates.io was not reached"
export RC_TEST_EXIT=0

LOGS="$SCRATCH/logs"
# shellcheck disable=SC2034  # stages.sh reads both
mode=--full only_stage=""
mkdir "$LOGS"
# shellcheck source=../lib/stages.sh
source "$ROOT/scripts/lib/stages.sh"
LANE=1-test
cat > "$RC_TEST_REPORT" <<'REPORT'
   Unchanged windows v0.62.2 (available: v0.101.0)
   Unchanged notify v8.0.0 (available: v9.0.0)
REPORT
advise outdated "$ROOT/scripts/outdated.sh" > "$SCRATCH/advice"
advise fine true >> "$SCRATCH/advice"
cp "$LOGS/summary.1-test" "$LOGS/summary"
expect_true "advice is a warn line with its last line" \
    'grep -qE "^  warn outdated +2 with a newer major version" "$LOGS/summary"'
expect_true "its lines are shown" 'grep -qF "windows v0.62.2 -> v0.101.0" "$SCRATCH/advice"'
expect_true "without any the line is ok" 'grep -qE "^  ok   fine" "$LOGS/summary"'
expect_true "no failure" '[[ ! -s "$LOGS/failures" ]]'
expect "and no skip" 0 "$(rc_skipped)"

finish_tests outdated
