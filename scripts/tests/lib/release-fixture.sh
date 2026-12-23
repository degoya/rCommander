# shellcheck shell=bash
#
# A throwaway repository the release scripts run in (scripts/tests/release-pipeline.sh,
# release-evidence.sh): the real release-pipeline.sh, tag-release.sh and their libraries copied in,
# every script they call a stand-in that prints what it was asked and, for the packages, writes an
# archive the way the real ones lay it out. Nothing builds, nothing leaves the machine: `origin` is
# a bare repository beside it, and the tools the preflight asks for are stand-ins on PATH.
#
#   source "$ROOT/scripts/tests/lib/release-fixture.sh"
#   release_fixture <dir>     # makes <dir>/tree (on development), <dir>/origin.git and the public
#                             # clones <dir>/public and <dir>/public.wiki, each with an identity
#
# Stand-ins read FAKE_FAIL_CHECK (check.sh --full exits 3 while the file exists), FAKE_STRAY
# (check.sh --full leaves stray.txt in the tree), FAKE_SNEAK (package-windows.sh commits a change
# of its own), FAKE_FAIL_PUBLIC_CI (public-ci.sh exits 1 while it exists), FAKE_FAIL_RELEASE_RUN
# (public-ci.sh --release does), FAKE_NO_PACKAGES (the
# gh stand-in's `run download` writes no Linux tarball), FAKE_REFUSE_SITE (update-website.sh
# --push exits 4: its push alone was refused) and FAKE_FAIL_PUBLISH (export-public.sh --push exits 1); every call of a publishing script, and of `gh run download`, is appended to
# $FAKE_CALLS.
# shellcheck disable=SC2016  # the stand-ins' bodies are single-quoted on purpose: they expand when run

export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test \
    GIT_COMMITTER_EMAIL=test@example.invalid GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export RC_NO_LOCK=1 RC_MIN_FREE_MB=0 RC_NO_SCCACHE=1 RC_RELEASE_CI_POLL=0.1

# A stand-in script $1 with the body $2, executable.
fake() {
    printf '#!/usr/bin/env bash\nset -euo pipefail\n%s\n' "$2" > "$1"
    chmod +x "$1"
}

release_fixture() {
    local dir="$1" tree="$1/tree" bin="$1/bin" file
    mkdir -p "$tree/scripts/lib" "$bin"
    cp "$ROOT/scripts/release-pipeline.sh" "$ROOT/scripts/tag-release.sh" \
        "$ROOT/scripts/release-candidate-run.sh" "$tree/scripts/"
    for file in common lock release-tag release-plan release-evidence release-docs release-steps-build \
        release-steps-publish changelog package workspace-version public-identity; do
        cp "$ROOT/scripts/lib/$file.sh" "$tree/scripts/lib/"
    done
    export FAKE_CALLS="$dir/calls" FAKE_FAIL_CHECK="$dir/fail-check" FAKE_FAIL_PUBLIC_CI="$dir/fail-ci"
    export FAKE_STRAY="$dir/stray" FAKE_SNEAK="$dir/sneak" FAKE_FAIL_PUBLISH="$dir/fail-publish"
    export FAKE_FAIL_RELEASE_RUN="$dir/fail-release-run"
    export FAKE_NO_PACKAGES="$dir/no-packages" FAKE_REFUSE_SITE="$dir/refuse-site"

    # The tools the preflight asks for, and a pgrep that sees no other cargo job.
    fake "$bin/cargo" 'case "$*" in "xwin --version") echo "cargo-xwin 0.0.0" ;; *) echo "cargo 0.0.0" ;; esac'
    for file in cargo-nextest zip pgrep; do fake "$bin/$file" 'exit 0'; done
    # An archive as package-windows.sh and package-linux.sh lay it out: <stem>/VERSION.txt, the
    # documents, two plugins.
    fake "$bin/fake-package" 'python3 -I - "$@" << "PY"
import io, sys, tarfile, zipfile
from pathlib import Path
path, version = Path(sys.argv[1]), sys.argv[2]
stem = path.name.removesuffix(".zip").removesuffix(".tar.gz")
if "-macos-" in stem: stem = "rCommander.app/Contents/Resources"
files = {f"{stem}/VERSION.txt": f"rCommander {version}\ncommit 1234abcd-dirty\nbuilt now\ntarget t, profile release\n",
         f"{stem}/README.md": "r", f"{stem}/LICENSE": "l", f"{stem}/NOTICE": "n", f"{stem}/THIRD-PARTY-LICENSES": "t",
         f"{stem}/plugins/a-1.0.0.rcplug": "a", f"{stem}/plugins/b-1.0.0.rcplug": "b"}
path.parent.mkdir(parents=True, exist_ok=True)
if path.suffix == ".zip":
    with zipfile.ZipFile(path, "w") as z:
        for name, text in files.items(): z.writestr(name, text)
else:
    with tarfile.open(path, "w:gz") as t:
        for name, text in files.items():
            data = text.encode(); info = tarfile.TarInfo(name); info.size = len(data); t.addfile(info, io.BytesIO(data))
print(f"wrote {path}")
PY'

    # `gh run download <id> ... --dir <dir>`: the packages of the candidate's `package` job, each in
    # a folder of its artifact's name as gh lays them out; `gh api user` names
    # $FAKE_LOGIN (degoya); anything else passes.
    fake "$bin/gh" '[[ "${1:-} ${2:-}" != "api user" ]] || { echo "${FAKE_LOGIN:-degoya}"; exit 0; }
[[ "${1:-} ${2:-}" == "run download" ]] || exit 0
echo "gh run download $3" >> "$FAKE_CALLS"
dir="${!#}" v="$(scripts/set-version.sh)"
fake-package "$dir/package-windows-x64/windows/rcommander-$v-windows-x64.zip" "$v"
fake-package "$dir/package-linux-arm64/linux/rcommander-$v-linux-arm64.tar.gz" "$v"
for arch in aarch64 x86_64; do
    fake-package "$dir/package-macos-$arch/macos/rcommander-$v-macos-$arch.zip" "$v"
done
[[ -e "$FAKE_NO_PACKAGES" ]] || fake-package "$dir/package-linux-x64/linux/rcommander-$v-linux-x64.tar.gz" "$v"'
    fake "$tree/scripts/set-version.sh" 'cd "$(dirname "$0")/.."
source scripts/lib/changelog.sh
case "${1:-}" in
    "") cat VERSION ;;
    --check) echo "versions agree" ;;
    *)
        if [[ "${2:-}" == --check ]]; then [[ "$(cat VERSION)" == "$1" ]]; echo "version is $1"; exit 0; fi
        [[ "$(cat VERSION)" == "$1" ]] || echo "$1" > VERSION
        rc_changelog_cut CHANGELOG.md "$1" 2026-10-29
        echo "version set to $1" ;;
