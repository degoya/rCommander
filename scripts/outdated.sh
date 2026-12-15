#!/usr/bin/env bash
#
# The direct dependencies with a newer major version on crates.io than the manifests allow
# (RC-120-68): what `cargo update` leaves alone and nobody is told about. A major is a new first
# number, or the second one below 1.0. check.sh --full runs it as an advice (`warn` in its
# summary), never as a failure: a new release elsewhere is no defect of this tree.
#
# Read from `cargo update --dry-run --verbose`, which names a newer incompatible version for a
# direct dependency only; nothing is written and nothing compiled. It asks crates.io.
#
#   scripts/outdated.sh
#
# A crate held back on purpose is a row of HELD with its reason: named, not counted. Remove the
# row with the update.
#
# Exit: 0 none (but held ones), 1 some (one line each, then how many), 2 crates.io was not reached.
# Environment:
#   RC_OUTDATED_TIMEOUT  seconds cargo may take, default 60
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"

case "${1:-}" in
    "") ;;
    -h | --help) rc_help_from_header "$0"; exit 0 ;;
    *) echo "usage: scripts/outdated.sh" >&2; exit 2 ;;
esac
cd "$ROOT"

# crate|reason
HELD="pulldown-cmark|waits for iced, whose Markdown preview draws with 0.12"

if ! report="$(timeout "${RC_OUTDATED_TIMEOUT:-60}" cargo update --dry-run --verbose 2>&1)"; then
    printf '%s\n' "$report" | tail -n 3
    echo "not checked: crates.io was not reached"
    exit 2
fi
# "   Unchanged windows v0.62.2 (available: v0.101.0)"
awk -v held="$HELD" '
    BEGIN {
        rows = split(held, row, "\n")
        for (i = 1; i <= rows; i++) { split(row[i], field, "|"); reason[field[1]] = field[2] }
    }
    function series(version, part) {
        sub(/^v/, "", version)
        split(version, part, ".")
        return part[1] == "0" ? "0." part[2] : part[1]
    }
    $1 == "Unchanged" && $4 == "(available:" {
        newest = $5
        sub(/[,)].*/, "", newest)
        if (series($3) != series(newest)) {
            if ($2 in reason) {
                printf "%s %s -> %s held: %s\n", $2, $3, newest, reason[$2]
                next
            }
            printf "%s %s -> %s\n", $2, $3, newest
            count++
        }
    }
    END {
        if (!count) { print "no newer major version of a direct dependency"; exit 0 }
        printf "%d with a newer major version\n", count
        exit 1
    }' <<< "$report"
