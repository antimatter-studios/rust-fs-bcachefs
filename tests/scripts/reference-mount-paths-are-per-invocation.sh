#!/usr/bin/env bash
#
# reference-mount-paths-are-per-invocation.sh -- A REFERENCE FUSE MOUNT PATH IS NEVER SHARED (#702 RUN-02).
#
# tests/check_oracle.rs mounts an image through the reference in the shared guest. The
# mount point must carry the owning scratch directory's name (process id + counter), be
# created with create_dir (so a leftover path fails loudly), and a drop guard must
# lazily unmount, kill the daemon and remove the directory on every failure path.
# tests/write_oracle.rs mounts only through with_reference_mount_using.
#
#   bash tests/scripts/reference-mount-paths-are-per-invocation.sh
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
f="$REPO/tests/check_oracle.rs"
fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

grep -qE 'format!\("/mnt/check-oracle-\{name\}"\)' "$f" \
    && fail "mount path is derived from the image name alone" || ok "mount path is not name-only"
grep -qE 'check-oracle-\{owner\}-\{name\}' "$f" && ok "mount path carries the owner" || fail "mount path lacks the owner"
grep -q 'create_dir_all(&mount)' "$f" \
    && fail "mount dir is create_dir_all (a leftover is accepted)" || ok "mount dir is create_dir"
grep -q 'impl Drop for Cleanup' "$f" && grep -q '"-uz"' "$f" && grep -q 'daemon.kill()' "$f" \
    && ok "failure paths unmount and kill the daemon" || fail "no drop guard for the mount and daemon"

# tests/write_oracle.rs: every reference mount goes through the per-invocation helper,
# which names the path with the process id and a counter and cleans it up on every
# path; nothing mounts at a fixed point under the reference root.
w="$REPO/tests/write_oracle.rs"
grep -nE '"/mnt/[a-z-]+"|\{REF_ROOT\}\{MNT\}|const MNT\b' "$w" \
    && fail "write_oracle mounts at a fixed path" || ok "write_oracle has no fixed mount path"
fusemounts=$(grep -c '"fusemount"' "$w")
[ "$fusemounts" -eq 1 ] && grep -q 'fn with_reference_mount_using' "$w" \
    && ok "write_oracle's one fusemount is the per-invocation helper's" \
    || fail "write_oracle starts a reference mount outside with_reference_mount_using ($fusemounts)"

[ "$fails" -eq 0 ] || { echo "$fails failed" >&2; exit 1; }
echo "all ok"
