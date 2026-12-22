#!/usr/bin/env bash
#
# scripts/release-start.sh (RC-100-32): before it detaches anything it refuses, compiling
# nothing, a tree the chain would stop on - not on development, dirty, the tag taken, the
# changelog without the version's entries, the release notes without its section - naming each;
# a complete tree starts the pipeline detached, which writes its PID and, at the end, its exit
# code; --resume starts without the preconditions; a chain still running is not started twice;
# the chain finds the tools in ~/.local/bin and ~/.cargo/bin without a profile having put them on
# PATH; public clones without the last release's identity and another account behind `gh` are
# refused (RC-120-98).
# The pipeline is a stand-in that records its arguments, so no real chain can start from here.
#
#   scripts/tests/release-start.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=lib/public-side.sh
source "$ROOT/scripts/tests/lib/public-side.sh"
fake_gh "$SCRATCH/bin"
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test \
    GIT_COMMITTER_EMAIL=test@example.invalid GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset RC_RELEASE_BRANCH RC_RELEASE_REMOTE_TIMEOUT
# The public clones, with an identity and no release; never the real ones.
export RC_PUBLIC_DIR="$SCRATCH/clone" RC_PUBLIC_WIKI_DIR="$SCRATCH/clone.wiki"
git init -q --bare "$SCRATCH/clone.git"
for clone in "$RC_PUBLIC_DIR" "$RC_PUBLIC_WIKI_DIR"; do
    git clone -q "$SCRATCH/clone.git" "$clone" 2> /dev/null
    public_identity "$clone"
done

BASE="$SCRATCH/base"
mkdir -p "$BASE/scripts/lib"
cp "$ROOT/scripts/release-start.sh" "$BASE/scripts/"
cp "$ROOT/scripts/lib/release-tag.sh" "$ROOT/scripts/lib/release-docs.sh" "$ROOT/scripts/lib/changelog.sh" \
    "$ROOT/scripts/lib/tool-versions.sh" "$ROOT/scripts/lib/common.sh" "$ROOT/scripts/lib/public-identity.sh" "$BASE/scripts/lib/"
cat > "$BASE/scripts/release-pipeline.sh" << 'EOF'
#!/usr/bin/env bash
echo "$*" > "$RC_RELEASE_RUN_DIR/pipeline-args"
echo "$PATH" > "$RC_RELEASE_RUN_DIR/pipeline-path"
exit "${FAKE_PIPELINE_EXIT:-0}"
EOF
chmod +x "$BASE/scripts/release-pipeline.sh"
printf '# Changelog\n\n## [Unreleased]\n\n- A thing.\n\n## [9.9.8] - 2026-10-01\n\n- Older.\n' > "$BASE/CHANGELOG.md"
printf '# Release notes\n\n## 9.9.9\n\n- Something a user notices.\n' > "$BASE/RELEASE-NOTES.md"
git init -q -b development "$BASE"
git -C "$BASE" add -A
git -C "$BASE" commit -qm base

# case <name> [shell run in the copy, then committed]: $tree is the copy, RC_RELEASE_RUN_DIR its
# run directory; release-start.sh is then started with the remaining arguments. A change that
# defines git() as a no-op stays uncommitted.
start_case() {
    local name="$1" change="$2"
    shift 2
    tree="$SCRATCH/$name"
    git clone -q -b development "$BASE" "$tree"
    (cd "$tree" && eval "$change" && { git add -A; git commit -qm change || true; })
    export RC_RELEASE_RUN_DIR="$SCRATCH/run-$name"
    run_status "$tree/scripts/release-start.sh" "$@"
}
# Waits up to ten seconds for the detached chain's exit file.
chain_exit() {
    local _
    for _ in $(seq 1 100); do
        [[ -f "$RC_RELEASE_RUN_DIR/exit" ]] && break
        sleep 0.1
    done
    cat "$RC_RELEASE_RUN_DIR/exit" 2> /dev/null || echo none
}

start_case form ':' 9.9
expect_status "a version that is no release version: usage" 2

