#!/bin/busybox sh
# shellcheck shell=dash
# kernel-oracle-init.sh -- /init of the reference kernel module's VM (built
# and booted by scripts/kernel-oracle.sh). Loads the module, mounts the
# image on /dev/vda, writes the tree from /tree, a hard link, a reflink, a
# subvolume and a snapshot of it, prints the manifest as the mount reports
# it, unmounts and powers off. Every line the host reads goes to ttyS1 and
# starts with `ORACLE `: `ORACLE key: value` for kernel.txt;
# `ORACLE M<TAB>path<TAB>type<TAB>mode<TAB>ino<TAB>nlink<TAB>size<TAB>extra`
# for the manifest (extra: a file's sha256, a symlink's target).
/bin/busybox --install -s /bin
mkdir -p /proc /sys /dev /mnt /tmp
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
# The record goes to the second serial port, which nothing else writes:
# the kernel prints its messages on the console, and one once landed in
# the middle of a manifest line (#134).
exec 3>/dev/ttyS1
say() { echo "ORACLE $*" >&3; }

say "kernel: $(uname -r)"
failed=
for m in $(cat /modules.order); do
    insmod "/lib/modules/$m" 2>/dev/null || failed="$failed $m"
done
if grep -qw bcachefs /proc/filesystems; then
    say "module: loaded"
else
    say "module: not loaded (insmod failed:${failed:- none})"
fi
for _ in 1 2 3 4 5 6 7 8 9 10; do
    [ -b /dev/vda ] && { grep -qw oracle=judge /proc/cmdline || { [ -b /dev/vdb ] && [ -b /dev/vdc ] && [ -b /dev/vdd ] && [ -b /dev/vde ]; }; } && break
    sleep 1
done

