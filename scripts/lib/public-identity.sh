# shellcheck shell=bash
#
# Who writes in public (RC-120-98): the identity a public commit and tag carry, and the account
# behind `gh` that writes to GitHub. Release 0.44.0's candidate first carried the identity of the
# machine it was cut on, which the exports took from the private checkout. Since then:
#
#   * the identity is what is set in the public clone itself (`git config --local`), nothing else;
#   * it is compared with the author, the committer and the tagger of the last release there;
#   * `gh` has to be signed in as the owner of the public repository before anything is written.
#
# Sourced, never run: by lib/public.sh (the exports), lib/public-ci.sh, scripts/release-start.sh
# and the chain's preflight. Every function returns non-zero on a refusal, with the reason; no
# message holds an e-mail address or a token.
#
#   rc_public_ready <version> <push 0|1>   # all of it, read-only, before a release starts
#
# Environment:
#   RC_PUBLIC_REPO        the public GitHub repository (degoya/rCommander); its owner is the
#                         account `gh` has to be signed in as
#   RC_PUBLIC_DIR         its local clone (~/projects/rCommander-public)
#   RC_PUBLIC_WIKI_DIR    the clone of its wiki (~/projects/rCommander-public.wiki)
#   RC_PUBLIC_WIKI_BRANCH the branch GitHub renders of it (master)
#   RC_PUBLIC_IDENTITY_CHANGE  1: the identity differs from the last release's on purpose
#   RC_PUBLIC_CI_AUTH_TIMEOUT, RC_PUBLIC_CI_AUTH_PAUSE  seconds one question to `gh` may take
#                         (30), and between its three tries (10)

# shellcheck source=release-tag.sh
source "$(dirname "${BASH_SOURCE[0]}")/release-tag.sh"

PUBLIC_REPO="${RC_PUBLIC_REPO:-degoya/rCommander}"
PUBLIC_DIR="${RC_PUBLIC_DIR:-$HOME/projects/rCommander-public}"
PUBLIC_WIKI_DIR="${RC_PUBLIC_WIKI_DIR:-$HOME/projects/rCommander-public.wiki}"
PUBLIC_WIKI_BRANCH="${RC_PUBLIC_WIKI_BRANCH:-master}"

# Sets AUTHOR_NAME and AUTHOR_EMAIL from the identity set in the public clone $1 itself. The
# machine's or the private checkout's own is never taken.
rc_public_find_author() {
    AUTHOR_NAME="$(git -C "$1" config --local user.name || true)"
    AUTHOR_EMAIL="$(git -C "$1" config --local user.email || true)"
    [[ -z "$AUTHOR_NAME" || -z "$AUTHOR_EMAIL" ]] || return 0
    echo "!! $1 has no identity of its own; nothing is committed. Set the public one there, once:" >&2
    echo "   git -C $1 config --local user.name <name>; the same for user.email" >&2
    return 1
}

# The newest release tag of clone $1 other than $2, the one being exported: a release staged there
# would otherwise be compared with itself.
rc_public_last_release() {
    git -C "$1" -c versionsort.suffix=- for-each-ref --sort=-version:refname \
        --format='%(refname:short)' 'refs/tags/v[0-9]*' | grep -vxF -- "$2" | sed -n 1p
}

# The people of ref $2 in clone $1, one "<role><tab><name><tab><e-mail>" each: the author and the
# committer of its commit and, for an annotated tag, the tagger.
rc_public_people() {
    git -C "$1" log -1 --format='author%x09%an%x09%ae%ncommitter%x09%cn%x09%ce' "$2^{commit}" -- || return 1
    git -C "$1" for-each-ref --format='%(if)%(taggername)%(then)tagger%09%(taggername)%09%(taggeremail:trim)%(end)' \
        "refs/tags/$2" | sed '/^$/d'
}

# Whether everybody of ref $2 in clone $1 is AUTHOR_NAME with AUTHOR_EMAIL; names who is not.
rc_public_same_people() {
    local people role name email same=0
    people="$(rc_public_people "$1" "$2")" || { echo "!! cannot read $2 in $1" >&2; return 1; }
    while IFS=$'\t' read -r role name email; do
        if [[ "$name" != "$AUTHOR_NAME" ]]; then
            echo "!! the $role of $2 is '$name', the identity of $1 is '$AUTHOR_NAME'" >&2
            same=1
        elif [[ "$email" != "$AUTHOR_EMAIL" ]]; then
            echo "!! the $role of $2 is '$name' as in $1, but with another e-mail address" >&2
            same=1
        fi
    done <<< "$people"
    return "$same"
}

