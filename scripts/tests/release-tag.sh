#!/usr/bin/env bash
#
# The one version rule (scripts/lib/release-tag.sh, RC-120-38): the forms rc_release_version,
# rc_is_prerelease and rc_stable_version take and refuse; no version pattern of its own left in
# scripts/ or the workflows; and every caller that had one takes a pre-release (1.2.0-beta.1) and
# refuses a foreign suffix (1.2.0-rc.1) alike: set-version.sh, package-deb-rpm.sh,
# package-managers.sh, release-assets.sh sbom, winget-supersede.sh, release-channels.sh tags (the
# workflows' gate; --stable for the apt and dnf repository), update-website.sh (which refuses
# every pre-release on its own word) and update-schema-change.sh (a beta's channel). The callers
# that asked the library before hold it in their own tests: release-pipeline.sh, release-start.sh,
# tag-release.sh, release-publish.sh, export-public.sh, export-wiki.sh, public-ci.sh.
#
#   scripts/tests/release-tag.sh
# shellcheck disable=SC2016  # the conditions are single-quoted on purpose: expect_true evaluates them
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=../lib/release-tag.sh
source "$ROOT/scripts/lib/release-tag.sh"

BETA=1.2.0-beta.1
FOREIGN=1.2.0-rc.1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

# --- the library -------------------------------------------------------------------------------
for version in 0.9.0 1.2.0 10.20.30 "$BETA" 1.2.0-beta.12; do
    expect_true "$version is a release version" 'rc_release_version "$version"'
done
for version in "$FOREIGN" 1.2.0-beta.0 1.2.0-beta 1.2.0-beta.01 1.2 v1.2.0 01.2.0 1.2.0+build "" 1.2.0-BETA.1; do
    expect_true "'$version' is none" '! rc_release_version "$version"'
done
expect_true "a beta is a pre-release" 'rc_is_prerelease "$BETA"'
expect_true "a release is none" '! rc_is_prerelease 1.2.0'
expect_true "a release is stable" 'rc_stable_version 1.2.0'
expect_true "a beta is not" '! rc_stable_version "$BETA"'
expect_true "nor a foreign form" '! rc_stable_version "$FOREIGN"'
expect "the base of a beta" "1.2.0" "$(rc_release_base "$BETA")"

# --- no pattern of its own ----------------------------------------------------------------------
# A version pattern written out (`[0-9]+\.[0-9]+\.[0-9]`) anywhere but the library.
found="$(cd "$ROOT" && grep -rlnF -e '[0-9]+\.[0-9]+\.[0-9]' scripts .github --exclude-dir=tests \
    | grep -vx 'scripts/lib/release-tag.sh' || true)"
expect "no script or workflow writes the version pattern itself" "" "$found"

# --- set-version.sh ----------------------------------------------------------------------------
tree="$SCRATCH/set-version"
mkdir -p "$tree/scripts/lib" "$SCRATCH/bin"
cp "$ROOT/scripts/set-version.sh" "$tree/scripts/"
cp "$ROOT/scripts/lib/workspace-version.sh" "$ROOT/scripts/lib/changelog.sh" \
    "$ROOT/scripts/lib/release-tag.sh" "$tree/scripts/lib/"
printf '%s\n' '[workspace]' '' '[workspace.package]' 'version = "1.1.0"' > "$tree/Cargo.toml"
: > "$tree/Cargo.lock"
printf '%s\n' '# Changelog' '' '## [Unreleased]' '' '### Added' '' '- A thing.' '' '## [1.1.0] - 2026-01-01' \
    > "$tree/CHANGELOG.md"
# cargo update resolves the lock file only; the stand-in has nothing to resolve.
printf '%s\n' '#!/usr/bin/env bash' 'exit 0' > "$SCRATCH/bin/cargo"
chmod +x "$SCRATCH/bin/cargo"
run_status env PATH="$SCRATCH/bin:$PATH" "$tree/scripts/set-version.sh" "$FOREIGN"
expect_status "set-version.sh refuses $FOREIGN" 2
expect "and writes nothing" 'version = "1.1.0"' "$(grep '^version' "$tree/Cargo.toml")"
run_status env PATH="$SCRATCH/bin:$PATH" "$tree/scripts/set-version.sh" "$BETA"
expect_status "set-version.sh sets $BETA" 0
expect "into Cargo.toml" "version = \"$BETA\"" "$(grep '^version' "$tree/Cargo.toml")"
expect_true "and cuts the changelog for it" 'grep -q "^## \[$BETA\] - " "$tree/CHANGELOG.md"'
run_status "$tree/scripts/set-version.sh" "$BETA" --check
expect_status "set-version.sh --check takes it" 0

