#!/usr/bin/env bash
# The reconcile fixture set states whether its disk is rotational (#911).
#
# The reference formatter records that from the disk under the image unless it
# is told, and the lister shows reconcile_work_phys keys only on an image
# recorded as rotational. So a set that does not say builds on one disk and
# stops on another. This runs the set's own lines from the supervisor, with
# stand-ins for the reference tools that answer as the measured ones do, once
# on a disk of each kind. It also runs the lines that record the value every
# published image was formatted with. No VM, no reference tool.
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
awk '/^for img in / && /"\$out"\/\*\.img/ { on = 1 } on { print } on && /^done/ { exit }' \
    "$script" >"$sandbox/record.sh"

cat >"$sandbox/stand-ins.sh" <<'STANDINS'
set -euo pipefail
ROOT="$CASE/root" out="$CASE/out" work="$CASE/work" age_dir=/age mnt=/mnt
mkdir -p "$ROOT/age" "$ROOT/mnt" "$out" "$work"
step() { :; }
sync() { :; }
fuse_mount() { :; }
fuse_kill() { :; }
# Used by the supervisor's lines once #875 lands.
run_logged() { local log="$1"; shift; "$@" >"$log" 2>&1; }
bcachefs-ref() {
    local op="$1" arg rotational="$DISK_ROTATIONAL"
    case "$op" in
        format)
            for arg in "$@"; do
                case "$arg" in
                    --rotational | --rotational=1) rotational=1 ;;
                    --norotational | --rotational=0) rotational=0 ;;
                esac
            done
            echo "$rotational" >"$CASE/rotational"
            ;;
        list)
            if [ "$3" = reconcile_work ] ||
                { [ "$3" = reconcile_work_phys ] && [ "$(cat "$CASE/rotational")" = 1 ]; }; then
                echo 'u64s 5 type set 4096:128:U32_MAX len 0 ver 0'
            fi
            ;;
        show-super)
            case "${!#}" in
                */spinning.img) echo '  Rotational:                              1' ;;
                */flash.img) echo '  Rotational:                              0' ;;
                *) return 1 ;;
            esac
            ;;
    esac
}
STANDINS

for disk in 0 1; do
    case="$sandbox/disk-$disk"
    mkdir "$case"
    if ! CASE="$case" DISK_ROTATIONAL="$disk" \
        bash -c 'source "$1"; source "$2"' _ "$sandbox/stand-ins.sh" "$sandbox/set.sh" >"$case/log" 2>&1; then
        fail "the reconcile set does not build where the disk's rotational flag is $disk: $(head -n 1 "$case/log")"
    elif [ "$(cat "$case/rotational")" != 1 ] || [ ! -e "$case/out/reconcile.img" ]; then
        fail "the reconcile set was not formatted as rotational where the disk's flag is $disk"
    fi
done

# An image whose value cannot be read is named, not left out.
case="$sandbox/record"
mkdir -p "$case/out"
touch "$case/out/flash.img" "$case/out/spinning.img" "$case/out/unreadable.img"
CASE="$case" DISK_ROTATIONAL=0 \
    bash -c 'source "$1"; source "$2"' _ "$sandbox/stand-ins.sh" "$sandbox/record.sh" >"$case/log" 2>&1 ||
    fail "recording the rotational values failed: $(head -n 1 "$case/log")"
want=$'flash.img 0\nspinning.img 1\nunreadable.img not printed'
got="$(cat "$case/out/rotational.txt" 2>/dev/null)"
[ "$got" = "$want" ] ||
    fail "rotational.txt does not record the value each published image was formatted with: '${got:-no file}'"

[ "$fails" = 0 ] && echo "PASS  the reconcile fixture states its rotational setting and every set's is recorded"
exit $((fails > 0))