start_case complete ':' 9.9.9 --push
expect_status "a complete tree starts the chain" 0
expect_output "naming its PID" "started, detached, as PID"
expect "the chain ends with the pipeline's exit" 0 "$(chain_exit)"
expect "and the pipeline got the version and --push" "9.9.9 --push" "$(cat "$RC_RELEASE_RUN_DIR/pipeline-args")"
expect_true "the chain's output is kept" 'grep -qF "chain ended with exit 0" "$RC_RELEASE_RUN_DIR/chain.log"'

start_case local ':' 9.9.9 --push --local
expect "--local goes to the pipeline as well (RC-120-02)" "9.9.9 --push --local" \
    "$(chain_exit > /dev/null; cat "$RC_RELEASE_RUN_DIR/pipeline-args")"

mkdir -p "$SCRATCH/home"
HOME="$SCRATCH/home" PATH="/usr/local/bin:/usr/bin:/bin" start_case no-profile ':' 9.9.9
expect "a PATH without ~/.local/bin: the chain gets it first" "$SCRATCH/home/.local/bin" \
    "$(chain_exit > /dev/null; cut -d: -f1 "$RC_RELEASE_RUN_DIR/pipeline-path")"
expect_true "and ~/.cargo/bin last" 'grep -q ":$SCRATCH/home/.cargo/bin$" "$RC_RELEASE_RUN_DIR/pipeline-path"'
HOME="$SCRATCH/home" PATH="$SCRATCH/home/.local/bin:/usr/bin:/bin" start_case on-path ':' 9.9.9
expect "already on PATH: not added twice" 1 \
    "$(chain_exit > /dev/null; tr : '\n' < "$RC_RELEASE_RUN_DIR/pipeline-path" | grep -cxF "$SCRATCH/home/.local/bin")"

export FAKE_PIPELINE_EXIT=5
start_case red ':' 9.9.9
expect "a red pipeline's exit is the chain's" 5 "$(chain_exit)"
unset FAKE_PIPELINE_EXIT

start_case dirty 'echo x > stray.txt; git() { :; }' 9.9.9
expect_status "a dirty tree: refused" 1
expect_output "naming the file" "stray.txt"
expect_true "and nothing started" '[[ ! -e "$RC_RELEASE_RUN_DIR/pipeline-args" ]]'

start_case branch 'git switch -q -c other' 9.9.9
expect_status "not on development: refused" 1
expect_output "saying where" "on 'other'"

start_case tagged 'git tag v9.9.9' 9.9.9
expect_status "the tag taken: refused" 1
expect_output "saying so" "tag v9.9.9 already exists"

# --push asks the remotes before anything detaches (RC-110-33).
start_case no-origin 'git remote set-url origin "$PWD/gone.git"' 9.9.9 --push
expect_status "--push with an origin that does not answer: refused" 1
expect_output "naming it" "origin does not answer"
expect_true "and nothing started" '[[ ! -e "$RC_RELEASE_RUN_DIR/pipeline-args" ]]'
start_case no-origin-local 'git remote set-url origin "$PWD/gone.git"' 9.9.9
expect_status "without --push the remote is not asked" 0
chain_exit > /dev/null
start_case remote-tag 'git -C "$BASE" tag v9.9.9' 9.9.9 --push
expect_status "--push with the tag on origin already: refused" 1
expect_output "saying so" "origin already has tag v9.9.9"
git -C "$BASE" tag -d v9.9.9 > /dev/null
git init -q --bare "$SCRATCH/public.git"
git clone -q "$SCRATCH/public.git" "$SCRATCH/public" 2> /dev/null
public_identity "$SCRATCH/public" test test@example.invalid
git -C "$SCRATCH/public" commit -q --allow-empty -m "Release 9.9.9"
git -C "$SCRATCH/public" tag v9.9.9
git -C "$SCRATCH/public" push -q origin v9.9.9
RC_PUBLIC_DIR="$SCRATCH/public" start_case public-tag ':' 9.9.9 --push
expect_status "--push with the tag in the public repository already: refused" 1
expect_output "saying so" "the public repository already has tag v9.9.9"
RC_PUBLIC_DIR="$SCRATCH/public" start_case public-free ':' 9.9.8-beta.1 --push
expect_true "a public repository without the tag does not refuse" \
    '! grep -qF "the public repository" <<< "$output"'
