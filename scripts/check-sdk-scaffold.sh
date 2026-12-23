#!/usr/bin/env bash
#
# Proves that a fresh plugin scaffold builds as its README says, without a change (RC-120-40):
# `rcommander plugin new --type <kind>`, then in the scaffold `cargo test`, the release build for
# wasm32-unknown-unknown and `wasm-tools component new`; then `plugin package` with the key the
# scaffold came with, `plugin verify` and `plugin conformance` with that key trusted.
# scripts/check-sdk-templates.sh holds the templates' texts together and the scaffold tests
# package a test-bed component; only this one compiles the template itself.
#
# After the kinds come the examples, sdk/examples/<name> (RC-130-17): members of the workspace,
# whose tests check.sh --rust runs, so here each is only built as a component, packed with a key
# made for this one run, verified and asked the conformance questions. No package of rCommander
# holds one.
#
# The scaffolds lie in target/sdk-scaffold/<kind>, made anew by every run. rust-toolchain.toml's
# compiler builds them, named to rustup by the script itself: where target/ is a link to another
# disk they lie outside the checkout, and rustup would take the machine's default (RC-130-08).
# What stays is target/sdk-scaffold/<kind>.rcplug, which scripts/perf.sh --packer measures, and
# target/sdk-examples/<name>.rcplug, to be installed by hand and tried.
#
# Needs the pinned wasm-tools, and crates.io for a scaffold's dependencies: a scaffold has no
# lock file. In no check.sh mode, as that asks no network.
#
# Usage:
#   scripts/check-sdk-scaffold.sh              # every kind sdk/templates/ has, every example
#   scripts/check-sdk-scaffold.sh packer       # only these, kinds or examples
#   scripts/check-sdk-scaffold.sh --list       # names the kinds and examples, builds nothing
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
names=()
for argument in "$@"; do
    case "$argument" in
        --list) list_only=1 ;;
        -h | --help) rc_help_from_header "$ROOT/scripts/check-sdk-scaffold.sh"; exit 0 ;;
        -*) echo "usage: scripts/check-sdk-scaffold.sh [--list] [<kind>|<example>...]" >&2; exit 2 ;;
        *) names+=("$argument") ;;
    esac
done
if [[ ${#names[@]} -eq 0 ]]; then
    for manifest in sdk/templates/*/manifest.toml sdk/examples/*/manifest.toml; do
        [[ -e "$manifest" ]] || continue
        names+=("$(basename "$(dirname "$manifest")")")
    done
fi
kinds=()
examples=()
for name in "${names[@]}"; do
    if [[ -f "sdk/templates/$name/manifest.toml" ]]; then
        kinds+=("$name")
    elif [[ -f "sdk/examples/$name/manifest.toml" ]]; then
        examples+=("$name")
    else
        echo "!! no template and no example named $name (sdk/templates/, sdk/examples/)" >&2
        exit 2
    fi
done
if [[ "$list_only" -eq 1 ]]; then
    printf '%s\n' "${names[@]}"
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
EXAMPLES="$ROOT/target/sdk-examples"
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

# Packs component $2 with the manifest and locales of folder $1 and the key file $3 into $4, then
# asks rcommander whether it would run it: `verify` and `conformance`, key $5=$6 trusted.
pack_and_check() {
    local folder="$1" component="$2" key="$3" package="$4" key_id="$5" public_key="$6" arguments
    arguments=(--manifest "$folder/manifest.toml" --component "$component" --key "$key" --output "$package")
    [[ -d "$folder/locales" ]] && arguments+=(--locales "$folder/locales")
    "$RCOMMANDER" plugin package "${arguments[@]}"
    "$RCOMMANDER" plugin verify "$package" --trusted-key "$key_id=$public_key"
    "$RCOMMANDER" plugin conformance "$package" --trusted-key "$key_id=$public_key"
}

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
    pack_and_check "$folder" "$component" "$folder/plugin-signing.key" "$package" "$key_id" "$public_key"
done

if [[ ${#examples[@]} -gt 0 ]]; then
    # One key for this run: an example's manifest names no public key, `plugin package` writes it.
    rm -rf -- "$EXAMPLES"
    mkdir -p "$EXAMPLES"
    key="$EXAMPLES/signing.key"
    public_key="$("$RCOMMANDER" plugin keygen --out "$key" | grep -oE '[A-Za-z0-9+/]{43}=' | head -n 1 || true)"
    [[ -n "$public_key" ]] || { echo "!! rcommander plugin keygen named no public key" >&2; exit 1; }
fi
for example in "${examples[@]}"; do
    folder="$ROOT/sdk/examples/$example"
    crate="$(toml_value name "$folder/Cargo.toml")"
    key_id="$(toml_value key_id "$folder/manifest.toml")"
    [[ -n "$crate" && -n "$key_id" ]] || { echo "!! $folder names no crate or no key" >&2; exit 1; }
    module="${CARGO_TARGET_DIR:-$ROOT/target}/$TARGET/release/${crate//-/_}.wasm"
    component="$EXAMPLES/$example.wasm"

    echo "==> $example: the component"
    # A workspace member is an rlib; only this link makes the module (as scripts/build-plugins.sh).
    cargo rustc --locked --quiet --release --target "$TARGET" -j "$JOBS" -p "$crate" --lib --crate-type cdylib
    [[ -f "$module" ]] || { echo "!! the build left no $module" >&2; exit 1; }
    wasm-tools component new "$module" -o "$component"
    "$ROOT/scripts/check-plugin-imports.sh" "$component"

    echo "==> $example: package, verify, conformance"
    pack_and_check "$folder" "$component" "$key" "$EXAMPLES/$example.rcplug" "$key_id" "$public_key"
done

echo "==> done - ${#kinds[@]} scaffold(s) and ${#examples[@]} example(s) built, packed and conformant, packages in target/"
