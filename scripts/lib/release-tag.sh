# shellcheck shell=bash
#
# The one form of a release version (RC-100-32, as rDownloader): `X.Y.Z` for a release, and
# `X.Y.Z-beta.N` for a pre-release, nothing else. The release scripts refuse every other form
# with rc_release_version and ask rc_is_prerelease what a beta leaves out (the merge into main,
# the wiki and the website).
#
#   source "$ROOT/scripts/lib/release-tag.sh"
#   rc_release_version 0.9.0-beta.2   # true; false for 0.9.0-rc.1, 0.9, v0.9.0
#   rc_is_prerelease 0.9.0-beta.2     # true; false for 0.9.0
#   rc_release_base 0.9.0-beta.2      # 0.9.0
#   rc_stable_version 0.9.0           # true; false for 0.9.0-beta.2
#
# It is the one rule for a version everywhere (RC-120-38): scripts/set-version.sh writes nothing
# else, the packaging and release scripts take nothing else, and the workflows ask
# `scripts/release-channels.sh tags` instead of a pattern of their own. RC_VERSION_CORE is the
# `X.Y.Z` every form begins with, written once (RC-110-33).

RC_VERSION_CORE='(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)'
RC_RELEASE_VERSION_PATTERN="^${RC_VERSION_CORE}(-beta\.[1-9][0-9]*)?\$"
rc_release_version() { [[ "${1:-}" =~ $RC_RELEASE_VERSION_PATTERN ]]; }
rc_is_prerelease() { rc_release_version "${1:-}" && [[ "$1" == *-beta.* ]]; }
rc_release_base() { printf '%s\n' "${1%%-*}"; }
rc_stable_version() { rc_release_version "${1:-}" && [[ "$1" != *-* ]]; }