chain_exit > /dev/null

# A notice of ssh or git beside the listing is no tag (RC-120-98), and still in the error message.
REAL_GIT="$(command -v git)"
mkdir -p "$SCRATCH/noisy"
printf '#!/usr/bin/env bash\n[[ " $* " != *" ls-remote "* ]] || echo "a notice from ssh" >&2\nexec "%s" "$@"\n' \
    "$REAL_GIT" > "$SCRATCH/noisy/git"
chmod +x "$SCRATCH/noisy/git"
PATH="$SCRATCH/noisy:$PATH" start_case notice ':' 9.9.9 --push
expect_status "a notice on stderr is not taken for the tag" 0
chain_exit > /dev/null
PATH="$SCRATCH/noisy:$PATH" start_case notice-gone 'git remote set-url origin "$PWD/gone.git"' 9.9.9 --push
expect_true "and is shown when the remote does not answer" \
    '[[ $status -eq 1 ]] && grep -qF "    a notice from ssh" <<< "$output"'

# Who writes in public (RC-120-98), before anything detaches.
RC_PUBLIC_WIKI_DIR="$SCRATCH/none" start_case no-wiki-clone ':' 9.9.9
expect_status "no clone of the public wiki: refused, also without --push" 1
expect_output "naming it" "there is no public clone at $SCRATCH/none"
expect_true "and nothing started" '[[ ! -e "$RC_RELEASE_RUN_DIR/pipeline-args" ]]'
git -C "$SCRATCH/public" tag -d v9.9.9 > /dev/null
git -C "$SCRATCH/public" tag v9.9.7
public_identity "$SCRATCH/public" "Somebody Else"
RC_PUBLIC_DIR="$SCRATCH/public" start_case identity ':' 9.9.9
expect_status "another identity than the last public release's: refused" 1
expect_output "naming both" "the author of v9.9.7 is 'test', the identity of $SCRATCH/public is 'Somebody Else'"
FAKE_LOGIN=somebody start_case account ':' 9.9.9 --push
expect_status "--push while gh is somebody else's: refused" 1
expect_output "with both logins" "signed in as 'somebody', but only 'degoya' writes"
expect_true "and nothing started" '[[ ! -e "$RC_RELEASE_RUN_DIR/pipeline-args" ]]'
FAKE_LOGIN=somebody start_case account-resume ':' 9.9.9 --push --resume
expect_status "a --resume that pushes as well" 1

start_case notes 'printf "# Release notes\n" > RELEASE-NOTES.md' 9.9.9
expect_status "no release notes for the version: refused" 1
expect_output "naming the file" "RELEASE-NOTES.md has no '## 9.9.9' section"

start_case unreleased-empty 'sed -i "/^- A thing.$/d" CHANGELOG.md' 9.9.9
expect_status "nothing to cut into the version: refused" 1
expect_output "naming the changelog" "nothing under '[Unreleased]' to cut into it"

start_case left-behind 'sed -i "s/^## \[9.9.8\]/## [9.9.9] - 2026-10-02\n\n- Done.\n\n## [9.9.8]/" CHANGELOG.md' 9.9.9
expect_status "entries beside an existing version section: refused" 1
expect_output "asking to move them" "move them into the version's section"

start_case resume 'echo x > stray.txt; git() { :; }' 9.9.9 --resume
expect_status "--resume starts without the tree's preconditions" 0
expect "and hands --resume on" "9.9.9 --resume" "$(chain_exit > /dev/null; cat "$RC_RELEASE_RUN_DIR/pipeline-args")"

export RC_RELEASE_RUN_DIR="$SCRATCH/run-busy"
mkdir -p "$RC_RELEASE_RUN_DIR"
echo "$$" > "$RC_RELEASE_RUN_DIR/pid"
run_status "$SCRATCH/complete/scripts/release-start.sh" 9.9.9
expect_status "a chain still running is not started twice" 1
expect_output "naming it" "already running as PID $$"

finish_tests release-start
