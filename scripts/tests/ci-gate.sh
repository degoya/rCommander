#!/usr/bin/env bash
#
# scripts/ci-gate.sh against a stand-in `gh` (RC-120-93), in a throwaway repository: a push to main
# leaves out the images and the plugins that a green run of the same tree checked, and only those;
# another tree, a job that was not in the run and a GitHub that does not answer leave everything
# in; any other event takes the list as it is; a dispatch with codegen-units only measures; a list
# that is none is refused.
#
# Pure bash with git and python3; a second. check.sh --preflight runs it.
#
#   scripts/tests/ci-gate.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"

# What the calls answer after their --jq: runs, tree-<commit>, jobs-<run>; a missing file fails.
export FAKE="$SCRATCH/fake"
mkdir -p "$FAKE" "$SCRATCH/bin" "$SCRATCH/repo"
cat > "$SCRATCH/bin/gh" << 'EOF'
#!/usr/bin/env bash
[[ "$1" == api ]] || exit 9
echo "$2" >> "$FAKE/calls"
case "$2" in
    repos/o/r/actions/workflows/ci.yml/runs\?status=success*) cat "$FAKE/runs" ;;
    repos/o/r/git/commits/*) cat "$FAKE/tree-${2##*/}" ;;
    repos/o/r/actions/runs/*/jobs\?*) name="${2#repos/o/r/actions/runs/}"; cat "$FAKE/jobs-${name%%/*}" ;;
    *) exit 9 ;;
esac
EOF
chmod +x "$SCRATCH/bin/gh"
export PATH="$SCRATCH/bin:$PATH" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
cd "$SCRATCH/repo"
git init -q
echo one > file
git add file
git -c user.name=t -c user.email=t@example.invalid commit -qm one
tree="$(git rev-parse 'HEAD^{tree}')"

export PLATFORMS='["ubuntu-24.04","windows-2025","macos-15"]' CODEGEN_UNITS="" GITHUB_REPOSITORY=o/r \
    GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/main
gate() { "$ROOT/scripts/ci-gate.sh" 2> "$SCRATCH/err" | tr '\n' ' '; }
all='platforms=["ubuntu-24.04","windows-2025","macos-15"] plugins=true codegen-units=[] '

printf '%s\n' "11 aaa" "12 bbb" > "$FAKE/runs"
echo "$tree" > "$FAKE/tree-aaa"
echo 0000000000000000000000000000000000000000 > "$FAKE/tree-bbb"
printf '%s\n' checks "rust (ubuntu-24.04)" "rust (windows-2025)" "rust (macos-15)" plugins > "$FAKE/jobs-11"
printf '%s\n' checks "rust (macos-15-intel)" > "$FAKE/jobs-12"
expect "a green run of the same tree leaves nothing to run" \
    "platforms=[] plugins=false codegen-units=[] " "$(gate)"
expect "a run of another tree is not even read" "" "$(grep runs/12 "$FAKE/calls" || true)"

expect "a ci/ branch is checked in full" "$all" "$(GITHUB_REF=refs/heads/ci/x gate)"
expect "a pull request is checked in full" "$all" "$(GITHUB_EVENT_NAME=pull_request GITHUB_REF=refs/pull/1/merge gate)"
expect "a dispatch on main is checked in full" "$all" "$(GITHUB_EVENT_NAME=workflow_dispatch gate)"

printf '%s\n' checks "rust (windows-2025)" > "$FAKE/jobs-11"
expect "a run of one image leaves out that image alone" \
    'platforms=["ubuntu-24.04","macos-15"] plugins=true codegen-units=[] ' "$(gate)"
# A second green run of the tree with the rest: the two together cover it.
echo "$tree" > "$FAKE/tree-bbb"
printf '%s\n' "rust (ubuntu-24.04)" "rust (macos-15)" plugins > "$FAKE/jobs-12"
expect "two runs add up" "platforms=[] plugins=false codegen-units=[] " "$(gate)"
printf '%s\n' "rust (macos-15-intel)" > "$FAKE/jobs-11"
echo "rust (macos-15-intel)" > "$FAKE/jobs-12"
expect "an image whose name only begins alike does not count" "$all" "$(gate)"

echo two > file
git -c user.name=t -c user.email=t@example.invalid commit -qam two
printf '%s\n' "rust (ubuntu-24.04)" plugins > "$FAKE/jobs-11"
expect "a tree that differs is checked in full" "$all" "$(gate)"
: > "$FAKE/runs"
expect "without a green run everything runs" "$all" "$(gate)"
rm "$FAKE/runs"
expect "when GitHub does not answer everything runs" "$all" "$(gate)"
expect_true "and the run says so" 'grep -q "::warning::ci-gate" "$SCRATCH/err"'

expect "a dispatch with codegen-units only measures" \
    "platforms=[] plugins=false codegen-units=[1,4,16] " \
    "$(GITHUB_EVENT_NAME=workflow_dispatch CODEGEN_UNITS='[1,4,16]' gate)"
expect "a dispatch with scan-measure only measures" \
    "platforms=[] plugins=false codegen-units=[] " \
    "$(GITHUB_EVENT_NAME=workflow_dispatch SCAN_MEASURE=true gate)"
expect "a dispatch without it is checked in full" "$all" \
    "$(GITHUB_EVENT_NAME=workflow_dispatch SCAN_MEASURE=false gate)"
for bad in '[]' '"windows-2025"' 'windows-2025' '["a b"]' '[1]'; do
    PLATFORMS="$bad" run_status "$ROOT/scripts/ci-gate.sh"
    expect_status "platforms $bad is refused" 1
done
for bad in '[]' '["4"]' '[0]' '[true]' '16'; do
    CODEGEN_UNITS="$bad" run_status "$ROOT/scripts/ci-gate.sh"
    expect_status "codegen-units $bad is refused" 1
done

finish_tests ci-gate
