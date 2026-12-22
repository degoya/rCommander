#!/usr/bin/env bash
#
# Puts the signed plugins into the packages a release candidate's run built (RC-120-92):
# adopt.yml calls it, for a release with the plugins signed for the tag, for a candidate as a
# rehearsal with the unsigned ones. It compiles nothing.
#
#   scripts/release-adopt.sh <packages dir> <plugins dir> <out dir> <version> <40-hex commit>
#
# Every archive below <packages dir> is taken only when its VERSION.txt names <version>, the
# release profile and <commit>, and its plugins are the ones in <plugins dir> by name and version.
# The Windows zip and the Linux tarballs are copied entry by entry, only plugins/*.rcplug exchanged
# (scripts/lib/swap_plugins.py). The macOS bundle's ad hoc signature covers its plugins, so it is
# unpacked, changed and signed ad hoc again as scripts/package-macos.sh does: on a Mac only.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/package.sh
source "$ROOT/scripts/lib/package.sh"

if [[ $# -ne 5 || ! -d "$1" || ! -d "$2" || ! "$5" =~ ^[0-9a-f]{40}$ ]]; then
    echo "usage: scripts/release-adopt.sh <packages dir> <plugins dir> <out dir> <version> <40-hex commit>" >&2
    exit 2
fi
packages="$(cd "$1" && pwd)"
signed="$(cd "$2" && pwd)"
mkdir -p "$3"
out="$(cd "$3" && pwd)"
version="$4"
commit="$5"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

# Whether VERSION.txt $2 of archive $1 names this release, built from this commit.
built_here() {
    local archive="$1" text="$2" built
    built="$(sed -n 's/^commit //p' <<< "$text" | head -n 1)"
    if [[ "$(head -n 1 <<< "$text")" != "rCommander $version" ]]; then
        echo "::error::$archive is not rCommander $version"
    elif [[ ! "$built" =~ ^[0-9a-f]{8,40}$ || "$commit" != "$built"* ]]; then
        echo "::error::$archive was built from ${built:-no commit}, not from ${commit:0:12}"
    elif ! grep -qE '^target .*, profile release$' <<< "$text"; then
        echo "::error::$archive is no build of the release profile"
    else
        return 0
    fi
    return 1
}

# The names are compared first, so each signed plugin replaces the file of its name.
adopt_bundle() {
    local archive="$1" stage held
    command -v codesign > /dev/null || { echo "::error::$archive needs codesign: run on macOS"; return 1; }
    stage="$(mktemp -d "$scratch/bundle.XXXXXX")" || return 1
    ditto -x -k "$archive" "$stage" || return 1
    codesign --verify --deep --strict "$stage/rCommander.app" || return 1
    held="$stage/rCommander.app/Contents/Resources/plugins"
    if [[ "$(ls "$held")" != "$(ls "$signed")" ]]; then
        echo "::error::$archive holds other plugins than $signed"
        return 1
    fi
    install -m 644 "$signed"/*.rcplug "$held/" || return 1
    codesign --force --deep --sign - "$stage/rCommander.app" || return 1
    codesign --verify --deep --strict "$stage/rCommander.app" || return 1
    rc_package_zip "$stage" rCommander.app "$out/$(basename "$archive")"
}

count=0
while IFS= read -r archive; do
    name="$(basename "$archive")"
    member=""
    [[ "$name" != *-macos-*.zip ]] || member="rCommander.app/Contents/Resources/VERSION.txt"
    text="$(rc_package_version_txt "$archive" "$member")" \
        || { echo "::error::$name has no readable VERSION.txt"; exit 1; }
    built_here "$name" "$text" || exit 1
    [[ ! -e "$out/$name" ]] || { echo "::error::$name is there twice"; exit 1; }
    if [[ -n "$member" ]]; then
        adopt_bundle "$archive" || exit 1
    else
        python3 -I "$ROOT/scripts/lib/swap_plugins.py" "$archive" "$signed" "$out/$name" || exit 1
    fi
    echo "ok   $name with the plugins of $signed"
    count=$((count + 1))
done < <(find "$packages" -type f \( -name 'rcommander-*.zip' -o -name 'rcommander-*.tar.gz' \) | sort)
[[ "$count" -gt 0 ]] || { echo "::error::no package below $packages"; exit 1; }
echo "$count package(s) in $out"
