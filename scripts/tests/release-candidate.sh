#!/usr/bin/env bash
#
# The release candidate's way into a release (RC-120-92): scripts/release-candidate-run.sh takes
# only a green, dispatched run of ci.yml on exactly the tag's commit that still holds every
# package, and names no run otherwise; its package names are package.yml's;
# scripts/release-adopt.sh exchanges the plugins of a zip, a tarball and a bundle and nothing
# else but the bundle's signature, and refuses a package of another version, commit or profile,
# with other plugins, or a bundle its signature does not match (RC-120-99); adopting needs no Mac,
# and a candidate's run checks the bundles on two.
#
# Local only: `gh` is a stand-in, the bundle a small one signed by lib/ad_hoc_bundle.py. It runs in
# a few seconds.
#
#   scripts/tests/release-candidate.sh
# shellcheck disable=SC2016,SC2034  # the conditions are single-quoted on purpose: expect_true
# evaluates them, and reads the variables they name
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"

SHA="0123456789abcdef0123456789abcdef01234567"
BIN="$SCRATCH/bin"
mkdir -p "$BIN"
export FAKE="$SCRATCH/gh-answers" PATH="$BIN:$PATH"
mkdir -p "$FAKE"

# --- the run -----------------------------------------------------------------------------------------
# `gh api <path> --jq <filter>`: the JSON of $FAKE/runs or $FAKE/artifacts-<id> through the caller's
# own filter where jq is installed, so the filter is tested as well.
cat > "$BIN/gh" << 'SH'
#!/usr/bin/env bash
case "$2" in
    */workflows/ci.yml/runs*) file="$FAKE/runs" ;;
    */runs/*/artifacts*) id="${2#*/runs/}"; file="$FAKE/artifacts-${id%%/*}" ;;
    *) exit 9 ;;
esac
[[ -e "$file" ]] || exit 1
jq -r "$4" "$file"
SH
chmod +x "$BIN/gh"
packages="$("$ROOT/scripts/release-candidate-run.sh" --packages)"
expect "the packages are package.yml's" \
    "$(sed -n 's/.*{"artifact": "\([^"]*\)".*/package-\1/p' "$ROOT/.github/workflows/package.yml" | sort | paste -sd ' ')" \
    "$(sort <<< "$packages" | paste -sd ' ')"
expect_true "and ci.yml's candidate builds each" \
    'while read -r name; do grep "inputs.candidate && " "$ROOT/.github/workflows/ci.yml" | sed "s/ || .*//" | grep -qF "\"${name#package-}\"" || exit 1; done <<< "$packages"'

# artifacts <run> [<expired name>]: the run holds every package, the named one expired.
artifacts() {
    while read -r name; do
        printf '{"name":"%s","expired":%s}\n' "$name" "$([[ "$name" == "${2:-}" ]] && echo true || echo false)"
    done <<< "$packages" | jq -s '{artifacts: .}' > "$FAKE/artifacts-$1"
}
# runs <id:sha:event:conclusion>...
runs() {
    local run id sha event conclusion
    for run in "$@"; do
        IFS=: read -r id sha event conclusion <<< "$run"
        printf '{"id":%s,"head_sha":"%s","event":"%s","conclusion":"%s"}\n' "$id" "$sha" "$event" "$conclusion"
    done | jq -s '{workflow_runs: .}' > "$FAKE/runs"
}
find_run() { run_status "$ROOT/scripts/release-candidate-run.sh" "${1:-o/r}" "${2:-$SHA}"; }

if command -v jq > /dev/null; then
    find_run
    expect_status "an API that does not answer is no candidate, not a failure" 0
    expect_output "and says why" "could not be read"
    runs
    find_run
    expect_output "no run on the commit" "no green ci.yml run"
    runs "7:${SHA/0/1}:workflow_dispatch:success" "8:$SHA:push:success" "9:$SHA:workflow_dispatch:failure"
    for id in 7 8 9; do artifacts "$id"; done
    find_run
    expect_true "another commit's, a push's and a red run are none" 'grep -qx "run-id=" <<< "$output"'
    runs "12:$SHA:workflow_dispatch:success" "11:$SHA:workflow_dispatch:success"
    artifacts 12 package-macos-x86_64
    artifacts 11
    find_run
    expect_true "the newest green run that still holds every package" 'grep -qx "run-id=11" <<< "$output"'
    expect_output "the one passed over is named" "run 12: missing or expired package-macos-x86_64"
    artifacts 11 package-linux-arm64
    find_run
    expect_true "with one expired in each there is none" 'grep -qx "run-id=" <<< "$output"'
else
    echo "skip the run finder: jq is not installed"
fi
find_run "o/r;x"
expect_status "a repository that is none is refused" 2
find_run o/r main
expect_status "and a commit that is none" 2

# --- the packages --------------------------------------------------------------------------------------
# package <file> <version> <commit> <profile> <plugin version> [<plugin a> <plugin b>]: laid out as
# the package scripts do, a bundle with its signature.
package() {
    python3 -I -B - "$ROOT/scripts/tests/lib" "$@" << 'PY'
import io, os, sys, tarfile, zipfile
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import ad_hoc_bundle
path, version, commit, profile, plugin = Path(sys.argv[2]), *sys.argv[3:7]
a, b = sys.argv[7:9] or ("unsigned a", "unsigned b")
name = path.name.removesuffix(".zip").removesuffix(".tar.gz")
root, program = (("rCommander.app/Contents/Resources", "rCommander.app/Contents/MacOS/rcommander")
                 if "-macos-" in name else (name, f"{name}/rcommander"))
files = {f"{root}/README.md": b"read",
         f"{root}/VERSION.txt": f"rCommander {version}\ncommit {commit}\nbuilt now\ntarget t, profile {profile}\n".encode(),
         f"{root}/plugins/a-{plugin}.rcplug": a.encode(), f"{root}/plugins/b-{plugin}.rcplug": b.encode()}
files = ad_hoc_bundle.sealed(files) if "-macos-" in name else {program: b"\x7fELF" * 9, **files}
path.parent.mkdir(parents=True, exist_ok=True)
if path.suffix == ".zip":
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for entry, data in files.items():
            info = zipfile.ZipInfo(entry, (2026, 1, 2, 3, 4, 6))
            info.external_attr = (0o100755 if entry == program else 0o100644) << 16
            z.writestr(info, data)
else:
    with tarfile.open(path, "w:gz") as t:
        folder = tarfile.TarInfo(name); folder.type = tarfile.DIRTYPE; folder.mode = 0o755; t.addfile(folder)
        for entry, data in files.items():
            info = tarfile.TarInfo(entry); info.size = len(data); info.mtime = 1767323045
            info.mode = 0o755 if entry == program else 0o644
            t.addfile(info, io.BytesIO(data))
PY
}
# listing <archive>: every entry with its mode, its time (not a bundle's) and its content.
listing() {
    python3 -I - "$1" << 'PY'
import sys, tarfile, zipfile
if zipfile.is_zipfile(sys.argv[1]):
    with zipfile.ZipFile(sys.argv[1]) as z:
        for i in sorted(z.infolist(), key=lambda i: i.filename):
            when = "" if i.filename.startswith("rCommander.app") else i.date_time
            if not i.is_dir(): print(i.filename, oct(i.external_attr >> 16 & 0o777), when, z.read(i))
else:
    with tarfile.open(sys.argv[1]) as t:
        for i in t: print(i.name, oct(i.mode), i.mtime, t.extractfile(i).read() if i.isreg() else "")
PY
}
SIGNED="$SCRATCH/signed"
mkdir -p "$SIGNED"
printf 'signed a, longer' > "$SIGNED/a-1.0.0.rcplug"
printf 'signed b' > "$SIGNED/b-1.0.0.rcplug"
adopt() { run_status "$ROOT/scripts/release-adopt.sh" "$1" "$SIGNED" "$2" 9.9.9 "$SHA"; }

bundle=macos/rcommander-9.9.9-macos-aarch64.zip
names=(windows/rcommander-9.9.9-windows-x64.zip linux/rcommander-9.9.9-linux-x64.tar.gz "$bundle")
for name in "${names[@]}"; do package "$SCRATCH/in/$name" 9.9.9 "${SHA:0:8}" release 1.0.0; done
adopt "$SCRATCH/in" "$SCRATCH/out"
expect_status "the packages of this commit are taken" 0
for name in "${names[@]}"; do
    # What the package would be, had it been built and signed with the signed plugins.
    package "$SCRATCH/wanted/$name" 9.9.9 "${SHA:0:8}" release 1.0.0 'signed a, longer' 'signed b'
    expect "$name: the plugins exchanged, a bundle's signature with them, everything else as it was" \
        "$(listing "$SCRATCH/wanted/$name")" "$(listing "$SCRATCH/out/${name##*/}")"
done

# refused <name> <needle> <version> <commit> <profile> <plugin version>
refused() {
    package "$SCRATCH/bad-$1/rcommander-9.9.9-linux-x64.tar.gz" "${@:3}"
    adopt "$SCRATCH/bad-$1" "$SCRATCH/bad-$1-out"
    expect_status "$1: refused" 1
    expect_output "$1: named" "$2"
}
refused version "is not rCommander 9.9.9" 9.9.8 "${SHA:0:8}" release 1.0.0
refused commit "was built from fedcba98" 9.9.9 fedcba98 release 1.0.0
refused dirty "was built from ${SHA:0:8}-dirty" 9.9.9 "${SHA:0:8}-dirty" release 1.0.0
refused profile "no build of the release profile" 9.9.9 "${SHA:0:8}" release-test 1.0.0
refused plugins "holds the plugins" 9.9.9 "${SHA:0:8}" release 0.9.0

# broken <name> <needle> <python>: the bundle with the Python statement run on `files`, its entries.
broken() {
    local file="$SCRATCH/broken-$1/${bundle##*/}"
    mkdir -p "${file%/*}"
    python3 -I - "$SCRATCH/in/$bundle" "$file" "$3" << 'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z: files = {i.filename: z.read(i) for i in z.infolist()}
contents = "rCommander.app/Contents/"
program = contents + "MacOS/rcommander"
exec(sys.argv[3])
with zipfile.ZipFile(sys.argv[2], "w") as z:
    for entry, data in files.items(): z.writestr(entry, data)
PY
    adopt "$SCRATCH/broken-$1" "$SCRATCH/broken-$1-out"
    expect_status "a bundle with $1: refused" 1
    expect_output "a bundle with $1: named" "$2"
    expect "a bundle with $1: nothing written" "" "$(ls "$SCRATCH/broken-$1-out")"
}
broken "a changed program" "page 1 of the program does not match" \
    'd = bytearray(files[program]); d[5000] ^= 1; files[program] = bytes(d)'
broken "a program cut short" "does not end with one code signature" 'files[program] = files[program][:-1]'
broken "a signature that is not ad hoc" "not a plain ad hoc one" \
    'd = files[program]; at = d.index(bytes.fromhex("fade0c02")) + 15; files[program] = d[:at] + b"\0" + d[at + 1:]'
broken "a changed Info.plist" "special slot 1 does not match" 'files[contents + "Info.plist"] += b"\n"'
broken "a changed seal" "special slot 3 does not match" 'files[contents + "_CodeSignature/CodeResources"] += b"\n"'
broken "a changed file" "do not match its seal" 'files[contents + "Resources/README.md"] = b"other"'
broken "a file more" "do not match its seal" 'files[contents + "Resources/more"] = b""'
broken "a file beside Contents" "something beside Contents" 'files["rCommander.app/Info.plist"] = b""'
package "$SCRATCH/broken-plugins/${bundle##*/}" 9.9.9 "${SHA:0:8}" release 0.9.0
adopt "$SCRATCH/broken-plugins" "$SCRATCH/broken-plugins-out"
expect_status "a bundle with other plugins: refused" 1
expect_output "a bundle with other plugins: named" "holds the plugins"

# --- the workflows -------------------------------------------------------------------------------------
expect "adopting takes no Mac" "ubuntu-24.04" \
    "$(sed -n 's/^ *runs-on: //p' "$ROOT/.github/workflows/adopt.yml" | sort -u)"
job="$(sed -n '/^  adopted-bundle:$/,/^  [a-z-]*:$/p' "$ROOT/.github/workflows/ci.yml")"
expect_true "a candidate's run holds both adopted bundles to codesign, each on its own Mac" \
    '[[ "$job" == *"needs: adopt"* && "$job" == *"inputs.candidate"* && "$job" == *"rehearsal-macos-packages"* \
    && "$job" == *"arch: aarch64, os: macos-15 "* && "$job" == *"arch: x86_64, os: macos-15-intel "* \
    && "$job" == *"codesign --verify --deep --strict"* && "$job" == *"--version"* ]]'

mkdir -p "$SCRATCH/none"
adopt "$SCRATCH/none" "$SCRATCH/none-out"
expect_status "a run without packages is refused" 1

finish_tests release-candidate
