#!/usr/bin/env bash
#
# The live S3 tests (RC-130-10): starts one Garage server in Docker, runs the opt-in suites - the
# plugin's plugins/s3-storage/tests/live_s3/, the host's own signature (rc-plugin-host's
# http/signed_live_tests.rs), and the built plugin in the engine (rc-engine's
# plugin_connections_live_tests.rs) - against it and removes the container again - also after a
# failure or an interrupt. Not part of check.sh: it needs Docker.
#
# Usage:
#   scripts/live-servers/s3/run.sh                 # every live test
#   scripts/live-servers/s3/run.sh <filter>...     # nextest's filters
#
# Environment:
#   RC_LIVE_S3_PORT        the port on 127.0.0.1 (default 39000)
#   RC_LIVE_S3_ROOTFUL=1   accept a Docker that is not rootless: a CI runner thrown away afterwards
#   RC_JOBS, RC_TEST_THREADS, and the lock's variables: see scripts/lib/jobs.sh and lock.sh
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
# shellcheck source=../../lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=../../lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"
rc_take_lock "$@"
cd "$ROOT"

IMAGE="dxflrs/garage:v2.6.0@sha256:4b5a318fc9fe2fbec5d3af590eeafe05d83492e6411266fa0b9e215c20264013"
NAME=rc-test-s3
PORT="${RC_LIVE_S3_PORT:-39000}"

for tool in docker curl; do
    command -v "$tool" > /dev/null 2>&1 || { echo "run.sh: $tool is not installed" >&2; exit 2; }
done
if [[ "${RC_LIVE_S3_ROOTFUL:-0}" != 1 ]] \
    && [[ "$(docker info --format '{{.SecurityOptions}}')" != *rootless* ]]; then
    echo "run.sh: this Docker is not rootless (RC_LIVE_S3_ROOTFUL=1 on a throw-away runner)" >&2
    exit 2
fi

WORK="$(mktemp -d)"
# shellcheck disable=SC2317,SC2329  # called by the trap
cleanup() {
    docker rm -f "$NAME" > /dev/null 2>&1 || true
    rm -rf "$WORK"
    echo "==> server removed"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

random_hex() {
    od -An -N "$1" -tx1 /dev/urandom | tr -d ' \n'
}

# Invented for this run and gone with it; in a file and the environment, never on a command line.
RC_LIVE_S3_KEY="GK$(random_hex 16)"
RC_LIVE_S3_SECRET="$(random_hex 32)"
export RC_LIVE_S3_KEY RC_LIVE_S3_SECRET
export RC_LIVE_S3_BUCKET=rc-test
export RC_LIVE_S3_REGION=garage
export RC_LIVE_S3_URL="http://127.0.0.1:$PORT"
export RC_LIVE_S3_DIR="$WORK/files"
mkdir "$RC_LIVE_S3_DIR"
(
    umask 077
    printf '%s\n' "GARAGE_DEFAULT_ACCESS_KEY=$RC_LIVE_S3_KEY" \
        "GARAGE_DEFAULT_SECRET_KEY=$RC_LIVE_S3_SECRET" \
        "GARAGE_DEFAULT_BUCKET=$RC_LIVE_S3_BUCKET" \
        "GARAGE_RPC_SECRET=$(random_hex 32)" > "$WORK/env"
)
# The server's user reads the configuration, and nothing else in the folder.
install -m 0644 "$ROOT/scripts/live-servers/s3/garage.toml" "$WORK/garage.toml"
chmod 0700 "$RC_LIVE_S3_DIR"
chmod 0711 "$WORK"

# The component as the package ships it, for the engine's test.
"$ROOT/scripts/build-plugins.sh" --build-only s3-storage
export RC_LIVE_S3_COMPONENT="${CARGO_TARGET_DIR:-$ROOT/target}/plugin-components/s3-storage.wasm"

docker rm -f "$NAME" > /dev/null 2>&1 || true
echo "==> starting $NAME on $RC_LIVE_S3_URL"
docker run -d --name "$NAME" -p "127.0.0.1:$PORT:3900" --env-file "$WORK/env" \
    --user 65534:65534 --cap-drop ALL --security-opt no-new-privileges \
    --read-only --tmpfs /data:rw,noexec,nosuid,nodev,size=384m,mode=1777 \
    --memory 512m --memory-swap 512m --pids-limit 256 \
    -v "$WORK/garage.toml:/etc/garage.toml:ro" \
    "$IMAGE" /garage server --single-node --default-bucket > /dev/null

ready=0
code=000
for _ in $(seq 1 60); do
    # 403 without a signature: the server answers.
    code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 "$RC_LIVE_S3_URL/" || true)"
    [[ "$code" = 403 ]] && ready=1 && break
    sleep 0.5
done
if [[ $ready -ne 1 ]]; then
    echo "run.sh: the server did not start (last status $code)" >&2
    docker logs --tail 40 "$NAME" >&2 || true
    exit 1
fi

SUITE='binary(live_s3) or (package(rc-plugin-host) and test(signed_live_tests))'
SUITE+=' or (package(rc-engine) and test(plugin_connections::tests::live))'
PACKAGES=(-p rc-plugin-s3-storage -p rc-plugin-host -p rc-engine)
echo "==> cargo nextest run --locked ${PACKAGES[*]} -E \"$SUITE\" --run-ignored only (jobs $JOBS, threads $TEST_THREADS)"
status=0
CARGO_BUILD_JOBS="$JOBS" cargo nextest run --locked "${PACKAGES[@]}" \
    -E "$SUITE" --run-ignored only --no-fail-fast --success-output final \
    --test-threads "$TEST_THREADS" "$@" || status=$?
exit "$status"
