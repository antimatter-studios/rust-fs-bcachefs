#!/usr/bin/env bash
# guest-write-study.sh -- runs as root INSIDE the harness VM, from
# scripts/guest-build-fixtures.sh. The before/after pairs the write path is
# learned from (issue #20).
#
# One small formatted filesystem is settled into a base image; then, for
# each operation, a copy of the base is mounted by the reference
# implementation (its FUSE mount, scripts/vm-setup.sh), the one operation is
# done through the mount, and the image is settled again. Every btree of
# the base and of each result is dumped by the reference lister, so the
# difference between a pair is everything that operation changed on disk:
# the keys a writer has to produce, bookkeeping included.
#
# SETTLING. The pinned release's FUSE daemon aborts when it is unmounted,
# so a mount never ends in a clean shutdown. Each mount is therefore ended
# the same way -- everything under it is fsynced, the daemon is killed --
# and the reference checker replays the journal and shuts the filesystem
# down cleanly (`fsck -y`). It must report no error fixed: a settle that
# repaired something would put the repair, not the operation, in the diff.
#
# Writes into /share/fixtures/write-study:
#   base.img, base.<btree>.txt, base.super.txt
#   <op>.img, <op>.<btree>.txt, <op>.super.txt, <op>.fsck.txt
set -euo pipefail
# One deadline per step, five minutes unless the step says otherwise
# (scripts/guest-watchdog.sh).
owned_watchdog=
[ -n "${WATCHDOG_PID:-}" ] || owned_watchdog=yes
# shellcheck source=scripts/guest-watchdog.sh
source "${BCACHEFS_STUDY_WATCHDOG:-/repo/scripts/guest-watchdog.sh}"
[ -z "$owned_watchdog" ] || owned_watchdog="${WATCHDOG_PID:-}"

ROOT="${BCACHEFS_REF_ROOT:-/srv/ref-trixie}"
out="${BCACHEFS_STUDY_OUT:-/share/fixtures/write-study}"
scratch='' owner='' fuse_pid='' tool_pid=''

# Whether the study's mount occupies its path. A mount outlives its killed
# daemon, and every stat of it then fails with ENOTCONN, so `mountpoint` calls
# it no mount point: only the kernel's mount table still shows it.
mount_attached() {
    mountpoint -q "$ROOT$mnt" ||
        findmnt --kernel --noheadings --raw --nocanonicalize \
            --mountpoint "$ROOT$mnt" --output ID >/dev/null
}

stop_fuse() {
    if [ -n "$fuse_pid" ]; then
        kill -KILL -- "-$fuse_pid" "$fuse_pid" 2>/dev/null || true
        for _ in {1..50}; do
            kill -0 "$fuse_pid" 2>/dev/null || break
            sleep 0.1
        done
        if kill -0 "$fuse_pid" 2>/dev/null; then
            echo "write-study: owned FUSE process $fuse_pid did not stop" >&2
            return 1
        fi
        wait "$fuse_pid" 2>/dev/null || true
        fuse_pid=
    fi
    if mount_attached; then
        fusermount3 -uz "$ROOT$mnt" 2>/dev/null || umount -l "$ROOT$mnt" 2>/dev/null || return 1
        ! mount_attached || return 1
    fi
}

