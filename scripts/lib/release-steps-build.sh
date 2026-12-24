# shellcheck shell=bash
# shellcheck disable=SC2153,SC2154  # the globals are release-pipeline.sh's, which sources this file
#
# The release chain's steps that check and build: preflight, version-bump and test to
# verify-artifacts (scripts/release-pipeline.sh; the order and the reasons:
# scripts/lib/release-plan.sh). Expects VERSION, NONCE, PRERELEASE,
# DO_PUSH, RELEASE_BRANCH, MAIN_BRANCH and the working directory at the checkout root.

# rc_package_version_txt, the reader of a package's VERSION.txt.
# shellcheck source=package.sh
source "$(dirname "${BASH_SOURCE[0]}")/package.sh"
# rc_public_ready: who writes in public (RC-120-98).
# shellcheck source=public-identity.sh
source "$(dirname "${BASH_SOURCE[0]}")/public-identity.sh"

# The cargo processes that build, one `<pid> <command line>` each: named exactly `cargo`, with a
# subcommand that builds. Not `pgrep -f`, which counts every shell whose command line names one.
heavy_cargo_jobs() {
    local pid args pattern='(^|/)cargo( \+[^ ]+)? (build|test|clippy|nextest|xwin|rustc)( |$)'
    for pid in $(pgrep -x cargo || true); do
        args="$(ps -o args= -p "$pid" 2> /dev/null)" || continue
        if [[ "$args" =~ $pattern ]]; then printf '%s %s\n' "$pid" "$args"; fi
    done
}

step_preflight() {
    local branch tool others
    if [[ "$PRERELEASE" -eq 1 ]]; then
        echo "pre-release $VERSION on $RELEASE_BRANCH; $MAIN_BRANCH stays on the last stable release"
    else
        echo "release $VERSION from $RELEASE_BRANCH into $MAIN_BRANCH"
    fi
    echo "run nonce: $NONCE"
    branch="$(git rev-parse --abbrev-ref HEAD)"
    [[ "$branch" == "$RELEASE_BRANCH" ]] || {
        echo "on '$branch', but a release is cut from '$RELEASE_BRANCH'" >&2; return 1; }
    if [[ -n "$(git status --porcelain)" ]]; then
        echo "the working tree is dirty; a release starts from a committed state" >&2
        git status --short >&2
        return 1
    fi
    if git rev-parse -q --verify "refs/tags/v$VERSION" > /dev/null; then
        echo "tag v$VERSION already exists" >&2
        return 1
    fi
    git rev-parse -q --verify "refs/heads/$MAIN_BRANCH" > /dev/null || {
        echo "there is no branch '$MAIN_BRANCH' to merge the release into" >&2; return 1; }
    for tool in cargo cargo-nextest python3 zip; do
        command -v "$tool" > /dev/null || { echo "missing tool: $tool" >&2; return 1; }
    done
    cargo xwin --version > /dev/null 2>&1 || { echo "missing: cargo xwin" >&2; return 1; }
    if [[ "$DO_PUSH" -ne 0 ]]; then
        command -v gh > /dev/null || { echo "missing tool: gh (the public CI needs it)" >&2; return 1; }
    fi
    echo "tools: $(cargo --version), $(cargo xwin --version 2>&1 | sed -n 1p)"
    # Concurrency is the other way this machine dies: one heavy job at a time. A run whose checks
    # and packages the public CI does builds nothing here, so another's build does not stop it.
    others="$(heavy_cargo_jobs)"
    if [[ -n "$others" && "$DO_PUSH" -ne 2 ]]; then
        echo "$(wc -l <<< "$others") cargo job(s) already running; refusing to pile on" >&2
        printf '%s\n' "$others" >&2
        return 1
    fi
    # Before the first push: the public commits' identity and the account behind gh.
    rc_public_ready "$VERSION" "$((DO_PUSH > 0))" || return 1
    rc_release_docs_check "$VERSION" --before-bump || return 1
    # What this release finished is moved by the archive-jobs step, inside the release commit.
    RC_ARCHIVE_DUE_OK=1 scripts/check.sh --preflight || {
        echo "the preflight is red; the release does not start (every finding above)" >&2; return 1; }
    echo "preflight ok at $(git rev-parse --short HEAD)"
}

step_version_bump() {
    local reported
    scripts/set-version.sh "$VERSION" || return 1
    reported="$(scripts/set-version.sh)" || return 1
    [[ "$reported" == "$VERSION" ]] || { echo "the version is $reported after the bump" >&2; return 1; }
    scripts/set-version.sh "$VERSION" --check || return 1
    echo "the workspace, Cargo.lock and the SDK report $reported"
}

# The Definition of done's gate, whole: Linux clippy and every test, the Windows lint.
step_test() { scripts/check.sh --full; }

# The packages are checks: the release's assets come from the tag's release.yml. They are built
# from the release commit (RC-110-31), so VERSION.txt names it; RC_REPACK=1 lets the release
# candidate replace an earlier local package of the same version, which the release is the one
# build of.
step_package_windows() { RC_REPACK=1 scripts/package-windows.sh --profile release; }
# The Linux package takes the plugins the Windows step just built and signed (RC-120-36): the
# packages are the same WebAssembly for every platform, so a second build-plugins.sh is saved.
step_package_linux_x64() {
    RC_REPACK=1 scripts/package-linux.sh --profile release --plugins artifacts/plugins --arch x64
}