# --- package-deb-rpm.sh ------------------------------------------------------------------------
# A Linux tarball of version $1 whose VERSION.txt names $1, as package-linux.sh writes it.
tarball() {
    local stage="$SCRATCH/build/rcommander-$1-linux-x64"
    mkdir -p "$stage/plugins"
    echo program > "$stage/rcommander"
    printf '%s\n' "rCommander $1" "target x86_64-unknown-linux-gnu, profile release" > "$stage/VERSION.txt"
    touch "$stage/README.md" "$stage/LICENSE" "$stage/NOTICE"
    printf '%s\n' "Third-party licences" "" "=== Licence $(printf '=%.0s' {1..68})" \
        "demo 1.0.0 (MIT): LICENSE" "--- Text $(printf -- '-%.0s' {1..71})" \
        "Copyright (c) 2026 Demo" "" "Permission is hereby granted, free of charge, to any person" \
        > "$stage/THIRD-PARTY-LICENSES"
    tar -C "$SCRATCH/build" -czf "$SCRATCH/rcommander-$1-linux-x64.tar.gz" "rcommander-$1-linux-x64"
    rm -rf "$SCRATCH/build"
    echo "$SCRATCH/rcommander-$1-linux-x64.tar.gz"
}
run_status "$ROOT/scripts/package-deb-rpm.sh" --render-only "$(tarball "$BETA")" "$SCRATCH/deb-beta"
expect_status "package-deb-rpm.sh takes $BETA" 0
expect_true "and renders its config" 'grep -q "$BETA" "$SCRATCH/deb-beta/nfpm-deb-x64.yaml"'
run_status "$ROOT/scripts/package-deb-rpm.sh" --render-only "$(tarball "$FOREIGN")" "$SCRATCH/deb-foreign"
expect_status "package-deb-rpm.sh refuses $FOREIGN" 1
expect_output "as no version" "VERSION.txt names no version"

# --- package-managers.sh -----------------------------------------------------------------------
sums_for() {
    local name
    for name in linux-arm64.tar.gz linux-x64.tar.gz macos-aarch64.zip macos-x86_64.zip windows-x64.zip; do
        printf '%s  ./rcommander-%s-%s\n' "$(printf 'a%.0s' {1..64})" "$1" "$name"
    done
}
sums_for "$BETA" > "$SCRATCH/beta-sums"
run_status "$ROOT/scripts/package-managers.sh" "v$BETA" "$SCRATCH/beta-sums" "$SCRATCH/managers-beta"
expect_status "package-managers.sh takes v$BETA" 0
sums_for "$FOREIGN" > "$SCRATCH/foreign-sums"
run_status "$ROOT/scripts/package-managers.sh" "v$FOREIGN" "$SCRATCH/foreign-sums" "$SCRATCH/managers-foreign"
expect_status "package-managers.sh refuses v$FOREIGN" 1
expect_true "and writes nothing" '[[ ! -e "$SCRATCH/managers-foreign" ]]'

# --- release-assets.sh sbom --------------------------------------------------------------------
# The version is checked before cargo runs; the stand-in cargo fails, so a version taken ends in
# cargo's failure and never in the refusal.
tree="$SCRATCH/assets"
mkdir -p "$tree/scripts/lib" "$tree/crates" "$tree/plugins" "$SCRATCH/assets-bin" "$SCRATCH/sbom"
cp "$ROOT/scripts/release-assets.sh" "$tree/scripts/"
cp "$ROOT/scripts/lib/release-tag.sh" "$tree/scripts/lib/"
printf '%s\n' '#!/usr/bin/env bash' '[[ "$1" == metadata ]]' > "$SCRATCH/assets-bin/cargo"
chmod +x "$SCRATCH/assets-bin/cargo"
run_status env PATH="$SCRATCH/assets-bin:$PATH" SOURCE_DATE_EPOCH=0 \
    "$tree/scripts/release-assets.sh" sbom "$SCRATCH/sbom" "$BETA"