# THE JUDGE BOOT (#141): the only disk is the gzip filesystem this crate
# wrote into after the first boot; read its file back and stop.
if grep -qw oracle=judge /proc/cmdline; then
    if mount -t bcachefs -o ro,noatime /dev/vda /mnt 2>/tmp/judge.err; then
        say "judge.read: $(sha256sum /mnt/written.txt 2>&1 | cut -d' ' -f1)"
        say "judge.optread: $(sha256sum /mnt/optdir/ours.txt 2>&1 | cut -d' ' -f1)"
        umount /mnt
    else
        say "judge.read: mount failed ($(head -c 200 /tmp/judge.err))"
    fi
    # Check the unmounted disks in this guest, including the image just
    # written by the host. A stopped checker prevents subsequent checks.
    limit=$(sed -n 's/.* oracle_tool_limit=\([0-9]*\).*/\1/p' /proc/cmdline)
    limit=${limit:-60}
    stopped=
    grep -qw oracle_skip_tools=1 /proc/cmdline && stopped=1
    for spec in kernel:/dev/vdb kernel-reuse:/dev/vdc kernel-rootsnap:/dev/vdd kernel-written:/dev/vda kernel-prealloc:/dev/vde; do
        name=${spec%%:*}
        device=${spec#*:}
        if [ -n "$stopped" ]; then
            say "F $name not-run"
            continue
        fi
        status=0
        timeout -s KILL "$limit" bcachefs fsck -n "$device" >/tmp/fsck.out 2>&1 || status=$?
        say "F $name $status $(base64 -w 0 /tmp/fsck.out)"
        case "$status" in 124|137) stopped=1 ;; esac
    done
    for spec in kernel-prealloc:/dev/vde:extents kernel-prealloc:/dev/vde:inodes kernel-written:/dev/vda:inodes \
        kernel:/dev/vdb:reflink kernel:/dev/vdb:subvolumes kernel:/dev/vdb:snapshots \
        kernel:/dev/vdb:snapshot_trees kernel:/dev/vdb:inodes kernel:/dev/vdb:dirents kernel:/dev/vdb:extents; do
        name=${spec%%:*}
        rest=${spec#*:}
        device=${rest%%:*}
        tree=${rest#*:}
        if [ -n "$stopped" ]; then
            say "L $name $tree not-run"
            continue
        fi
        status=0
        # Keep the lister's keys (stdout) and its progress (stderr) apart:
        # sharing a descriptor can put a progress line inside a key line, and
        # the nightly comparison then names a line no other build holds.
        timeout -s KILL "$limit" bcachefs list -b "$tree" "$device" \
            >/tmp/list.out 2>/tmp/list.err || status=$?
        say "L $name $tree $status"
        cat /tmp/list.out /tmp/list.err >/tmp/list.both
        base64 /tmp/list.both | sed 's/^/ORACLE D /' >&3
        say "L end"
        case "$status" in 124|137) stopped=1 ;; esac
    done
    sync
    poweroff -f
fi

# Format the virtio disks in the guest: the runner need not provide loop
# devices. A failure remains visible in the oracle record and later mounts.
bcachefs format -q /dev/vda 2>/tmp/format.err || say "format: failed ($(head -c 200 /tmp/format.err))"
bcachefs format -q /dev/vdb 2>/tmp/format.err || say "reuse-format: failed ($(head -c 200 /tmp/format.err))"
bcachefs format -q /dev/vdc 2>/tmp/format.err || say "rootsnap-format: failed ($(head -c 200 /tmp/format.err))"
if bcachefs format -q --compression=gzip /dev/vdd 2>/tmp/format.err; then
    say "written-format: ok"
else
    say "written-format: failed ($(head -c 200 /tmp/format.err))"
fi
bcachefs format -q /dev/vde 2>/tmp/format.err || say "prealloc-format: failed ($(head -c 200 /tmp/format.err))"

# Reconcile off, so the work the background_compression=zstd file queues is
# still queued at unmount: the reconcile_work keys the checker's tests change
# are in kernel.img on every build. With it on, the module's thread raced the
# unmount, and a rebuild could finish the work first and keep none (#600).
if mount -t bcachefs -o noatime,reconcile_enabled=0 /dev/vda /mnt 2>/tmp/mount.err; then
    say "mount: ok"
    cp -a /tree/. /mnt/
    ln /mnt/hello.txt /mnt/dir/hello-again.txt
    # A reflink (#7): the clone shares big/random.bin's data through the
    # reflink btree, and both files then read through a reflink_p.
    if ficlone /mnt/big/random.bin /mnt/big/random-clone.bin 2>/tmp/ficlone.err; then
        say "reflink: ok"
    else
        say "reflink: failed ($(head -c 200 /tmp/ficlone.err))"
    fi
    # A subvolume and a snapshot of it (#12), by the reference tool: the
    # snapshot keeps the files as they were, the subvolume goes on to
    # change one, remove one and add one.
    if bcachefs subvolume create /mnt/sv 2>/tmp/snap.err; then
        echo "kept" >/mnt/sv/kept.txt
        echo "before the snapshot" >/mnt/sv/changed.txt
        echo "removed after the snapshot" >/mnt/sv/gone.txt
        mkdir /mnt/sv/inner
        echo "inner" >/mnt/sv/inner/file.txt
        sync
        if bcachefs subvolume snapshot /mnt/sv /mnt/snap 2>>/tmp/snap.err; then
            echo "after the snapshot, longer than before" >/mnt/sv/changed.txt
            rm /mnt/sv/gone.txt
            echo "new" >/mnt/sv/new.txt
            say "snapshot: ok"
        else
            say "snapshot: failed ($(head -c 200 /tmp/snap.err))"
        fi
    else
        say "snapshot: failed ($(head -c 200 /tmp/snap.err))"
    fi
    # Per-file options (#81), by the reference tool: each set on an empty
    # file, which is then written; and one set on a directory, whose new
    # file inherits it. Each file's options as the tool reads them back go
    # to the record as `ORACLE O<TAB>path<TAB>line`.
    mkdir /mnt/opts /mnt/opts/dir
    for spec in compression=lz4 compression=gzip compression=zstd \
        background_compression=zstd data_checksum=none data_checksum=crc64 \
        data_checksum=xxhash data_replicas=1; do
        f="/mnt/opts/${spec%%=*}-${spec#*=}"
        : >"$f"
        if bcachefs set-file-option "--$spec" "$f" 2>/tmp/opt.err; then
            say "option.$spec: ok"
        else
            say "option.$spec: failed ($(head -c 200 /tmp/opt.err | tr '\n' ' '))"
        fi
        yes "a line of text for $spec" | head -c 131072 >>"$f"
    done
    if bcachefs set-file-option --compression=zstd /mnt/opts/dir 2>/tmp/opt.err; then
        say "option.dir.compression=zstd: ok"
    else
        say "option.dir.compression=zstd: failed ($(head -c 200 /tmp/opt.err | tr '\n' ' '))"
    fi
    yes "inherited" | head -c 131072 >/mnt/opts/dir/inherited
    sync
    for f in /mnt/opts/* /mnt/opts/dir/inherited; do
        bcachefs get-file-option "$f" 2>&1 | while read -r line; do
            say "$(printf 'O\t%s\t%s' "${f#/mnt}" "$line")"
        done
    done
    sync
    cd /mnt || exit 1
    find . -mindepth 1 | sort | while read -r p; do
        case "$p" in ./lost+found | ./lost+found/*) continue ;; esac
        path="${p#.}"
        # shellcheck disable=SC2046 # five numbers, split on purpose
        set -- $(stat -c '%f %a %i %h %s' "$p")
        raw=$((0x$1))
        if [ $((raw & 0170000)) -eq $((0120000)) ]; then
            printf 'ORACLE M\t%s\tsymlink\t%s\t%s\t%s\t0\t%s\n' "$path" "$2" "$3" "$4" "$(readlink "$p")"
        elif [ -d "$p" ]; then
            printf 'ORACLE M\t%s\tdir\t%s\t%s\t%s\t0\t-\n' "$path" "$2" "$3" "$4"
        else
            sum="$(sha256sum "$p" | cut -d' ' -f1)"
            printf 'ORACLE M\t%s\tfile\t%s\t%s\t%s\t%s\t%s\n' "$path" "$2" "$3" "$4" "$5" "$sum"
        fi
    done >&3
    cd /
    if umount /mnt; then say "unmount: ok"; else say "unmount: failed"; fi
else
    say "mount: failed ($(head -c 200 /tmp/mount.err))"
fi
# A REUSED BUCKET (#94), on the second disk: a 16M file written, synced,
# removed, synced and given a few seconds for the module's background work
# to free its buckets, eight times over, so 128M pass through a 64M image
# and the later files can only land in buckets freed by the earlier ones.
# The last file stays.
mkdir -p /reuse
if [ -b /dev/vdb ] && mount -t bcachefs -o noatime /dev/vdb /reuse 2>/tmp/reuse.err; then
    for i in 1 2 3 4 5 6 7 8; do
        if head -c 16777216 /dev/zero | tr '\000' r >"/reuse/f$i" 2>/tmp/reuse.err; then
            sync
            [ "$i" -eq 8 ] || { rm "/reuse/f$i"; sync; sleep 3; }
        else
            say "reuse: write $i failed ($(head -c 200 /tmp/reuse.err))"
            break
        fi
    done
    if umount /reuse; then say "reuse: ok"; else say "reuse: unmount failed"; fi
else
    say "reuse: mount failed ($(head -c 200 /tmp/reuse.err))"
fi
# A SNAPSHOTTED ROOT (#138), on the third disk: a file written, the root
# subvolume snapshotted into /snap, then the file changed and another added,
# so the root and its snapshot each hold keys the other does not see.
mkdir -p /rootsnap
if [ -b /dev/vdc ] && mount -t bcachefs -o noatime /dev/vdc /rootsnap 2>/tmp/rootsnap.err; then
    echo "before the snapshot" >/rootsnap/kept.txt
    sync
    if bcachefs subvolume snapshot /rootsnap /rootsnap/snap 2>/tmp/rootsnap.err; then
        echo "after the snapshot" >/rootsnap/kept.txt
        echo "new" >/rootsnap/new.txt
        say "rootsnap: ok"
    else
        say "rootsnap: failed ($(head -c 200 /tmp/rootsnap.err))"
    fi
    umount /rootsnap || say "rootsnap: unmount failed"
else
    say "rootsnap: mount failed ($(head -c 200 /tmp/rootsnap.err))"
fi
# A GZIP FILESYSTEM FOR THIS CRATE TO WRITE INTO (#141), on the fourth
# disk: mounted once, a seed file written, and unmounted cleanly.
mkdir -p /written
if [ -b /dev/vdd ] && mount -t bcachefs -o noatime /dev/vdd /written 2>/tmp/written.err; then
    echo "seed" >/written/seed.txt
    # A directory with options set by the reference tool, and a file the
    # module wrote in it, which inherits them (#142): this crate's tools
    # write a file beside it, and the lister shows both inodes.
    mkdir /written/optdir
    for spec in compression=zstd data_checksum=xxhash; do
        if bcachefs set-file-option "--$spec" /written/optdir 2>/tmp/opt.err; then
            say "written-option.$spec: ok"
        else
            say "written-option.$spec: failed ($(head -c 200 /tmp/opt.err | tr '\n' ' '))"
        fi
    done
    yes "a line the module writes in a directory with options" | head -c 131072 >/written/optdir/kernel.txt
    if umount /written; then say "written-seed: ok"; else say "written-seed: unmount failed"; fi
else
    say "written-seed: mount failed ($(head -c 200 /tmp/written.err))"
fi
# PREALLOCATED SPACE (#158), on the fifth disk: a MiB preallocated with
# fallocate in a file the reference tool marked nocow and in an ordinary
# one, and 4 KiB written at 64 KiB in each. The rest of each MiB is space
# the file holds and never wrote, which reads as zeros.
mkdir -p /prealloc
if [ -b /dev/vde ] && mount -t bcachefs -o noatime /dev/vde /prealloc 2>/tmp/prealloc.err; then
    : >/prealloc/nocow
    : >/prealloc/cow
    if bcachefs set-file-option --nocow /prealloc/nocow 2>/tmp/prealloc.err; then
        say "prealloc-option.nocow: ok"
    else
        say "prealloc-option.nocow: failed ($(head -c 200 /tmp/prealloc.err | tr '\n' ' '))"
    fi
    for f in nocow cow; do
        if prealloc "/prealloc/$f" 2>/tmp/prealloc.err; then
            say "prealloc.$f: ok"
        else
            say "prealloc.$f: failed ($(head -c 200 /tmp/prealloc.err | tr '\n' ' '))"
        fi
    done
    if umount /prealloc; then say "prealloc: ok"; else say "prealloc: unmount failed"; fi
else
    say "prealloc: mount failed ($(head -c 200 /tmp/prealloc.err))"
fi
say "done: yes"
sync
poweroff -f