esac'
    fake "$tree/scripts/check.sh" 'echo "check.sh $*"
[[ "$*" != --full || ! -e "$FAKE_FAIL_CHECK" ]] || { echo "a test failed"; exit 3; }
[[ "$*" != --full || ! -e "$FAKE_STRAY" ]] || echo "left by a test" > stray.txt
echo "==> all requested checks passed"'
    fake "$tree/scripts/build-plugins.sh" 'printf "%s\n" a b'
    fake "$tree/scripts/package-windows.sh" 'v="$(scripts/set-version.sh)"
[[ ! -e "$FAKE_SNEAK" ]] || { echo "sneaked in" >> RELEASE-NOTES.md; git commit -qam "beside the chain"; }
fake-package "artifacts/windows/rcommander-$v-windows-x64.zip" "$v"'
    fake "$tree/scripts/package-linux.sh" 'v="$(scripts/set-version.sh)"
fake-package "artifacts/linux/rcommander-$v-linux-${!#}.tar.gz" "$v"'
    fake "$tree/scripts/archive-jobs.sh" 'echo "archive-jobs $*: nothing due"'
    fake "$tree/scripts/public-ci.sh" 'echo "public-ci $*" >> "$FAKE_CALLS"; echo "public-ci $*"
[[ "$1" != --release || ! -e "$FAKE_FAIL_RELEASE_RUN" ]] || { echo "release.yml is red"; exit 1; }
[[ ! -e "$FAKE_FAIL_PUBLIC_CI" ]] || { echo "ci.yml: windows red"; exit 1; }
echo "  12:00:00 run 42 completed success https://github.com/o/r/actions/runs/42 CI"'
    for file in export-public export-wiki update-website; do
        fake "$tree/scripts/$file.sh" "echo \"$file \$*\" >> \"\$FAKE_CALLS\"; echo \"$file \$*\"
[[ ! -e \"\$FAKE_FAIL_PUBLISH\" || \"\$*\" != *--push* ]] || { echo \"the push was refused\"; exit 1; }
[[ $file != update-website || ! -e \"\$FAKE_REFUSE_SITE\" || \"\$*\" != *--push* ]] || exit 4"
    done

    printf '/artifacts/\n' > "$tree/.gitignore"
    echo 9.9.8 > "$tree/VERSION"
    printf '# Changelog\n\n## [Unreleased]\n\n### Added\n\n- A thing.\n\n## [9.9.8] - 2026-10-01\n\n- Older.\n' \
        > "$tree/CHANGELOG.md"
    printf '# Release notes\n\n## 9.9.9\n\n- Something a user notices.\n' > "$tree/RELEASE-NOTES.md"
    git init -q -b main "$tree"
    git -C "$tree" add -A
    git -C "$tree" commit -qm base
    git -C "$tree" switch -q -c development
    git init -q --bare "$dir/origin.git"
    git -C "$tree" remote add origin "$dir/origin.git"
    export RC_PUBLIC_DIR="$dir/public" RC_PUBLIC_WIKI_DIR="$dir/public.wiki"
    for file in "$RC_PUBLIC_DIR" "$RC_PUBLIC_WIKI_DIR"; do
        git init -q "$file"
        git -C "$file" config --local user.name test
        git -C "$file" config --local user.email test@example.invalid
    done
    export PATH="$bin:$PATH"
}
