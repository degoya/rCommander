# shellcheck shell=bash
#
# The public side of the release tests (RC-120-98): a `gh` that says who it is signed in as, and
# the identity a public clone carries. Sourced, never run.
#
#   source "$ROOT/scripts/tests/lib/public-side.sh"
#   fake_gh "$SCRATCH/bin"       # gh on PATH: `api user` prints $FAKE_LOGIN (degoya), exit 1 when it
#                                # is empty; `auth git-credential get` answers as "from-gh"; every
#                                # other call is refused
#   public_identity <clone> ["<name>" ["<e-mail>"]]   # sets it in the clone itself

export FAKE_LOGIN=degoya RC_PUBLIC_CI_AUTH_PAUSE=0

fake_gh() {
    mkdir -p "$1"
    cat > "$1/gh" << 'SH'
#!/usr/bin/env bash
case "$*" in
    "api user --jq .login") [[ -n "$FAKE_LOGIN" ]] || exit 1; echo "$FAKE_LOGIN" ;;
    "auth git-credential get") printf 'username=from-gh\npassword=none\n' ;;
    *) echo "unexpected gh $*" >&2; exit 9 ;;
esac
SH
    chmod +x "$1/gh"
    export PATH="$1:$PATH"
}

public_identity() {
    git -C "$1" config --local user.name "${2:-Public Owner}"
    git -C "$1" config --local user.email "${3:-owner@example.invalid}"
}
