#!/usr/bin/env bash
#
# scripts/lib/public-identity.sh (RC-120-98): the identity of a public commit comes from the
# public clone alone, never from the session or the machine; another author, committer or tagger
# than the last release's is refused with both names and no e-mail address, unless
# RC_PUBLIC_IDENTITY_CHANGE says it is meant; a clone without a release says that nothing was
# compared; `gh` signed in as anybody but the owner of the public repository, or saying nothing,
# is refused; a push asks gh for its credential; rc_public_ready names a missing clone.
#
# Local only: scratch repositories and a stand-in `gh`.
#
#   scripts/tests/public-identity.sh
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
unset RC_PUBLIC_REPO RC_PUBLIC_IDENTITY_CHANGE RC_PUBLIC_WIKI_BRANCH
export RC_PUBLIC_DIR="$SCRATCH/public" RC_PUBLIC_WIKI_DIR="$SCRATCH/wiki"
# The machine's own identity, which no public commit may take.
export GIT_CONFIG_GLOBAL="$SCRATCH/gitconfig" GIT_CONFIG_NOSYSTEM=1
git config --global user.name "This Machine"
git config --global user.email machine@example.invalid
# shellcheck source=../lib/public-identity.sh
source "$ROOT/scripts/lib/public-identity.sh"

# release <clone> <tag> <author> <committer> <tagger> [<e-mail of all three>]
release() {
    local mail="${6:-owner@example.invalid}"
    GIT_AUTHOR_NAME="$3" GIT_AUTHOR_EMAIL="$mail" GIT_COMMITTER_NAME="$4" GIT_COMMITTER_EMAIL="$mail" \
        git -C "$1" commit -q --allow-empty -m "Release ${2#v}"
    GIT_COMMITTER_NAME="$5" GIT_COMMITTER_EMAIL="$mail" git -C "$1" tag -a "$2" -m "Release ${2#v}"
}
OWNER="Public Owner"
last() { rc_public_last_release "$PUBLIC_DIR" "$1"; }

# --- the identity --------------------------------------------------------------------------------
git init -q -b main "$PUBLIC_DIR"
run_status rc_public_identity "$PUBLIC_DIR" ""
expect_status "a clone without an identity of its own is refused, whatever the machine's is" 1
expect_output "saying how to set it" "git -C $PUBLIC_DIR config --local user.name"
git -C "$PUBLIC_DIR" config --local user.name "$OWNER"
run_status rc_public_identity "$PUBLIC_DIR" ""
expect_status "a name without an e-mail address is none" 1
public_identity "$PUBLIC_DIR"
run_status rc_public_identity "$PUBLIC_DIR" "$(last v1.0.0)"
expect_status "a clone without a release passes" 0
expect_output "saying that nothing was compared" "no earlier release in $PUBLIC_DIR, so nothing to compare it with"

release "$PUBLIC_DIR" v1.0.0 "$OWNER" "$OWNER" "$OWNER"
run_status rc_public_identity "$PUBLIC_DIR" "$(last v1.1.0)"
expect_status "the last release's identity passes" 0
expect_output "naming it" "'$OWNER', as in v1.0.0"

# differs <role> <author> <committer> <tagger>: v2.0.0 made by those is refused as the last release.
differs() {
    release "$PUBLIC_DIR" v2.0.0 "${@:2}"
    run_status rc_public_identity "$PUBLIC_DIR" "$(last v2.1.0)"
    expect_status "another $1: refused" 1
    expect_output "another $1: both names" "the $1 of v2.0.0 is 'Somebody Else', the identity of $PUBLIC_DIR is '$OWNER'"
    expect "another $1: and only that" 1 "$(grep -c '^!!' <<< "$output")"
    git -C "$PUBLIC_DIR" tag -d v2.0.0 > /dev/null
}
differs author "Somebody Else" "$OWNER" "$OWNER"
differs committer "$OWNER" "Somebody Else" "$OWNER"
differs tagger "$OWNER" "$OWNER" "Somebody Else"

release "$PUBLIC_DIR" v2.0.0 "$OWNER" "$OWNER" "$OWNER" elsewhere@example.invalid
run_status rc_public_identity "$PUBLIC_DIR" "$(last v2.1.0)"
expect_status "the same name with another e-mail address: refused" 1
expect_output "saying so" "but with another e-mail address"
expect_true "without an address" '! grep -q "@" <<< "$output"'
RC_PUBLIC_IDENTITY_CHANGE=1 run_status rc_public_identity "$PUBLIC_DIR" "$(last v2.1.0)"
expect_status "RC_PUBLIC_IDENTITY_CHANGE=1 lets it through" 0
expect_output "and says so" "the public identity changes to '$OWNER'"
expect "the release being exported is not its own predecessor" v1.0.0 "$(last v2.0.0)"
rc_public_find_author "$PUBLIC_DIR"
run_status rc_public_verify_identity "$PUBLIC_DIR" v2.0.0
expect_status "a release staged under another identity is not published" 1
git -C "$PUBLIC_DIR" tag -d v2.0.0 > /dev/null
release "$PUBLIC_DIR" v1.10.0-beta.1 "$OWNER" "$OWNER" "$OWNER"
release "$PUBLIC_DIR" v1.9.0 "$OWNER" "$OWNER" "$OWNER"
expect "the newest release is the highest version" v1.10.0-beta.1 "$(last v2.0.0)"

# --- the account ---------------------------------------------------------------------------------
run_status rc_public_account
expect_status "gh signed in as the public repository's owner passes" 0
FAKE_LOGIN=DEGOYA run_status rc_public_account
expect_status "in any case, as GitHub takes a login" 0
FAKE_LOGIN=somebody run_status rc_public_account
expect_status "another account is refused" 2
expect_output "with both logins" "signed in as 'somebody', but only 'degoya' writes to degoya/rCommander"
FAKE_LOGIN="" run_status rc_public_account
expect_status "a gh that does not answer is refused" 1
expect_output "saying so" "gh does not say which account"
mkdir "$SCRATCH/empty"
PATH="$SCRATCH/empty" run_status rc_public_account
expect_status "no gh is refused" 2

git -C "$PUBLIC_DIR" config --local credential.helper '!f() { echo username=other; echo password=none; }; f'
expect "a push asks gh for its credential, not the configured helper" "username=from-gh" \
    "$(printf 'protocol=https\nhost=github.com\n\n' | rc_public_gh_git "$PUBLIC_DIR" credential fill | grep '^username=')"

# --- before a release ------------------------------------------------------------------------------
run_status rc_public_ready 1.11.0 1
expect_status "no clone of the wiki: refused" 1
expect_output "naming it" "there is no public clone at $PUBLIC_WIKI_DIR"
run_status rc_public_ready 1.11.0-beta.1 1
expect_status "a pre-release exports no wiki" 0
git init -q -b master "$PUBLIC_WIKI_DIR"
run_status rc_public_ready 1.11.0 1
expect_status "a wiki clone without an identity: refused" 1
public_identity "$PUBLIC_WIKI_DIR"
GIT_AUTHOR_NAME="Somebody Else" git -C "$PUBLIC_WIKI_DIR" commit -q --allow-empty -m "Handbook for 1.9.0"
git -C "$PUBLIC_WIKI_DIR" update-ref refs/remotes/origin/master HEAD
run_status rc_public_ready 1.11.0 1
expect_status "a wiki whose last commit is somebody else's: refused" 1
expect_output "naming both" "the author of origin/master is 'Somebody Else', the identity of $PUBLIC_WIKI_DIR is '$OWNER'"
GIT_AUTHOR_NAME="$OWNER" GIT_AUTHOR_EMAIL=owner@example.invalid GIT_COMMITTER_NAME="$OWNER" \
    GIT_COMMITTER_EMAIL=owner@example.invalid git -C "$PUBLIC_WIKI_DIR" commit -q --amend --reset-author --allow-empty -m "Handbook"
git -C "$PUBLIC_WIKI_DIR" update-ref refs/remotes/origin/master HEAD
run_status rc_public_ready 1.11.0 1
expect_status "with everything in place a release may start" 0
FAKE_LOGIN=somebody run_status rc_public_ready 1.11.0 1
expect_status "with another account behind gh not" 1
FAKE_LOGIN=somebody run_status rc_public_ready 1.11.0 0
expect_status "without --push nobody asks gh" 0

finish_tests public-identity