expect_status "release-assets.sh sbom takes $BETA (and reaches cargo)" 1
expect_output "cargo is what failed" "cargo cyclonedx failed"
run_status env PATH="$SCRATCH/assets-bin:$PATH" SOURCE_DATE_EPOCH=0 \
    "$tree/scripts/release-assets.sh" sbom "$SCRATCH/sbom" "$FOREIGN"
expect_status "release-assets.sh sbom refuses $FOREIGN" 2
expect_output "as no version" "'$FOREIGN' is no version"

# --- winget-supersede.sh -----------------------------------------------------------------------
# The stand-in gh cannot read the account: a version taken ends in that warning, exit 0.
printf '%s\n' '#!/usr/bin/env bash' 'exit 1' > "$SCRATCH/bin/gh"
chmod +x "$SCRATCH/bin/gh"
run_status env PATH="$SCRATCH/bin:$PATH" "$ROOT/scripts/winget-supersede.sh" "$BETA"
expect_status "winget-supersede.sh takes $BETA" 0
expect_output "and goes on to the account" "the token's account could not be read"
run_status env PATH="$SCRATCH/bin:$PATH" "$ROOT/scripts/winget-supersede.sh" "$FOREIGN"
expect_status "winget-supersede.sh refuses $FOREIGN" 2

# --- release-channels.sh tags ------------------------------------------------------------------
run_status "$ROOT/scripts/release-channels.sh" tags v1.2.0 "v$BETA"
expect_status "release-channels.sh tags takes v1.2.0 and v$BETA" 0
run_status "$ROOT/scripts/release-channels.sh" tags "v$FOREIGN"
expect_status "release-channels.sh tags refuses v$FOREIGN" 1
expect_output "as a workflow error" "::error::'v$FOREIGN' is not a release tag"
run_status "$ROOT/scripts/release-channels.sh" tags 1.2.0
expect_status "a tag without its v is none" 1
run_status "$ROOT/scripts/release-channels.sh" tags --stable v1.2.0
expect_status "--stable takes v1.2.0" 0
run_status "$ROOT/scripts/release-channels.sh" tags --stable v1.1.0 "v$BETA"
expect_status "--stable refuses v$BETA" 1
expect_output "and names it" "'v$BETA' is not a release tag like v1.0.0"
run_status "$ROOT/scripts/release-channels.sh" tags --stable
expect_status "no tag is a wrong call" 2

# --- update-website.sh -------------------------------------------------------------------------
run_status env RC_WEBSITE_DIR="$SCRATCH/no-site" "$ROOT/scripts/update-website.sh" "$BETA"
expect_status "update-website.sh refuses $BETA" 2
expect_output "as a pre-release" "$BETA is a pre-release"
run_status env RC_WEBSITE_DIR="$SCRATCH/no-site" "$ROOT/scripts/update-website.sh" "$FOREIGN"
expect_status "update-website.sh refuses $FOREIGN" 2
expect_output "as no version" "usage: scripts/update-website.sh"
run_status env RC_WEBSITE_DIR="$SCRATCH/no-site" "$ROOT/scripts/update-website.sh" 1.2.0
expect_status "update-website.sh takes 1.2.0 (and looks for the site)" 1

# --- update-schema-change.sh -------------------------------------------------------------------
# The release before a tag on its channel; a foreign form is no release and asks for the copy.
repo="$SCRATCH/schema"
git init -q "$repo"
mkdir -p "$repo/crates/rc-db/migrations"
for tag in v1.0.0 v1.1.0-beta.1 "v$FOREIGN" v1.1.0-beta.2 v1.1.0; do
    echo "$tag" > "$repo/file.txt"
    git -C "$repo" add -A
    git -C "$repo" commit -qm "$tag"
    git -C "$repo" tag "$tag"
done
# What it says on stderr, where it names the release it compared with.
schema() {
    "$ROOT/scripts/update-schema-change.sh" "$1" "$repo" > /dev/null 2> "$SCRATCH/schema.err"
    cat "$SCRATCH/schema.err"
}
expect "a beta follows the beta before it" "no schema change since v1.1.0-beta.1" "$(schema v1.1.0-beta.2)"
expect "a release the release before it" "no schema change since v1.0.0" "$(schema v1.1.0)"
expect "a foreign form has none" "schema change: no release before v$FOREIGN on its channel" \
    "$(schema "v$FOREIGN")"

finish_tests release-tag