cleanup() {
    local status=$?
    local cleanup_status=0
    local unmounted=yes
    trap - EXIT
    trap '' HUP INT TERM
    if [ -n "$tool_pid" ]; then
        kill -KILL -- "-$tool_pid" "$tool_pid" 2>/dev/null || true
        for _ in {1..50}; do
            kill -0 "$tool_pid" 2>/dev/null || break
            sleep 0.1
        done
        if kill -0 "$tool_pid" 2>/dev/null; then
            echo "write-study: owned tool $tool_pid did not stop; retained $scratch" >&2
            unmounted=no
            cleanup_status=1
        fi
    fi
    if [ -n "${mnt:-}" ] && ! stop_fuse; then
        echo "write-study: owned mount is still busy; retained $scratch" >&2
        unmounted=no
        cleanup_status=1
    fi
    if [ "$unmounted" = yes ] && [ -n "$scratch" ] && [ -f "$scratch/.owner" ] &&
        [ "$(cat "$scratch/.owner")" = "$owner" ]; then
        # Retry once on this verified, private path: rm can remove .owner
        # before a directory error, so rechecking that marker would leak it.
        # Both failures are guarded so the watchdog is still stopped below.
        if ! rm -rf -- "$scratch" && ! rm -rf -- "$scratch"; then
            echo "write-study: owned scratch cleanup failed; retained $scratch" >&2
            cleanup_status=1
        fi
    fi
    if [ -n "$owned_watchdog" ]; then
        kill "$owned_watchdog" 2>/dev/null || true
        wait "$owned_watchdog" 2>/dev/null || true
    fi
    # Cleanup errors fail a successful operation, never replace its failure
    # (including the signal-specific status captured by the EXIT trap).
    if [ "$status" -eq 0 ]; then
        status=$cleanup_status
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

# Foreground reference calls and copies are waitable, so a signal can stop
# their exact child before removing the images it might still be using.
run_owned() {
    local status=0
    # A separate session contains any wrapper children as well as the tool.
    setsid -- "$@" &
    tool_pid=$!
    wait "$tool_pid" || status=$?
    tool_pid=
    return "$status"
}
bcachefs-ref() { run_owned bcachefs-ref "$@"; }
cp() { run_owned cp "$@"; }

# format_image LOG OPTION... IMAGE: format IMAGE with the formatter's output in
# LOG. When it fails, its command, status and output go to the job's log too:
# LOG stays in the guest's share, which goes with the runner (#943).
format_image() {
    local log="$1" status=0
    shift
    bcachefs-ref format "$@" >"$log" 2>&1 || status=$?
    if [ "$status" != 0 ]; then
        echo "write-study: command failed with status $status: bcachefs-ref format $*" >&2
        echo "write-study: the tail of $log:" >&2
        tail -n 60 -- "$log" >&2
    fi
    return "$status"
}

mkdir -p "$out" "$ROOT/var/tmp"
scratch="$(mktemp -d "$ROOT/var/tmp/write-study.XXXXXXXX")"
work="${scratch#"$ROOT"}"
mnt="$work/mnt"
owner="write-study:$$:$work"
printf '%s\n' "$owner" >"$scratch/.owner"
mkdir "$ROOT$mnt"

# Every btree the reference lister knows by name (S1's list); one that does
# not exist on this version is reported by the lister and skipped.
BTREES="extents inodes dirents xattrs alloc quotas stripes reflink subvolumes
snapshots lru freespace need_discard backpointers bucket_gens snapshot_trees
deleted_inodes logged_ops reconcile_work subvolume_children accounting"

mount_rw() { # IMAGE
    setsid -- bcachefs-ref fusemount -f -o rw,noatime "$1" "$mnt" >"$ROOT$work/fuse.log" 2>&1 &
    fuse_pid=$!
    for _ in $(seq 1 60); do
        mountpoint -q "$ROOT$mnt" && return 0
        sleep 1
    done
    echo "write-study: the reference implementation did not mount $1" >&2
    grep -v '^\[<0>\]' "$ROOT$work/fuse.log" | tail -n 20 >&2
    exit 1
}

# Every file and directory under the mount, fsynced. On a busy disk a `sync`
# and a wait did not make the daemon's writes durable, where an fsync of each
# file did (#933, #936). Directories too: an unlink or a rename may change
# nothing else. Nothing is read, and a failed fsync fails the study.
FSYNC_TREE='
import os, stat, sys
def fsync(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)
def refuse(error):
    raise error
for parent, _, names in os.walk(sys.argv[1], topdown=False, onerror=refuse):
    for name in sorted(names):
        path = os.path.join(parent, name)
        if stat.S_ISREG(os.lstat(path).st_mode):
            fsync(path)
    fsync(parent)
'
fuse_fsync() { run_owned python3 -c "$FSYNC_TREE" "$ROOT$mnt"; }

settle() { # IMAGE NAME
    fuse_fsync
    sync
    sleep 2
    stop_fuse
    if ! bcachefs-ref fsck -y "$1" >"$out/$2.settle.txt" 2>&1 ||
        grep -q 'errors fixed\|errors this recovery' "$out/$2.settle.txt"; then
        echo "write-study: settling $2 was not a clean replay:" >&2
        tail -n 20 "$out/$2.settle.txt" >&2
        exit 1
    fi
}

dump() { # IMAGE NAME
    bcachefs-ref show-super "$1" >"$out/$2.super.txt" 2>&1
    for b in $BTREES; do
        bcachefs-ref list -b "$b" "$1" >"$out/$2.$b.txt" 2>&1 || true
    done
    # The packed key format of every node (#82: tests/oracle_formats.rs).
    for b in inodes dirents extents; do
        bcachefs-ref list -b "$b" -m formats "$1" >"$out/$2.$b.formats.txt" 2>&1 || true
    done
    if ! bcachefs-ref fsck -n "$1" >"$out/$2.fsck.txt" 2>&1; then
        echo "write-study: the reference checker did not pass $2" >&2
        tail -n 20 "$out/$2.fsck.txt" >&2
        exit 1
    fi
}

# The base: one directory holding one file, everything else as formatted.
step "write-study: base"
base="$work/base.img"
truncate -s 64M "$ROOT$base"
format_image "$scratch/format.log" -q "$base"
mount_rw "$base"
mkdir "$ROOT$mnt/d"
printf 'an existing file\n' >"$ROOT$mnt/d/existing"
settle "$base" base
dump "$base" base
cp --sparse=always "$ROOT$base" "$out/base.img"
# The same base on 4096-byte blocks, for writes on larger blocks (#87).
# Its nodes are 256k: at the 32k this size of image gets by default a node
# is eight such blocks, the settled image's nodes had no block left, and
# this writer appends to a node but cannot rewrite one (#44).
step "write-study: base-bs4k"
base4k="$work/base-bs4k.img"
# 128M: the formatter refuses 256k nodes on anything smaller.
truncate -s 128M "$ROOT$base4k"
format_image "$scratch/format.log" -q --block_size=4096 --btree_node_size=256k "$base4k"
mount_rw "$base4k"
mkdir "$ROOT$mnt/d"
printf 'an existing file\n' >"$ROOT$mnt/d/existing"
settle "$base4k" base-bs4k
dump "$base4k" base-bs4k
cp --sparse=always "$ROOT$base4k" "$out/base-bs4k.img"

# NODES SMALLER THAN BUCKETS (#109): 64k nodes in 128k buckets (the newest
# reference refuses nodes under 64k, #943), the
# base image's one directory and file, settled; then a thousand files
# written through the mount, so the reference grows its btrees there and
# the dump shows how it places nodes in buckets (alloc, backpointers).
step "write-study: base-small-nodes"
small="$work/base-small-nodes.img"
truncate -s 128M "$ROOT$small"
format_image "$out/base-small-nodes.format.txt" -q --btree_node_size=64k --bucket_size=128k "$small"
mount_rw "$small"
mkdir "$ROOT$mnt/d"
printf 'an existing file\n' >"$ROOT$mnt/d/existing"
settle "$small" base-small-nodes
dump "$small" base-small-nodes
cp --sparse=always "$ROOT$small" "$out/base-small-nodes.img"
step "write-study: small-nodes-grown"
mount_rw "$small"
for i in $(seq 1 1000); do printf '%s\n' "$i" >"$ROOT$mnt/d/f$i"; done
settle "$small" small-nodes-grown
dump "$small" small-nodes-grown
cp --sparse=always "$ROOT$small" "$out/small-nodes-grown.img"

# name | what is done through the mount, with $M the mount point
ops=(
    'create-small|printf "hello\n" > "$M/d/new.txt"'
    'create-empty|: > "$M/d/empty"'
    'create-large|head -c 300000 /dev/zero | tr "\0" "x" > "$M/d/big.bin"'
    'mkdir|mkdir "$M/d/sub"'
    'unlink|rm "$M/d/existing"'
    'rename|mv "$M/d/existing" "$M/d/renamed"'
    'truncate|truncate -s 0 "$M/d/existing"'
    'overwrite|printf "changed\n" > "$M/d/existing"'
    # #104: a file renamed over an existing one, and a directory (with a
    # file in it) moved into another directory.
    'rename-over|printf "other\n" > "$M/d/other" && sync && mv "$M/d/other" "$M/d/existing"'
    'move-dir|mkdir -p "$M/d/a/x" "$M/d/b" && printf "in x\n" > "$M/d/a/x/f" && sync && mv "$M/d/a/x" "$M/d/b/x"'
)
for entry in "${ops[@]}"; do
    name="${entry%%|*}"
    action="${entry#*|}"
    step "write-study: $name"
    img="$work/$name.img"
    cp --sparse=always "$ROOT$base" "$ROOT$img"
    mount_rw "$img"
    M="$ROOT$mnt" bash -euc "$action"
    settle "$img" "$name"
    dump "$img" "$name"
    cp --sparse=always "$ROOT$img" "$out/$name.img"
done

# THE INLINE LIMIT (#79): where the reference stops storing a file inline.
# One file of every size from 1 to 2100 bytes, and from just under to just
# over one and two 4096-byte blocks (4090..4200, 8190..8300; #87), is
# written through the mount, once on a default image and once with
# 4096-byte blocks (the block4k fixture's option), and the lister shows
# which became inline_data and how the extents are cut. /d/grow
# is written at 100 bytes, flushed, then grown to 3000, to show what growing
# past the limit does. sizes.txt is the mount's own `inode size name` for
# each file, so a test can join the lister's keys to sizes without this
# crate's reader.
for variant in 'inline-default|' 'inline-bs4k|--block_size=4096'; do
    name="${variant%%|*}"
    opts="${variant#*|}"
    step "write-study: $name"
    img="$work/$name.img"
    truncate -s 128M "$ROOT$img"
    # shellcheck disable=SC2086 # $opts is empty or one option
    format_image "$out/$name.format.txt" -q $opts "$img"
    mount_rw "$img"
    M="$ROOT$mnt"
    mkdir "$M/d"
    head -c 100 /dev/zero | tr '\0' g >"$M/d/grow"
    for n in $(seq 1 2100) $(seq 4090 4200) $(seq 8190 8300); do
        head -c "$n" /dev/zero | tr '\0' x >"$M/d/s$n"
    done
    sync
    sleep 2
    head -c 2900 /dev/zero | tr '\0' g >>"$M/d/grow"
    (cd "$M/d" && stat -c '%i %s %n' grow s*) >"$out/$name.sizes.txt"
    settle "$img" "$name"
    dump "$img" "$name"
    cp --sparse=always "$ROOT$img" "$out/$name.img"
done

# DIRENT COLLISIONS (#78): where an entry goes when its name's hash slot is
# taken. SipHash slots are 63 bits wide, so no collision can be had by
# chance; with --str_hash=crc32c four names of one length collide by
# construction: CRC is linear, so equal-length names whose XOR difference
# has a CRC of 0 collide whatever the seed, init or final XOR
# (tests/oracle_collisions.rs checks the four, and why). They are created in
# order through the mount; then the second is removed, then created again,
# each step settled and dumped, so the lister shows where each went.
COLLIDE="CAAAAAAAAAAAAAAA CBBF@MBKAAAAAAAA COA@GJOCFAAAAAAA CLBGFFLIFAAAAAAA"
step "write-study: collide"
img="$work/collide.img"
truncate -s 64M "$ROOT$img"
format_image "$out/collide.format.txt" -q --str_hash=crc32c "$img"
mount_rw "$img"
mkdir "$ROOT$mnt/d"
for n in $COLLIDE plain; do printf '%s\n' "$n" >"$ROOT$mnt/d/$n"; done
settle "$img" collide
dump "$img" collide
cp --sparse=always "$ROOT$img" "$out/collide.img"
for step in 'collide-unlink|rm "$M/d/CBBF@MBKAAAAAAAA"' \
    'collide-recreate|printf "%s\n" CBBF@MBKAAAAAAAA >"$M/d/CBBF@MBKAAAAAAAA"'; do
    name="${step%%|*}"
    step "write-study: $name"
    mount_rw "$img"
    M="$ROOT$mnt" bash -euc "${step#*|}"
    settle "$img" "$name"
    dump "$img" "$name"
    cp --sparse=always "$ROOT$img" "$out/$name.img"
done

# PER-INODE OPTIONS (#81): the inode fields after dev hold per-inode
# options, set through the mount as bcachefs.* xattrs. On a directory and
# on a file, then a file created in the directory afterwards, to see what
# a new inode takes from its parent. Each attempt's outcome goes to
# options.txt (a refusal is a recorded answer); the image is dumped after.
step "write-study: options"
img="$work/options.img"
truncate -s 64M "$ROOT$img"
format_image "$out/options.format.txt" -q "$img"
mount_rw "$img"
M="$ROOT$mnt"
mkdir "$M/o"
printf 'before the option\n' >"$M/o/before"
printf 'a file with its own options\n' >"$M/own"
python3 - "$M" >"$out/options.txt" 2>&1 <<'PY'
import os, sys
m = sys.argv[1]
for path, name, value in [
    ("o", "bcachefs.compression", "lz4"),
    ("o", "bcachefs.background_compression", "zstd"),
    ("own", "bcachefs.data_checksum", "crc64"),
    ("own", "bcachefs.data_replicas", "1"),
    ("own", "bcachefs.compression", "gzip"),
]:
    try:
        os.setxattr(os.path.join(m, path), name, value.encode())
        print(f"ok {path} {name}={value}")
    except OSError as e:
        print(f"error {path} {name}={value}: {e}")
PY
printf 'after the option\n' >"$M/o/after"
mkdir "$M/o/sub"
settle "$img" options
dump "$img" options
cp --sparse=always "$ROOT$img" "$out/options.img"

# PER-INODE OPTIONS, OFFLINE (#81). The mount refuses the bcachefs.*
# xattrs above; the reference tool's offline key editor (`kvdb`, S1 6.12)
# is the other way S1 names to set an inode's fields by name. The pinned
# one refuses them too: of a varint-packed value, only the fields of its
# fixed header can be edited, and `update inodes <pos> bi_compression=2` answers
# "bch_inode_v3 has no field 'bi_compression'" (CI run 37807307021). So
# one file is made through the mount and settled, kvdb prints its inode
# (how it names the fixed header's fields and flag bits) and is asked for
# the option again. kvdb-options.txt records both; nothing here fails the
# build: tests/oracle_inode_fields.rs reads the answer, and fails the day
# the editor takes an option.
step "write-study: kvdb-options"
img="$work/kvdb-options.img"
truncate -s 64M "$ROOT$img"
format_image "$out/kvdb-options.format.txt" -q "$img"
mount_rw "$img"
printf 'a file to give an option\n' >"$ROOT$mnt/own"
ino="$(stat -c %i "$ROOT$mnt/own")"
settle "$img" kvdb-options
{
    echo "## get inodes 0:$ino:4294967295"
    echo "get inodes 0:$ino:4294967295" | timeout 120 bcachefs-ref kvdb "$img" 2>&1 ||
        echo "exit $?"
    echo "## update inodes 0:$ino:4294967295 bi_compression=2"
    echo "update inodes 0:$ino:4294967295 bi_compression=2" |
        timeout 120 bcachefs-ref kvdb --rw "$img" 2>&1 || echo "exit $?"
} >"$out/kvdb-options.txt" 2>&1 || true
grep -v '^\(Using\|starting\|  with\|recovering\|Journal\|going\|clean\|.*\.\.\. done\)' \
    "$out/kvdb-options.txt" | sed 's/^/kvdb-options: /' || true
# XATTR SLOTS (#77): two of aged's xattrs, the first set on a fresh file
# and one set on a directory, are not at the SipHash slot the inode's
# hash_seed gives. The same steps are taken here one mount each, settled
# and dumped after each, so a slot can be checked against the seed the
# inode had when it was set: the first xattr of the filesystem, one on a
# directory, one on a second file; then the aging script's order in a
# single mount under /y; then one xattr of every name length from 1 to
# 24 on one file, since only names of 6 bytes and less were seen to fit.
SETX='import os,sys; os.setxattr(sys.argv[1], sys.argv[2], sys.argv[3].encode())'
img="$work/xattr.img"
truncate -s 64M "$ROOT$img"
format_image "$out/xattr.format.txt" -q "$img"
for step in \
    'xattr-first|mkdir "$M/x"; printf "one attribute" >"$M/x/one.txt"; python3 -c "$SETX" "$M/x/one.txt" user.greeting hello' \
    'xattr-dir|python3 -c "$SETX" "$M/x" user.on-a-directory dir' \
    'xattr-second|printf "many" >"$M/x/many.txt"; python3 -c "$SETX" "$M/x/many.txt" user.attr00 ""' \
    'xattr-together|mkdir "$M/y"; printf "one attribute" >"$M/y/one.txt"; python3 -c "$SETX" "$M/y/one.txt" user.greeting hello; printf "many" >"$M/y/many.txt"; for i in 00 01 02; do python3 -c "$SETX" "$M/y/many.txt" user.attr$i v; done; python3 -c "$SETX" "$M/y" user.on-a-directory dir' \
    'xattr-lengths|printf "lengths" >"$M/x/lengths.txt"; for n in $(seq 1 24); do python3 -c "$SETX" "$M/x/lengths.txt" "user.$(head -c "$n" /dev/zero | tr "\\0" k)" v; done'; do
    name="${step%%|*}"
    step "write-study: $name"
    mount_rw "$img"
    M="$ROOT$mnt" SETX="$SETX" bash -euc "${step#*|}"
    settle "$img" "$name"
    dump "$img" "$name"
    cp --sparse=always "$ROOT$img" "$out/$name.img"
done
# XATTR COLLISIONS AND CRC32C XATTR SLOTS (#106). On a --str_hash=crc32c
# image, the four names that collide as dirents (DIRENT COLLISIONS above)
# are set as user xattrs on one file, in order, with one name of every
# length from 1 to 24 beside them and a trusted xattr on the directory,
# so the dump shows the crc32c xattr hash and the run colliding names make.
# Then the second is removed, and set again, each step settled and dumped.
img="$work/xcollide.img"
truncate -s 64M "$ROOT$img"
format_image "$out/xcollide.format.txt" -q --str_hash=crc32c "$img"
RMX='import os,sys; os.removexattr(sys.argv[1], sys.argv[2])'
for step in \
    'xcollide|mkdir "$M/x"; printf "c" >"$M/x/f"; for n in $COLLIDE; do python3 -c "$SETX" "$M/x/f" "user.$n" "$n"; done; for n in $(seq 1 24); do python3 -c "$SETX" "$M/x/f" "user.$(head -c "$n" /dev/zero | tr "\\0" k)" v; done; python3 -c "$SETX" "$M/x" trusted.t d' \
    'xcollide-remove|python3 -c "$RMX" "$M/x/f" user.CBBF@MBKAAAAAAAA' \
    'xcollide-reset|python3 -c "$SETX" "$M/x/f" user.CBBF@MBKAAAAAAAA again'; do
    name="${step%%|*}"
    step "write-study: $name"
    mount_rw "$img"
    M="$ROOT$mnt" SETX="$SETX" RMX="$RMX" COLLIDE="$COLLIDE" bash -euc "${step#*|}"
    settle "$img" "$name"
    dump "$img" "$name"
    cp --sparse=always "$ROOT$img" "$out/$name.img"
done
