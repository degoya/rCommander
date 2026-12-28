#!/usr/bin/env bash
#
# The screenshots of the website and the wiki, taken on Windows from WSL (RC-100-45): builds and
# starts rcommander.exe through scripts/run-windows.sh with the hidden flag
# `--screenshots <scenes.json> --out <dir> --demo-root <dir>`, waits for the run's
# screenshots.json, and fetches the pictures to artifacts/screenshots/<version>/. The window runs
# on a throwaway profile and a demo tree; it never sees the person's database or files.
# Where WSL mounts C: read-only (RC-110-52), the run reads the scenes from and writes its pictures
# to artifacts/screenshots/<version>-raw/ through \\wsl.localhost, run-windows.sh prints the
# PowerShell command that starts it, and this waits for whoever pastes it.
#
# Usage:
#   scripts/screenshots.sh [--release] [--deliver] [--timeout <seconds>]
#
#   --release   a release build (default: debug)
#   --deliver   also copy the pictures to the wiki (images/screenshots/), and those the website
#               has already to it (public/screenshots/)
#   --timeout   how long to wait for the run (default 600 s)
#
# The scenes are scripts/screenshots/scenes.json, their alt texts scripts/screenshots/alts.json.
# Environment: RC_SHOTS_DEMO_ROOT (default C:\rCommander-Demo, a folder that must not exist or
# be empty; the run removes it), RC_WEBSITE_DIR (default ../rcommander-website) and RC_WIKI
# (default ../rcommander.wiki, as for the generators; RC_WIKI_DIR is its old name, taken until
# 0.38), both beside the main checkout - also from a worktree.
#
# Takes the build lock through run-windows.sh - never wrap it in flock. Close a running
# rcommander.exe first: it locks the file the build replaces.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
SCENES="$ROOT/scripts/screenshots/scenes.json"
MANIFEST="screenshots.json"

usage() {
    echo "usage: scripts/screenshots.sh [--release] [--deliver] [--timeout <seconds>]" >&2
    exit 2
}

# Sets RELEASE, DELIVER and TIMEOUT from the arguments.
parse_args() {
    RELEASE=0
    DELIVER=0
    TIMEOUT=600
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --release) RELEASE=1; shift ;;
            --deliver) DELIVER=1; shift ;;
            --timeout)
                [[ $# -ge 2 && "$2" =~ ^[1-9][0-9]{0,4}$ ]] || usage
                TIMEOUT="$2"
                shift 2
                ;;
            *) usage ;;
        esac
    done
}

# The folders the pictures go to: the artifacts of <version>, the website's and the wiki's (the
# website and the wiki beside the main checkout, also from a feature worktree).
artifacts_dir() { echo "$ROOT/artifacts/screenshots/$1"; }
website_dir() { echo "${RC_WEBSITE_DIR:-$(rc_main_checkout "$ROOT")/../rcommander-website}/public/screenshots"; }
wiki_dir() { echo "$(RC_WIKI="${RC_WIKI:-${RC_WIKI_DIR:-}}" rc_wiki_dir "$ROOT")/images/screenshots"; }

# Where a run reads its scenes and writes its pictures (<work>/scenes.json, <work>/out/) when C: is
# read-only from WSL: beside the version's artifacts.
raw_dir() { echo "$ROOT/artifacts/screenshots/$1-raw"; }

# Prepares <work> for a run: an empty out/ and the scenes beside it; fails where it cannot write.
stage() {
    local work="$1"
    rm -rf "$work/out" && mkdir -p "$work/out" && cp "$SCENES" "$work/scenes.json"
}

# The PNGs a manifest lists, one name a line, after checking it: a run that failed, a name that
# is no plain <scene>.png or a picture missing in <out> fails. A scene the run skipped on this
# machine (one naming {wsl} without WSL) is said on stderr; the website and the wiki keep its
# picture from before.
listed_shots() {
    local manifest="$1" out="$2"
    python3 -B -I - "$manifest" "$out" << 'EOF'
import json, os, re, sys
manifest, out = sys.argv[1], sys.argv[2]
with open(manifest, encoding="utf-8") as handle:
    data = json.load(handle)
if data.get("ok") is not True:
    sys.exit(f"the run failed: {data.get('error', 'no reason given')}")
shots = data.get("shots")
if not isinstance(shots, list) or not shots:
    sys.exit("the manifest lists no pictures")
for shot in shots:
    name = shot.get("file") if isinstance(shot, dict) else None
    if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}\.png", name):
        sys.exit(f"the manifest names {name!r}, no plain <scene>.png")
    if not os.path.isfile(os.path.join(out, name)):
        sys.exit(f"{name} is listed but missing")
    print(name)
skipped = data.get("skipped", [])
if not isinstance(skipped, list):
    sys.exit("the manifest's skipped scenes are no list")