# The identity of clone $1 (rc_public_find_author), held to the people of its last release $2 - a
# tag, or a branch for the wiki. Without one, the first release, only the identity is required.
rc_public_identity() {
    rc_public_find_author "$1" || return 1
    if [[ -z "$2" ]] || ! git -C "$1" rev-parse --verify --quiet "$2^{commit}" > /dev/null; then
        echo "==> the public identity: '$AUTHOR_NAME'; no earlier release in $1, so nothing to compare it with"
        return 0
    fi
    if rc_public_same_people "$1" "$2"; then
        echo "==> the public identity: '$AUTHOR_NAME', as in $2"
        return 0
    fi
    if [[ "${RC_PUBLIC_IDENTITY_CHANGE:-0}" == 1 ]]; then
        echo "==> the public identity changes to '$AUTHOR_NAME' (RC_PUBLIC_IDENTITY_CHANGE=1)"
        return 0
    fi
    echo "   Nothing is committed. Correct the identity (git -C $1 config --local user.name, user.email)," >&2
    echo "   or change it on purpose with RC_PUBLIC_IDENTITY_CHANGE=1." >&2
    return 1
}

# What was committed as ref $2 in clone $1 - by this run, or staged by an earlier one - carries
# the clone's identity.
rc_public_verify_identity() {
    rc_public_same_people "$1" "$2" && return 0
    echo "   $2 was committed in $1 under another identity; it is not published." >&2
    echo "   Unpushed, it can go: delete the tag there and reset the branch to origin's, then export again." >&2
    return 1
}

# Whether `gh` is signed in as the owner of the public repository: 0 yes; 2 no gh or another
# account; 1 when gh did not say (three tries). It asks with the token gh itself would write with.
rc_public_account() {
    local owner="${PUBLIC_REPO%%/*}" login="" attempt
    command -v gh > /dev/null || { echo "gh is required to write to $PUBLIC_REPO" >&2; return 2; }
    for attempt in 1 2 3; do
        [[ "$attempt" -eq 1 ]] || sleep "${RC_PUBLIC_CI_AUTH_PAUSE:-10}"
        # gh prints an API error's body on stdout, hence only the answer of a call that succeeded.
        login="$(timeout "${RC_PUBLIC_CI_AUTH_TIMEOUT:-30}" gh api user --jq .login 2> /dev/null < /dev/null)" \
            && [[ -n "$login" ]] && break
        login=""
    done
    if [[ -z "$login" ]]; then
        echo "!! gh does not say which account it is signed in as (gh auth status); nothing is written to GitHub" >&2
        return 1
    fi
    [[ "${login,,}" != "${owner,,}" ]] || return 0
    echo "!! gh is signed in as '$login', but only '$owner' writes to $PUBLIC_REPO; nothing was written" >&2
    return 2
}

# git in clone $1 with gh's credential instead of the configured helpers, so a push over https is
# made by the account rc_public_account checked. An ssh remote takes no notice of it.
rc_public_gh_git() {
    local dir="$1"
    shift
    git -C "$dir" -c credential.helper= -c credential.helper='!gh auth git-credential' "$@"
}

# Before release $1 starts, without a write or a fetch: both public clones exist and carry the
# identity of their last release - the wiki's not for a pre-release, which exports none - and
# with $2 = 1 `gh` is the owner's. Names every finding. The exports ask again, after their fetch.
rc_public_ready() {
    local version="$1" push="$2" dir refused=0
    local -a clones=("$PUBLIC_DIR")
    rc_is_prerelease "$version" || clones+=("$PUBLIC_WIKI_DIR")
    for dir in "${clones[@]}"; do
        if [[ ! -d "$dir/.git" ]]; then
            echo "!! there is no public clone at $dir: clone it, then set user.name and user.email in it" >&2
            echo "   (git -C $dir config --local ...); a release commits there" >&2
            refused=1
        elif [[ "$dir" == "$PUBLIC_DIR" ]]; then
            rc_public_identity "$dir" "$(rc_public_last_release "$dir" "v$version")" || refused=1
        else
            rc_public_identity "$dir" "origin/$PUBLIC_WIKI_BRANCH" || refused=1
        fi
    done
    [[ "$push" -eq 0 ]] || rc_public_account || refused=1
    return "$refused"
}