# The archives of version $1, as the asset names of release.yml spell them: the two the package
# scripts write here, or with $2 all five of the candidate's run (RC-120-92), wherever below that
# folder the download put them.
rc_release_archives() {
    local name found
    local -a names=("windows/rcommander-$1-windows-x64.zip" "linux/rcommander-$1-linux-x64.tar.gz")
    [[ -z "${2:-}" ]] || names+=("linux/rcommander-$1-linux-arm64.tar.gz"
        "macos/rcommander-$1-macos-aarch64.zip" "macos/rcommander-$1-macos-x86_64.zip")
    for name in "${names[@]}"; do
        if [[ -z "${2:-}" ]]; then
            printf 'artifacts/%s\n' "$name"
            continue
        fi
        found="$(find "$2" -type f -name "${name#*/}" -print -quit 2> /dev/null)"
        printf '%s\n' "${found:-$2/${name#*/}}"
    done
}

# The archives the `package` job of the public CI run of the release commit built (RC-120-02),
# which release.yml publishes (RC-120-92), downloaded into artifacts/ci-packages-<version>/; prints that folder. Waits for the
# run public-ci-start began and takes its packages only when it is green: its log names the run.
# A red result is left as it is, for the --resume that starts the CI again (RC-120-50).
rc_release_ci_packages() {
    local base code run="" url="" repo="" dir="artifacts/ci-packages-$VERSION" artifact
    local -a wanted=()
    base="$(rc_release_ci_await)" || {
        echo "no public CI run of the release commit to take the packages from (--local builds them here)" >&2
        return 1
    }
    code="$(cat "$base.exit" 2> /dev/null || echo 1)"
    if [[ "$code" != 0 ]]; then
        echo "the public CI of the release commit is not green (exit $code, $base.log); its packages are not taken" >&2
        echo "   --resume starts the public CI again; a run of this tree still going or green on" >&2
        echo "   ci/$VERSION (after a missing runner: gh run rerun <id> --failed) is waited for instead" >&2
        return 1
    fi
    # "  <time> run <id> completed success <url> <name>", the lines scripts/public-ci.sh prints.
    read -r run url < <(awk '$2 == "run" && $4 == "completed" && $5 == "success" { id = $3; url = $6 }
        END { if (id != "") print id, url }' "$base.log") || true
    [[ ! "$url" =~ ^https://github\.com/([^/]+/[^/]+)/actions/runs/ ]] || repo="${BASH_REMATCH[1]}"
    if [[ ! "$run" =~ ^[0-9]+$ || -z "$repo" ]]; then
        echo "$base.log names no green run (a tree green before needs no run: --local builds the packages)" >&2
        return 1
    fi
    rm -rf "$dir"
    mkdir -p "$dir"
    echo "the packages of run $run ($url)" >&2
    while IFS= read -r artifact; do wanted+=(--name "$artifact"); done \
        < <(scripts/release-candidate-run.sh --packages)
    gh run download "$run" --repo "$repo" "${wanted[@]}" --dir "$dir" >&2 || return 1
    printf '%s\n' "$dir"
}

step_verify_artifacts() {
    local expected archive failed=0 stem version_txt from=""
    if [[ "$DO_PUSH" -eq 2 ]]; then
        from="$(rc_release_ci_packages)" || return 1
    fi
    expected="$(scripts/build-plugins.sh --list | wc -l)" || return 1
    echo "bundled plugins expected: $expected"
    while IFS= read -r archive; do
        if [[ ! -s "$archive" ]]; then
            echo "MISS $archive" >&2
            failed=1
            continue
        fi
        stem="$(basename "$archive")"
        stem="${stem%.zip}"
        stem="${stem%.tar.gz}"
        # A bundle keeps them among its resources (scripts/package-macos.sh).
        [[ "$stem" != *-macos-* ]] || stem="rCommander.app/Contents/Resources"
        # VERSION.txt through the package scripts' own reader (lib/package.sh); empty when it
        # cannot be read.
        version_txt="$(rc_package_version_txt "$archive" "$stem/VERSION.txt" || true)"
        python3 -I - "$archive" "$VERSION" "$expected" "$stem" "$version_txt" << 'PY' || failed=1
import sys
import tarfile
import zipfile

archive, version, expected, stem = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
lines = sys.argv[5].splitlines()
problems = []
names = []
try:
    if zipfile.is_zipfile(archive):
        with zipfile.ZipFile(archive) as package:
            names = package.namelist()
    else:
        with tarfile.open(archive) as package:
            names = package.getnames()
except (OSError, tarfile.TarError, zipfile.BadZipFile) as error:
    problems.append(f"not readable ({error})")
if not lines:
    problems.append("no readable VERSION.txt")
if lines and lines[0] != f"rCommander {version}":
    problems.append(f"VERSION.txt names '{lines[0]}'")
if lines and not any(line.endswith("profile release") for line in lines):
    problems.append("VERSION.txt names no release profile")
plugins = [n for n in names if n.startswith(f"{stem}/plugins/") and n.endswith(".rcplug")]
if len(plugins) != expected:
    problems.append(f"{len(plugins)} plugins, expected {expected}")
for name in ("README.md", "LICENSE", "NOTICE", "THIRD-PARTY-LICENSES"):
    if f"{stem}/{name}" not in names:
        problems.append(f"no {name}")
if problems:
    print(f"!! {archive}: " + "; ".join(problems), file=sys.stderr)
    sys.exit(1)
print(f"ok   {archive}: {len(names)} entries, {len(plugins)} plugins, {lines[1] if len(lines) > 1 else ''}")
PY
    done < <(rc_release_archives "$VERSION" "$from")
    [[ "$failed" -eq 0 ]]
}
