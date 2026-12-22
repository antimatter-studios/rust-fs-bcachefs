#!/usr/bin/env bash
# The reconcile fixture set fsyncs its files before it kills the mount (#931).
#
# The set writes through the reference's mount and then kills the daemon, so
# the image holds only what the daemon had flushed. Measured on the reference:
# killed after a `sync`, and on a busy disk even after `sync` and two seconds
# more, an image could hold none of the four files, and the build stopped with
# no reconcile_work key. Files fsynced through the mount were always there. So
# this runs the set's own lines from the supervisor over a stand-in daemon that
# keeps only what was fsynced. No VM, no reference tool.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo/scripts/guest-build-fixtures.sh"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
fails=0
fail() { echo "FAIL  $*"; fails=$((fails + 1)); }

awk '/^step "reconcile / { on = 1 } on { print } on && /^cp .*reconcile\.img"$/ { exit }' \
    "$script" >"$sandbox/set.sh"
tail -n 1 "$sandbox/set.sh" | grep -q '^cp .*reconcile\.img"$' ||
    fail "the reconcile set's lines were not found in $script"

# Python loads this by itself: it notes each file the set fsyncs.
mkdir "$sandbox/py"
cat >"$sandbox/py/sitecustomize.py" <<'PY'
import os
real = os.fsync
def fsync(f):
    fd = f if isinstance(f, int) else f.fileno()
    real(fd)
    with open(os.environ["CASE"] + "/fsynced", "a") as log:
        log.write(os.path.basename(os.readlink("/proc/self/fd/%d" % fd)) + "\n")
os.fsync = fsync
PY

cat >"$sandbox/stand-ins.sh" <<'STANDINS'
set -euo pipefail
ROOT="$CASE/root" out="$CASE/out" work="$CASE/work" age_dir=/age mnt=/mnt
mkdir -p "$ROOT/age" "$ROOT/mnt" "$out" "$work" "$CASE/kept"
: >"$CASE/fsynced"
step() { :; }
sync() { :; }
sleep() { :; }
fuse_mount() { :; }
fuse_kill() {
    local f
    for f in "$ROOT$mnt"/*; do
        ! grep -qxF "${f##*/}" "$CASE/fsynced" || cp "$f" "$CASE/kept/"
    done
}
bcachefs-ref() {
    local f
    [ "$1" = list ] || return 0
    echo 'recovering from clean shutdown, journal seq 8'
    for f in "$CASE"/kept/*; do
        [ ! -e "$f" ] || echo 'u64s 5 type set 4096:128:U32_MAX len 0 ver 0'
    done
}
STANDINS

run_set() { # NAME SET
    mkdir "$sandbox/$1"
    CASE="$sandbox/$1" PYTHONPATH="$sandbox/py" \
        bash -c 'source "$1"; source "$2"' _ "$sandbox/stand-ins.sh" "$2" >"$sandbox/$1/log" 2>&1
}
kept() { find "$sandbox/$1/kept" -type f -name 'file[0-3]' | wc -l; }

run_set as-written "$sandbox/set.sh" ||
    fail "the reconcile set kills the mount before its writes are on the image: $(head -n 1 "$sandbox/as-written/log")"
[ "$(kept as-written)" = 4 ] ||
    fail "the killed mount left $(kept as-written) of the set's 4 files on the image"

# The control: with no fsync, the set must stop as CI's did.
grep -v 'fsync' "$sandbox/set.sh" >"$sandbox/no-fsync.sh"
if run_set no-fsync "$sandbox/no-fsync.sh"; then
    fail "a set that fsyncs nothing was accepted, so this guard cannot fail"
elif ! grep -q 'shows no reconcile_work key' "$sandbox/no-fsync/log"; then
    fail "the control stopped for another reason: $(head -n 1 "$sandbox/no-fsync/log")"
fi

[ "$fails" = 0 ] && echo "PASS  the reconcile fixture's files are fsynced before its mount is killed"
exit $((fails > 0))
