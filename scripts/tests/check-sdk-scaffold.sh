#!/usr/bin/env bash
#
# Which toolchain scripts/check-sdk-scaffold.sh builds with (RC-130-08): a throwaway checkout whose
# target/ is a link to a folder outside it, with stand-ins for cargo, wasm-tools and rcommander. The
# stand-in cargo notes the toolchain rustup would take where it is called - RUSTUP_TOOLCHAIN, else
# the rust-toolchain.toml of the folder or one above it, else the machine's default. Checked: every
# build takes the checkout's, with target/ linked and as a folder, and whatever the caller has set;
# a rust-toolchain.toml without a channel is refused. And the SDK's examples (RC-130-17): built as
# components from the workspace, packed with the key made for the run, that key trusted by
# `verify` and `conformance`; without a name every kind and every example; an unknown name refused.
#
# Pure bash; nothing is built, a second. check.sh --preflight runs it.
#
#   scripts/tests/check-sdk-scaffold.sh
# shellcheck disable=SC2016  # the stand-in's body is single-quoted on purpose: it expands when run
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
TREE="$SCRATCH/repo"
BIN="$SCRATCH/bin"
export CALLS="$SCRATCH/calls"
unset RUSTUP_TOOLCHAIN CARGO_TARGET_DIR RC_JOBS RC_CLIPPY_JOBS RC_TEST_THREADS

# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
# shellcheck source=../lib/tool-versions.sh
source "$ROOT/scripts/lib/tool-versions.sh"

mkdir -p "$TREE/scripts/lib" "$TREE/sdk/templates/viewer" "$TREE/sdk/examples/demo/locales" "$BIN" "$SCRATCH/disk"
cp "$ROOT/scripts/check-sdk-scaffold.sh" "$TREE/scripts/"
cp "$ROOT/scripts/lib/"{common,jobs,tool-versions,lock}.sh "$TREE/scripts/lib/"
: > "$TREE/sdk/templates/viewer/manifest.toml"
echo 'name = "rc-example-demo"' > "$TREE/sdk/examples/demo/Cargo.toml"
echo 'key_id = "demo-v1"' > "$TREE/sdk/examples/demo/manifest.toml"
printf '#!/usr/bin/env bash\n' > "$TREE/scripts/check-plugin-imports.sh"
printf '[toolchain]\nchannel = "1.2.3"\n' > "$TREE/rust-toolchain.toml"
printf '#!/usr/bin/env bash\n[[ "$1" != --version ]] || echo "wasm-tools %s"\n' "$RC_WASM_TOOLS_VERSION" > "$BIN/wasm-tools"

cat > "$BIN/rcommander" << 'SH'
#!/usr/bin/env bash
echo "$1 $2 ${*: -2}" >> "$CALLS.plugin"
if [[ "$2" == keygen ]]; then
    : > "$4"
    printf 'Private key written to %s\nPublic key: %s\nFingerprint: 00\n' "$4" "$DEMO_KEY"
fi
[[ "$1 $2" == "plugin new" ]] || exit 0
while [[ "$1" != --out ]]; do shift; done
mkdir -p "$2"
echo 'name = "my-viewer"' > "$2/Cargo.toml"
printf '%s\n' 'key_id = "k"' 'public_key = "p"' > "$2/manifest.toml"
SH

cat > "$BIN/cargo" << 'SH'
#!/usr/bin/env bash
set -euo pipefail
dir="$(pwd -P)" toolchain="${RUSTUP_TOOLCHAIN:-}"
while [[ -z "$toolchain" ]]; do
    if [[ -f "$dir/rust-toolchain.toml" ]]; then
        toolchain="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$dir/rust-toolchain.toml")"
    elif [[ -z "$dir" ]]; then
        toolchain=default
    fi
    dir="${dir%/*}"
done
case "$*" in
    *"-p rcommander") what=rcommander; mkdir -p target/debug; cp "$(dirname "$0")/rcommander" target/debug/ ;;
    test*) what=test ;;
    rustc*) what="${*: -4:1}"
        mkdir -p target/wasm32-unknown-unknown/release
        : > target/wasm32-unknown-unknown/release/rc_example_demo.wasm ;;
    *) what=component
        mkdir -p "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release"
        : > "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/my_viewer.wasm" ;;
esac
echo "$what $toolchain" >> "$CALLS"
SH
chmod +x "$BIN"/* "$TREE"/scripts/*.sh

DEMO_KEY="$(printf 'A%.0s' {1..43})="
export DEMO_KEY
script() { run_status env PATH="$BIN:$PATH" RC_NO_LOCK=1 RC_MIN_FREE_MB=0 RC_NO_SCCACHE=1 "$TREE/scripts/check-sdk-scaffold.sh" "$@"; }
scaffold() {
    rm -f "$CALLS"
    run_status env PATH="$BIN:$PATH" RC_NO_LOCK=1 RC_MIN_FREE_MB=0 RC_NO_SCCACHE=1 "$@" \
        "$TREE/scripts/check-sdk-scaffold.sh" viewer
}
every_build="rcommander 1.2.3|test 1.2.3|component 1.2.3"

ln -s "$SCRATCH/disk" "$TREE/target"
scaffold
expect_status "with target/ on another disk the scaffold is built" 0
expect "each build with the checkout's toolchain" "$every_build" "$(paste -sd '|' "$CALLS")"
scaffold RUSTUP_TOOLCHAIN=nightly
expect_status "with a toolchain of the caller's" 0
expect "the checkout's all the same" "$every_build" "$(paste -sd '|' "$CALLS")"
rm "$TREE/target"
scaffold
expect_status "with target/ in the checkout" 0
expect "the same one" "$every_build" "$(paste -sd '|' "$CALLS")"

script --list
expect "without a name: every kind, then every example" "viewer|demo" "$(paste -sd '|' <<< "$output")"
script nosuch
expect_status "a name that is neither is refused" 2
expect_output "and named" "no template and no example named nosuch"
rm -f "$CALLS" "$CALLS.plugin"
script demo
expect_status "an example alone is built" 0
expect "from the workspace, with the checkout's toolchain" "rcommander 1.2.3|rc-example-demo 1.2.3" "$(paste -sd '|' "$CALLS")"
expect_true "its package stays" '[[ -d "$TREE/target/sdk-examples" ]]'
expect "packed with its locales, verified and asked with the run's key trusted" \
    "plugin keygen --out $TREE/target/sdk-examples/signing.key|plugin package --locales $TREE/sdk/examples/demo/locales|plugin verify --trusted-key demo-v1=$DEMO_KEY|plugin conformance --trusted-key demo-v1=$DEMO_KEY" \
    "$(paste -sd '|' "$CALLS.plugin")"
expect_output "and the package is named" "0 scaffold(s) and 1 example(s)"

echo "[toolchain]" > "$TREE/rust-toolchain.toml"
scaffold
expect_status "a rust-toolchain.toml without a channel is refused" 1
expect_output "saying so" "rust-toolchain.toml names no channel"

finish_tests check-sdk-scaffold