for skip in skipped:
    skip = skip if isinstance(skip, dict) else {}
    print(f"-- scene {skip.get('name')!r} skipped: {skip.get('reason', 'no reason given')}",
          file=sys.stderr)
EOF
}

# Copies the pictures of <manifest> from <out> into <dest>, replacing the PNGs there, and the
# manifest beside them.
collect() {
    local manifest="$1" out="$2" dest="$3" names name
    names="$(listed_shots "$manifest" "$out")" || return 1
    mkdir -p "$dest"
    find "$dest" -maxdepth 1 -type f -name '*.png' -delete
    while IFS= read -r name; do
        cp "$out/$name" "$dest/$name"
    done <<< "$names"
    cp "$manifest" "$dest/$MANIFEST"
}

# Copies the PNGs of <from> into the wiki's folder and renews those the website has: it shows only
# some of them, a new one is put there by hand. A checkout that is not there is refused, nothing is
# copied then.
deliver() {
    local from="$1" target repo picture
    for target in "$(website_dir)" "$(wiki_dir)"; do
        repo="$(dirname "$(dirname "$target")")"
        if [[ ! -d "$repo" ]]; then
            echo "!! $repo is not there: nothing delivered" >&2
            return 1
        fi
    done
    target="$(wiki_dir)"
    mkdir -p "$target"
    cp "$from"/*.png "$target/"
    echo "==> delivered to $target"
    target="$(website_dir)"
    for picture in "$from"/*.png; do
        if [[ -f "$target/$(basename "$picture")" ]]; then
            cp "$picture" "$target/"
        fi
    done
    echo "==> renewed in $target"
}

main() {
    parse_args "$@"
    # shellcheck source=lib/workspace-version.sh
    source "$ROOT/scripts/lib/workspace-version.sh"
    local version cmd localappdata work windows_work demo_root start waited
    version="$(rc_workspace_version < "$ROOT/Cargo.toml")"
    [[ -n "$version" ]] || { echo "!! no workspace version in Cargo.toml" >&2; exit 1; }
    cmd="$(command -v cmd.exe || echo /mnt/c/Windows/System32/cmd.exe)"
    if ! command -v wslpath > /dev/null 2>&1 || [[ ! -e "$cmd" ]]; then
        echo "!! wslpath or cmd.exe not found: this needs WSL" >&2
        exit 1
    fi
    # cmd.exe started from a WSL directory warns about UNC paths; from /mnt/c it does not.
    localappdata="$(cd /mnt/c && "$cmd" /d /c 'echo %LOCALAPPDATA%' 2> /dev/null | tr -d '\r')"
    if [[ -z "$localappdata" || "$localappdata" == "%LOCALAPPDATA%" ]]; then
        echo "!! could not read %LOCALAPPDATA% through cmd.exe" >&2
        exit 1
    fi
    work="$(wslpath -u "$localappdata")/rcommander-dev/screenshots"
    if ! stage "$work" 2> /dev/null; then
        # C: is read-only from WSL (RC-110-52): the run reads the scenes from this checkout and
        # writes its pictures into it, through \\wsl.localhost.
        work="$(raw_dir "$version")"
        stage "$work"
    fi
    windows_work="$(wslpath -w "$work")"
    demo_root="${RC_SHOTS_DEMO_ROOT:-C:\\rCommander-Demo}"

    local build=() status=0
    [[ "$RELEASE" -eq 1 ]] && build=(--release)
    "$ROOT/scripts/run-windows.sh" "${build[@]}" -- --screenshots "$windows_work\\scenes.json" \
        --out "$windows_work\\out" --demo-root "$demo_root" || status=$?
    # 3: built, not started, the PowerShell command printed (a read-only C:) - the person who runs
    # it is waited for.
    [[ "$status" -eq 0 || "$status" -eq 3 ]] || exit "$status"

    echo "==> waiting up to ${TIMEOUT}s for $windows_work\\out\\$MANIFEST"
    start="$SECONDS"
    while [[ ! -f "$work/out/$MANIFEST" ]]; do
        waited=$((SECONDS - start))
        if [[ "$waited" -ge "$TIMEOUT" ]]; then
            echo "!! no $MANIFEST after ${TIMEOUT}s; the window may still be open" >&2
            exit 1
        fi
        sleep 2
    done
    # The window writes the manifest last, after it closed; a moment for the file to settle.
    sleep 1

    local dest
    dest="$(artifacts_dir "$version")"
    collect "$work/out/$MANIFEST" "$work/out" "$dest"
    echo "==> $(find "$dest" -maxdepth 1 -name '*.png' | wc -l | tr -d ' ') pictures in $dest"
    if [[ "$DELIVER" -eq 1 ]]; then
        deliver "$dest"
    fi
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi
