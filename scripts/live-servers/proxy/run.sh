#!/usr/bin/env bash
#
# The live tests of SSH through a proxy (RC-130-76): starts two SOCKS5 proxies (Dante), two HTTP
# proxies (Tinyproxy) and an OpenSSH server behind them in Docker, runs rc-remote's
# `ssh::proxy::live::` tests and removes every container and the network again - also after a
# failure or an interrupt. Not part of check.sh: it needs Docker.
#
# The SSH server has no port on this machine, only a name in the containers' network that no
# resolver outside knows: a test that gets in went through the proxy.
#
# Usage:
#   scripts/live-servers/proxy/run.sh                 # every live test
#   scripts/live-servers/proxy/run.sh <filter>...     # nextest's filters
#
# Environment:
#   RC_LIVE_PROXY_PORT_BASE  the first of the four ports on 127.0.0.1 (default 2231)
#   RC_JOBS, RC_TEST_THREADS and the lock's variables (scripts/lib/jobs.sh, lock.sh)
# Takes the build lock (scripts/lib/lock.sh) - never wrap it in flock.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
# shellcheck source=../../lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=../../lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"
rc_take_lock "$@"
cd "$ROOT"

PREFIX=rc-live-proxy
IMAGE="$PREFIX:local"
NETWORK="$PREFIX-net"
SERVER=ssh.rc-live-proxy.invalid
# In the order of their ports, as crates/rc-remote/src/ssh/proxy_live_tests.rs counts them.
PROXIES=(socks socks-login http http-login)
BASE="${RC_LIVE_PROXY_PORT_BASE:-2231}"

[[ "$BASE" =~ ^[1-9][0-9]{3,4}$ ]] || {
    echo "run.sh: RC_LIVE_PROXY_PORT_BASE must be a port, not '$BASE'" >&2
    exit 2
}
command -v docker > /dev/null 2>&1 || { echo "run.sh: docker is not installed" >&2; exit 2; }

down() {
    local role
    for role in ssh "${PROXIES[@]}"; do
        docker rm -f "$PREFIX-$role" > /dev/null 2>&1 || true
    done
    docker network rm "$NETWORK" > /dev/null 2>&1 || true
}

# shellcheck disable=SC2317,SC2329  # called by the trap
cleanup() {
    down
    echo "==> proxies removed"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Waits until `role` listens on `port`, seen from inside: Docker takes connections on the published
# port before the program does.
wait_ready() {
    local role="$1" port="$2"
    for _ in $(seq 1 60); do
        docker exec "$PREFIX-$role" nc -z 127.0.0.1 "$port" > /dev/null 2>&1 && return 0
        sleep 0.5
    done
    echo "run.sh: $PREFIX-$role did not start" >&2
    docker logs --tail 40 "$PREFIX-$role" >&2 || true
    exit 1
}

down
echo "==> starting the SSH server and the proxies"
docker build -q -t "$IMAGE" "$ROOT/scripts/live-servers/proxy" > /dev/null
docker network create "$NETWORK" > /dev/null
docker run -d --name "$PREFIX-ssh" --network "$NETWORK" --network-alias "$SERVER" "$IMAGE" ssh > /dev/null
wait_ready ssh 22
for index in "${!PROXIES[@]}"; do
    role="${PROXIES[$index]}"
    inside=1080
    [[ "$role" != http* ]] || inside=8080
    docker run -d --name "$PREFIX-$role" --network "$NETWORK" \
        -p "127.0.0.1:$((BASE + index)):$inside" "$IMAGE" "$role" > /dev/null
    wait_ready "$role" "$inside"
done

# Dummy values of the image (Dockerfile), the same for the proxies and the server.
export RC_LIVE_PROXY_PORT_BASE="$BASE"
export RC_LIVE_PROXY_SERVER="$SERVER"
export RC_LIVE_PROXY_USER=tester
export RC_LIVE_PROXY_PASSWORD=rc-live-dummy
RC_LIVE_PROXY_FINGERPRINT="$(docker exec "$PREFIX-ssh" \
    ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | awk '{ print $2 }')"
export RC_LIVE_PROXY_FINGERPRINT

status=0
CARGO_BUILD_JOBS="$JOBS" cargo nextest run --locked -p rc-remote -E 'test(/^ssh::proxy::live::/)' \
    --run-ignored only --no-fail-fast --success-output final --test-threads "$TEST_THREADS" "$@" \
    || status=$?
exit "$status"
