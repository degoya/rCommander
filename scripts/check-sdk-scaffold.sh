#!/usr/bin/env bash
#
# Proves that a fresh plugin scaffold builds as its README says, without a change (RC-120-40):
# `rcommander plugin new --type <kind>`, then in the scaffold `cargo test`, the release build for
# wasm32-unknown-unknown and `wasm-tools component new`; then `plugin package` with the key the
# scaffold came with, `plugin verify` and `plugin conformance` with that key trusted.
# scripts/check-sdk-templates.sh holds the templates' texts together and the scaffold tests
# package a test-bed component; only this one compiles the template itself.
#
# The scaffolds lie in target/sdk-scaffold/<kind>, made anew by every run. rust-toolchain.toml's
# compiler builds them, named to rustup by the script itself: where target/ is a link to another
# disk they lie outside the checkout, and rustup would take the machine's default (RC-130-08).
# What stays is target/sdk-scaffold/<kind>.rcplug, which scripts/perf.sh --packer measures.
#
# Needs the pinned wasm-tools, and crates.io for a scaffold's dependencies: a scaffold has no
# lock file. In no check.sh mode, as that asks no network.
#
# Usage:
#   scripts/check-sdk-scaffold.sh              # every kind sdk/templates/ has
#   scripts/check-sdk-scaffold.sh packer       # only these
#   scripts/check-sdk-scaffold.sh --list       # names the kinds, builds nothing
#
# Takes the build lock (scripts/lib/lock.sh) - never wrap it in flock. Parallelism:
# scripts/lib/jobs.sh (RC_JOBS).
set -euo pipefail

TARGET="wasm32-unknown-unknown"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
# shellcheck source=lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=lib/tool-versions.sh
source "$ROOT/scripts/lib/tool-versions.sh"
# Before the `cd`: the lock library resolves this script's own path from $0.
# shellcheck source=lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"
cd "$ROOT"

list_only=0
kinds=()
for argument in "$@"; do
    case "$argument" in
        --list) list_only=1 ;;
        -h | --help) rc_help_from_header "$ROOT/scripts/check-sdk-scaffold.sh"; exit 0 ;;
        -*) echo "usage: scripts/check-sdk-scaffold.sh [--list] [<kind>...]" >&2; exit 2 ;;
        *) kinds+=("$argument") ;;
    esac
done
if [[ ${#kinds[@]} -eq 0 ]]; then
    for template in sdk/templates/*/manifest.toml; do
        kinds+=("$(basename "$(dirname "$template")")")
    done
fi
for kind in "${kinds[@]}"; do
    [[ -f "sdk/templates/$kind/manifest.toml" ]] || { echo "!! no template for $kind (sdk/templates/$kind)" >&2; exit 2; }
done
if [[ "$list_only" -eq 1 ]]; then
    printf '%s\n' "${kinds[@]}"
    exit 0
fi

# Everything above this line reads files. Everything below it compiles.
rc_take_lock "$@"

installed_wasm_tools="$(wasm-tools --version 2> /dev/null | awk '{ print $2 }' || true)"
if [[ "$installed_wasm_tools" != "$RC_WASM_TOOLS_VERSION" ]]; then
    echo "!! wasm-tools $RC_WASM_TOOLS_VERSION is required, found ${installed_wasm_tools:-none}" >&2
    echo "   cargo install wasm-tools --version $RC_WASM_TOOLS_VERSION --locked" >&2
    exit 1
fi

export CARGO_BUILD_JOBS="$JOBS"
RCOMMANDER="${CARGO_TARGET_DIR:-$ROOT/target}/debug/rcommander"
SCAFFOLDS="$ROOT/target/sdk-scaffold"
mkdir -p "$SCAFFOLDS"

toolchain="$(rc_rust_version "$ROOT")"
[[ -n "$toolchain" ]] || { echo "!! rust-toolchain.toml names no channel" >&2; exit 1; }

# In the checkout rustup reads rust-toolchain.toml itself, its targets included; a caller's
# RUSTUP_TOOLCHAIN would win over it.
unset RUSTUP_TOOLCHAIN
echo "==> building rcommander (dev profile, jobs: $JOBS)"
cargo build --locked --quiet -j "$JOBS" -p rcommander
export RUSTUP_TOOLCHAIN="$toolchain"

# The value of `key = "..."` in TOML file $2, the first one.
toml_value() { sed -n "s/^$1 = \"\(.*\)\"\$/\1/p" "$2" | head -n 1; }

for kind in "${kinds[@]}"; do
    folder="$SCAFFOLDS/$kind"
    package="$SCAFFOLDS/$kind.rcplug"
    echo "==> $kind: plugin new"
    rm -rf -- "$folder" "$package"
    "$RCOMMANDER" plugin new --type "$kind" --out "$folder" --name "Scaffold $kind"

    crate="$(toml_value name "$folder/Cargo.toml")"
    key_id="$(toml_value key_id "$folder/manifest.toml")"
    public_key="$(toml_value public_key "$folder/manifest.toml")"
    [[ -n "$crate" && -n "$key_id" && -n "$public_key" ]] \
        || { echo "!! the scaffold in $folder names no crate or no key" >&2; exit 1; }
    built="$folder/target"
    module="$built/$TARGET/release/${crate//-/_}.wasm"
    component="$built/$crate.wasm"

    echo "==> $kind: its tests, then the component"
    (cd "$folder" && CARGO_TARGET_DIR="$built" cargo test --quiet)
    (cd "$folder" && CARGO_TARGET_DIR="$built" cargo build --quiet --release --target "$TARGET")
    [[ -f "$module" ]] || { echo "!! the build left no $module" >&2; exit 1; }
    wasm-tools component new "$module" -o "$component"
    "$ROOT/scripts/check-plugin-imports.sh" "$component"

    echo "==> $kind: package, verify, conformance"
    arguments=(--manifest "$folder/manifest.toml" --component "$component"
        --key "$folder/plugin-signing.key" --output "$package")
    [[ -d "$folder/locales" ]] && arguments+=(--locales "$folder/locales")
    "$RCOMMANDER" plugin package "${arguments[@]}"
    "$RCOMMANDER" plugin verify "$package" --trusted-key "$key_id=$public_key"
    "$RCOMMANDER" plugin conformance "$package" --trusted-key "$key_id=$public_key"
done

echo "==> done - ${#kinds[@]} scaffold(s) built, packed and conformant, packages in $SCAFFOLDS"
