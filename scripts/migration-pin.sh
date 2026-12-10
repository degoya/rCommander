#!/usr/bin/env bash
#
# Pins the checksum of a new SQLite migration in crates/rc-db/migrations.sha384.
#
# sqlx stores the SHA-384 of every migration file it applies and compares it on each start, so a
# database that applied a file refuses to open once a single byte of it changes - a comment
# included. crates/rc-db/tests/db/migration_checksums.rs fails when a file no longer matches its pin
# or has none; that second failure names this script. Pin a migration when you add it.
#
# Usage:
#   scripts/migration-pin.sh                      # pin every migration that has no entry yet
#   scripts/migration-pin.sh 0002_something.sql   # pin exactly these (name or path)
#   scripts/migration-pin.sh --check [<ref>]      # check.sh --preflight's stage, writes nothing
#
# The script only appends. A file whose bytes differ from its pin is refused by name: the fix is
# to restore the file and write a new migration, never to move the pin. The file is plain
# `sha384sum` output, so coreutils verify it too:
#
#   (cd crates/rc-db/migrations && sha384sum -c ../migrations.sha384)
#
# --check: every migration matches its pin and has one, and every pin <ref> (default
# `development`) has for a name stands unchanged here (RC-120-35) - so a migration changed
# together with its pin line is caught too. A tree without <ref> (the public export) skips that
# comparison and says so. Exit 1 on a finding.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MIGRATIONS="$ROOT/crates/rc-db/migrations"
PINS="$ROOT/crates/rc-db/migrations.sha384"
PINS_REL="crates/rc-db/migrations.sha384"

# The pin of migration $1 in the pin file's text $2.
pin_of() {
    awk -v name="$1" '$2 == name { print $1 }' <<< "$2"
}

check() {
    local ref="${1:-development}" status=0 file name sum theirs ours here
    cd "$MIGRATIONS"
    if [[ ! -f "$PINS" ]]; then
        echo "error: $PINS_REL is missing"
        return 1
    fi
    ours="$(cat "$PINS")"
    sha384sum --quiet -c "$PINS" || status=1
    for file in *.sql; do
        [[ -e "$file" ]] || continue
        if [[ -z "$(pin_of "$file" "$ours")" ]]; then
            echo "error: crates/rc-db/migrations/$file has no pin in $PINS_REL: scripts/migration-pin.sh"
            status=1
        fi
    done
    if ! git -C "$ROOT" rev-parse -q --verify "$ref^{commit}" > /dev/null; then
        echo "note: no $ref in this repository; the pins are not compared with it"
        return "$status"
    fi
    theirs="$(git -C "$ROOT" show "$ref:$PINS_REL" 2> /dev/null || true)"
    while read -r sum name; do
        [[ -n "$name" ]] || continue
        here="$(pin_of "$name" "$ours")"
        if [[ -n "$here" && "$here" != "$sum" ]]; then
            echo "error: the pin of $name differs from $ref's. An applied migration never changes -"
            echo "       restore the file and its pin line and put the change in a new migration."
            status=1
        fi
    done <<< "$theirs"
    return "$status"
}

if [[ "${1:-}" == --check ]]; then
    [[ $# -le 2 ]] || { echo "usage: scripts/migration-pin.sh --check [<ref>]" >&2; exit 2; }
    status=0
    check "${2:-}" || status=$?
    exit "$status"
fi

cd "$MIGRATIONS"
touch "$PINS"

if [[ $# -eq 0 ]]; then
    shopt -s nullglob
    names=(*.sql)
else
    names=()
    for argument in "$@"; do
        names+=("$(basename "$argument")")
    done
fi

added=0
failed=0
for name in "${names[@]}"; do
    if [[ ! -f "$name" ]]; then
        echo "error: no migration $name in crates/rc-db/migrations" >&2
        failed=1
        continue
    fi
    sum="$(sha384sum -- "$name" | cut -d' ' -f1)"
    pinned="$(awk -v name="$name" '$2 == name { print $1 }' "$PINS")"
    if [[ -z "$pinned" ]]; then
        printf '%s  %s\n' "$sum" "$name" >> "$PINS"
        echo "pinned $name"
        added=$((added + 1))
    elif [[ "$pinned" != "$sum" ]]; then
        echo "error: $name differs from its pin. An applied migration never changes - restore" >&2
        echo "       its bytes and put the change in a new migration. The pin stays as it is." >&2
        failed=1
    fi
done

# One line per file, ordered by name and therefore by number.
sorted="$(LC_ALL=C sort -k2,2 "$PINS")"
[[ -z "$sorted" ]] || printf '%s\n' "$sorted" > "$PINS"

echo "$added new pin(s) in crates/rc-db/migrations.sha384"
exit "$failed"
