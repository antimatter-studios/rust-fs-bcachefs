#!/usr/bin/env bash
# The encrypted-unclean fixture is an unclean image, or the build stops (#962).
#
# The newest reference marks a mounted filesystem clean once it has been idle
# for a second or two. The set used to wait two seconds and list the tree
# before it killed the daemon, so its image was clean, the build passed, and
# only the oracle tests noticed. This runs the set's own lines from the
# supervisor over a stand-in daemon that does the same: any wait, or a listing
# of the tree, marks its image clean unless the daemon is stopped. No VM, no
# reference tool.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo/scripts/guest-build-fixtures.sh"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
fails=0
fail() { echo "FAIL  $*"; fails=$((fails + 1)); }

awk '/^step / { on = /^step "encrypted-unclean / } on { print }' "$script" >"$sandbox/set.sh"
grep -q 'encrypted-unclean\.img' "$sandbox/set.sh" ||
    fail "the encrypted-unclean set's lines were not found in $script"

cat >"$sandbox/stand-ins.sh" <<'STANDINS'
set -euo pipefail
ROOT="$CASE/root" out="$CASE/out" work="$CASE/work" age_dir=/age mnt=/mnt src="$CASE/root/src"
mkdir -p "$ROOT/age" "$ROOT/mnt" "$out" "$work"
fuse_pid='' daemon=none mounted=
step() { :; }
idle() { [ "$daemon" != running ] || echo clean >"$ROOT$mounted"; }
sync() { :; }
sleep() { idle; }
manifest() { idle; echo '{}' >"$2"; }
kill() {
    case "$1" in
        -STOP) daemon=stopped ;;
        -CONT) daemon=running ;;
    esac
}
fuse_mount() {
    mounted="$1" fuse_pid=4242
    case "$2" in ro*) daemon=reading ;; *) daemon=running; echo "$WRITTEN" >"$ROOT$1" ;; esac
}
fuse_kill() { daemon=none fuse_pid=''; }
bcachefs-ref() {
    local img="${!#}" state
    [ "$1" != format ] || { echo clean >"$ROOT$img"; return 0; }
    state="$(cat "$ROOT$img")"
    case "$1" in
        show-super) case "$state" in clean) echo 'Clean:   1' ;; *) echo 'Clean:   0' ;; esac ;;
        list_journal)
            case "$state" in
                clean) echo 'recovering from clean shutdown, journal seq 43' ;;
                empty) echo 'recovering from unclean shutdown' ;;
                *)
                    echo 'recovering from unclean shutdown'
                    echo 'journal read done, replaying entries 43-43'
                    echo '    btree_keys: btree=dirents level=0 u64s 7 type dirent 1:2:3 len 0 ver 0'
                    ;;
            esac
            ;;
        fsck)
            [ "$state" != unreplayable ] || return 4
            echo clean >"$ROOT$img"
            ;;
    esac
}
STANDINS

# run_set NAME WRITTEN: WRITTEN is what the daemon's writes leave on the image:
# unclean; clean at once; empty (unclean, with no key to replay); unreplayable.
run_set() {
    mkdir "$sandbox/$1"
    CASE="$sandbox/$1" WRITTEN="$2" \
        bash -c 'source "$1"; source "$2"' _ "$sandbox/stand-ins.sh" "$sandbox/set.sh" >"$sandbox/$1/log" 2>&1
}

run_set as-written unclean ||
    fail "the set stopped on a daemon that leaves an unclean image: $(tail -n 1 "$sandbox/as-written/log")"
[ "$(cat "$sandbox/as-written/out/encrypted-unclean.img")" = unclean ] ||
    fail "the set lets the daemon idle before its image is taken, so the image is clean"

for left in clean empty unreplayable; do
    if run_set "left-$left" "$left"; then
        fail "the build goes on when the encrypted-unclean image is left $left"
    elif ! grep -q '^encrypted-unclean: the image' "$sandbox/left-$left/log"; then
        fail "the build stops on a $left image without naming the set: $(tail -n 1 "$sandbox/left-$left/log")"
    fi
done

[ "$fails" = 0 ] && echo "PASS  the encrypted-unclean fixture is unclean, or the build stops naming it"
exit $((fails > 0))
