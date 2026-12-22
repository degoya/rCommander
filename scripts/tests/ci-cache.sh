#!/usr/bin/env bash
#
# scripts/ci-cache.sh (RC-120-93): `stale` names all but the newest of each family - the test cache
# of each runner, the fuzz corpus - whatever the order of the lines; `prune` deletes just those of
# the ref it is given, goes on after one that fails, and fails itself when the list does not come.
#
# A stand-in `gh`; bash and python3. check.sh --preflight runs it.
#
#   scripts/tests/ci-cache.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
CACHE="$ROOT/scripts/ci-cache.sh"
export FAKE="$SCRATCH"

cat > "$SCRATCH/caches" << 'EOF'
3 2026-12-16T10:00:00Z v0-rust-rust-tests-Linux-x64-800c92ec-db577214
1 2026-12-01T10:00:00Z v0-rust-rust-tests-Linux-x64-800c92ec-11112222
2 2026-12-02T10:00:00Z v0-rust-rust-tests-Linux-arm64-800c92ec-11112222
4 2026-12-16T11:00:00Z v0-rust-rust-tests-Darwin-x64-0a0b0c0d-db577214
5 2026-12-15T11:00:00Z v0-rust-rust-tests-Darwin-x64-99999999-db577214
6 2026-12-14T10:00:00Z fuzz-corpus-50607802466
7 2026-12-07T10:00:00Z fuzz-corpus-50107802466
8 2026-12-07T10:00:00Z codeql-overlay-base-database-1
EOF
expect "all but the newest of each family are stale" \
    "1 v0-rust-rust-tests-Linux-x64-800c92ec-11112222
5 v0-rust-rust-tests-Darwin-x64-99999999-db577214
7 fuzz-corpus-50107802466" "$("$CACHE" stale < "$SCRATCH/caches" | sort -n)"
expect "no cache, nothing stale" "" "$(echo | "$CACHE" stale)"

mkdir "$SCRATCH/bin"
cat > "$SCRATCH/bin/gh" << 'EOF'
#!/usr/bin/env bash
if [[ "$*" == *"--method DELETE"* ]]; then
    echo "$4" >> "$FAKE/deleted"
    [[ "$4" != */1 ]]
else
    echo "$*" >> "$FAKE/listed"
    [[ ! -e "$FAKE/down" ]] && cat "$FAKE/caches"
fi
EOF
chmod +x "$SCRATCH/bin/gh"
export PATH="$SCRATCH/bin:$PATH"
run_status "$CACHE" prune o/r refs/heads/main
expect_status "prune passes, a cache that would not go included" 0
expect_output "which it names" "::warning::ci-cache: v0-rust-rust-tests-Linux-x64-800c92ec-11112222 was not deleted"
expect "it deletes the stale ones" \
    "repos/o/r/actions/caches/1 repos/o/r/actions/caches/5 repos/o/r/actions/caches/7 " \
    "$(sort "$SCRATCH/deleted" | tr '\n' ' ')"
expect_true "of the ref alone" 'grep -qF "ref=refs/heads/main" "$SCRATCH/listed"'
sed -i '/^[157] /d' "$SCRATCH/caches"
rm "$SCRATCH/deleted"
run_status "$CACHE" prune o/r refs/heads/main
expect_true "one generation is left alone" '[[ $status -eq 0 && ! -e "$SCRATCH/deleted" ]]'
touch "$SCRATCH/down"
run_status "$CACHE" prune o/r refs/heads/main
expect_status "a list that does not come fails the run" 1
run_status "$CACHE" prune o/r
expect_status "a missing ref is a usage error" 2

finish_tests ci-cache
