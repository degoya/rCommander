#!/usr/bin/env bash
#
# The live tests of the virus check's ClamAV client (RC-130-60): starts one clamd in Docker, runs
# rc-scan's `clamd::live::` tests against its socket and removes the container and the folder again -
# also after a failure or an interrupt. Not part of check.sh: it needs Docker.
#
# The container has no network and one signature of its own, the hash of the EICAR test pattern: no
# database is downloaded, and the pattern itself is in no file. The tests put it together in memory.
#
# Usage:
#   scripts/live-servers/clamd/run.sh                 # every live test
#   scripts/live-servers/clamd/run.sh <filter>...     # nextest's filters
#
# Environment: RC_JOBS, RC_TEST_THREADS and the lock's variables (scripts/lib/jobs.sh, lock.sh).
# Takes the build lock (scripts/lib/lock.sh) - never wrap it in flock.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
# shellcheck source=../../lib/jobs.sh
source "$ROOT/scripts/lib/jobs.sh"
# shellcheck source=../../lib/lock.sh
source "$ROOT/scripts/lib/lock.sh"
rc_take_lock "$@"
cd "$ROOT"

IMAGE="clamav/clamav:1.5.5_base@sha256:ee425afd8686954aa1cb6588d92d38ede7b26323e8a1c16b4a9fa1d05032463a"
NAME=rc-live-clamd

command -v docker > /dev/null 2>&1 || { echo "run.sh: docker is not installed" >&2; exit 2; }

# Not in /tmp: the client refuses a socket below a folder everybody may write to.
base="${XDG_RUNTIME_DIR:-}"
[[ -d "$base" && -w "$base" ]] || base="$HOME"
WORK="$(mktemp -d "$base/rc-live-clamd.XXXXXX")"
# shellcheck disable=SC2317,SC2329  # called by the trap
cleanup() {
    docker rm -f "$NAME" > /dev/null 2>&1 || true
    rm -rf "$WORK"
    echo "==> clamd removed"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# clamd runs as this user, so the socket is this user's: in a rootless Docker that is root's number.
user="$(id -u):$(id -g)"
[[ "$(docker info --format '{{.SecurityOptions}}')" != *rootless* ]] || user=0:0

mkdir "$WORK/db"
# SHA-256 and length of the test pattern.
echo "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f:68:Rc.Test.Pattern:73" \
    > "$WORK/db/rc-test.hsb"
# The folder has the same path in the container, so this is the client's configuration as well.
cat > "$WORK/clamd.conf" << CONF
Foreground yes
LocalSocket $WORK/clamd.sock
DatabaseDirectory $WORK/db
TemporaryDirectory /tmp
MaxFileSize 1M
StreamMaxLength 2M
AlertExceedsMax yes
AlertEncrypted yes
CONF

docker rm -f "$NAME" > /dev/null 2>&1 || true
echo "==> starting $NAME"
docker run -d --name "$NAME" --network none --user "$user" --cap-drop ALL \
    --security-opt no-new-privileges --read-only \
    --tmpfs /tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777 \
    --memory 512m --memory-swap 512m --pids-limit 256 \
    -v "$WORK:$WORK" --entrypoint clamd "$IMAGE" --config-file="$WORK/clamd.conf" > /dev/null

for _ in $(seq 1 120); do
    [[ -S "$WORK/clamd.sock" ]] && break
    sleep 0.5
done
if [[ ! -S "$WORK/clamd.sock" ]]; then
    echo "run.sh: clamd did not start" >&2
    docker logs --tail 40 "$NAME" >&2 || true
    exit 1
fi

export RC_LIVE_CLAMD_DIR="$WORK"
status=0
CARGO_BUILD_JOBS="$JOBS" cargo nextest run --locked -p rc-scan -E 'test(/^clamd::live::/)' \
    --run-ignored only --no-fail-fast --success-output final --test-threads "$TEST_THREADS" "$@" \
    || status=$?
exit "$status"
