#!/usr/bin/env bash
#
# scripts/migration-pin.sh in a scratch repository: pinning appends and refuses a changed file,
# and `--check` (check.sh --preflight's stage) finds a file without pin, a file that no longer
# matches its pin, and a migration changed together with its pin line against `development`
# (RC-120-35); a branch behind development and a tree without it pass.
#
# bash, git and coreutils; a second.
#
#   scripts/tests/migration-pin.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT

# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"

REPO="$SCRATCH/repo"
M="$REPO/crates/rc-db/migrations"
PINS="$REPO/crates/rc-db/migrations.sha384"
mkdir -p "$REPO/scripts" "$M"
cp "$ROOT/scripts/migration-pin.sh" "$REPO/scripts/"
PIN="$REPO/scripts/migration-pin.sh"
git() { command git -C "$REPO" -c user.name=test -c user.email=test@example.invalid "$@"; }

echo "CREATE TABLE a (x);" > "$M/0001_a.sql"
run_status "$PIN"
expect_status "pinning a new migration" 0
expect_output "names it" "pinned 0001_a.sql"
git init -q -b development
git add -A
git commit -qm start
git switch -q -c feature

run_status "$PIN" --check
expect_status "--check on a clean tree" 0

echo "CREATE TABLE b (y);" > "$M/0002_b.sql"
run_status "$PIN" --check
expect_status "--check: a migration without pin" 1
expect_output "names the script that pins it" "0002_b.sql has no pin"
run_status "$PIN"
expect_status "pinning the new one" 0
run_status "$PIN" --check
expect_status "--check after the pin" 0
git add -A
git commit -qm "a new migration"

cp "$M/0001_a.sql" "$SCRATCH/0001_a.sql"
cp "$PINS" "$SCRATCH/pins"
echo "-- a comment" >> "$M/0001_a.sql"
run_status "$PIN" --check
expect_status "--check: an applied migration changed" 1
run_status "$PIN" 0001_a.sql
expect_status "pinning refuses the changed file" 1
expect_output "and keeps the pin" "The pin stays as it is"

# The pin line moved with the file, as sed -i or an editor would do it: sha384sum agrees with the
# tree, development does not.
sum="$(sha384sum "$M/0001_a.sql" | cut -d' ' -f1)"
awk -v sum="$sum" '$2 == "0001_a.sql" { $1 = sum; print $1 "  " $2; next } { print }' "$SCRATCH/pins" > "$PINS"
expect_true "the moved pin matches the changed file" '(cd "$M" && sha384sum --quiet -c "$PINS")'
run_status "$PIN" --check
expect_status "--check: a pin line changed against development" 1
expect_output "names the migration and the ref" "the pin of 0001_a.sql differs from development's"
run_status "$PIN" --check feature
expect_status "--check against another ref: HEAD has the old pin too" 1
cp "$SCRATCH/0001_a.sql" "$M/0001_a.sql"
cp "$SCRATCH/pins" "$PINS"
run_status "$PIN" --check
expect_status "--check once file and pin are restored" 0

# A branch behind development lacks development's newest migration and its pin: no finding.
git switch -q development
echo "CREATE TABLE c (z);" > "$M/0003_c.sql"
"$PIN" > /dev/null
git add -A
git commit -qm "development moves on"
git switch -q feature
run_status "$PIN" --check
expect_status "--check on a branch behind development" 0

# The public export has no development: the comparison is skipped and said.
run_status "$PIN" --check no-such-ref
expect_status "--check without the ref" 0
expect_output "says the comparison was skipped" "note: no no-such-ref in this repository"
run_status "$PIN" --check a b
expect_status "--check with two refs: usage" 2

finish_tests migration-pin
