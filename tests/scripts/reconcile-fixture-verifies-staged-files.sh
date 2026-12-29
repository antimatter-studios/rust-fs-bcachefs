#!/usr/bin/env bash
# The reconcile fixture set proves all four staged files survive the
# reference replay (#872, #858). The set writes /file0../file3 through the
# reference's FUSE mount, kills it, replays the journal with the reference
# checker, and must then read all four complete files back through a
# read-only reference mount. A replay that loses /file3, truncates /file2,
# or changes /file1's bytes fails the set by file name.
#
# This runs the set's own lines from the supervisor over stand-ins for the
# reference tools and the mount, with no VM and no reference tool.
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

cat >"$sandbox/stand-ins.sh" <<'STANDINS'
set -euo pipefail
ROOT="$CASE/root" out="$CASE/out" work="$CASE/work" age_dir=/age mnt=/mnt
mkdir -p "$ROOT/age" "$ROOT/mnt" "$out" "$work"
step() { :; }
sync() { :; }
fuse_mount() { mkdir -p "$ROOT$mnt"; }
fuse_kill() { :; }
fuse_unmount() { :; }
bcachefs-ref() {
    case "$1" in
        fsck)
            if [ "$2" = -y ] && [ "${!#}" = /age/reconcile.img ]; then
                case "${REPLAY:-keep}" in
                    keep) ;;
                    lost-file3) rm -f "$ROOT$mnt/file3" ;;
                    short-file2) truncate -s 172032 "$ROOT$mnt/file2" ;;
                    corrupt-file1)
                        printf 'X' | dd of="$ROOT$mnt/file1" bs=1 seek=100 conv=notrunc status=none ;;
                esac
            fi
            return 0 ;;
        list)
            echo 'u64s 5 type set 4096:128:U32_MAX len 0 ver 0' ;;
        *) return 0 ;;
    esac
}
STANDINS

run_set() { # NAME REPLAY
    mkdir "$sandbox/$1"
    CASE="$sandbox/$1" REPLAY="$2" \
        bash -c 'source "$1"; source "$2"' _ "$sandbox/stand-ins.sh" "$sandbox/set.sh" \
        >"$sandbox/$1/log" 2>&1
}

# The control: all four staged files survive replay.
if ! run_set keep keep; then
    fail "the reconcile set refused all four staged files intact: $(head -n 3 "$sandbox/keep/log")"
fi

# A replay that loses a file, truncates one, or changes one file's bytes
# must fail the build and name that file.
for damage in lost-file3 short-file2 corrupt-file1; do
    file="${damage##*-}"
    if run_set "$damage" "$damage"; then
        fail "$damage: the reconcile set accepted a replay where /$file did not survive"
    elif ! grep -q "$file" "$sandbox/$damage/log"; then
        fail "$damage: the failure did not name /$file: $(head -n 3 "$sandbox/$damage/log")"
    fi
done

[ "$fails" = 0 ] && echo "PASS  the reconcile fixture verifies all four staged files through the reference after replay"
exit $(( fails > 0 ))
