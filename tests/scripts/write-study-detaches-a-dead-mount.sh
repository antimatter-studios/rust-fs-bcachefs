#!/usr/bin/env bash
# The write study detaches the reference's mount once its daemon is killed.
#
# A FUSE mount outlives its killed daemon: the path still holds the mount, and
# every stat of it fails with ENOTCONN. `mountpoint` stats the path, so it
# answers "not a mount point" for exactly the mount that has to be detached,
# and the next step cannot mount over it. Only the kernel's mount table still
# shows it. CI run 51214071109 lost its fixtures that way.
#
# The real script runs over stand-ins that keep those rules, through its first
# two steps: the second can only mount if the first one's mount was detached.
# No VM, reference tool, mount privilege or fixture is used.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf -- "$sandbox"' EXIT
fails=0
ok() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1" >&2; fails=$((fails + 1)); }

mkdir "$sandbox/bin"
cat >"$sandbox/bin/stand-in" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
name="${0##*/}"
last="${!#}"
# The kernel's record of the one mount: the daemon's pid and the path.
table="$STUDY_CASE/mount-table"
pid='' at=''
[ ! -e "$table" ] || read -r pid at <"$table"
case "$name" in
bcachefs-ref)
    case "$1" in
    format)
        echo x >>"$STUDY_CASE/formats"
        # The third step is not needed: end the study there.
        [ "$(wc -l <"$STUDY_CASE/formats")" -lt 3 ] || exit 42
        ;;
    fusemount)
        if [ -n "$at" ]; then
            echo 'Error: Error mounting filesystem: Transport endpoint is not connected (os error 107)'
            exit 1
        fi
        echo "mounted" >>"$STUDY_CASE/events"
        printf '%s %s\n' "$$" "$BCACHEFS_REF_ROOT$last" >"$table.new"
        mv "$table.new" "$table"
        exec "$STUDY_REAL_SLEEP" 120
        ;;
    *) echo 'stand-in reference output' ;;
    esac
    ;;
mountpoint) # stats the path: a dead daemon's mount is no mount point to it
    [ "$at" = "$last" ] && kill -0 "$pid" 2>/dev/null
    ;;
findmnt) # reads the mount table: the mount is there until it is detached
    [ -z "${STUDY_TABLE_UNREAD:-}" ] && [ -n "$at" ] || exit 1
    for arg in "$@"; do [ "$arg" != "$at" ] || { echo 1000; exit 0; }; done
    exit 1
    ;;
fusermount3 | umount)
    [ -n "$at" ] && [ "$at" = "$last" ] || exit 1
    if kill -0 "$pid" 2>/dev/null; then
        echo 'the daemon still runs at the detach' >>"$STUDY_CASE/events"
        exit 1
    fi
    echo "detached" >>"$STUDY_CASE/events"
    # What was written lived in the mount, not in the directory under it.
    find "$at" -mindepth 1 -delete
    rm -f "$table"
    ;;
cp) cat "${@: -2:1}" >"$last" ;;
truncate) : >"$last" ;;
sleep) exec "$STUDY_REAL_SLEEP" 0.01 ;;
sync) ;;
esac
STUB
chmod +x "$sandbox/bin/stand-in"
for tool in bcachefs-ref mountpoint findmnt fusermount3 umount cp truncate sleep sync; do
    ln -s stand-in "$sandbox/bin/$tool"
done
echo 'step() { :; }' >"$sandbox/watchdog.sh"
real_sleep="$(command -v sleep)"

study() { # CASE [NAME=VALUE...]: runs the study, prints its exit status
    local case="$sandbox/$1" status=0
    shift
    mkdir -p "$case/ref" "$case/out"
    # The host's own setsid wins; support/ is for a host with none.
    env "$@" PATH="$sandbox/bin:$PATH:$repo/tests/scripts/support" \
        BCACHEFS_REF_ROOT="$case/ref" BCACHEFS_STUDY_OUT="$case/out" \
        BCACHEFS_STUDY_WATCHDOG="$sandbox/watchdog.sh" WATCHDOG_PID=not-owned \
        STUDY_CASE="$case" STUDY_REAL_SLEEP="$real_sleep" \
        bash "$repo/scripts/guest-write-study.sh" >"$case/log" 2>&1 || status=$?
    echo "$status"
}

study study >"$sandbox/study.status" &
# The control hides the mount table, so the dead mount cannot be found.
study control STUDY_TABLE_UNREAD=1 >"$sandbox/control.status" &
wait

status="$(cat "$sandbox/study.status")"
if [ "$status" = 42 ]; then
    ok 'the second step mounts after the first daemon was killed'
else
    fail "the second step did not mount over the first one's dead mount (status $status):"
    tail -n 5 "$sandbox/study/log" >&2
fi
events="$(tr '\n' ' ' <"$sandbox/study/events")"
if [ "$events" = 'mounted detached mounted detached ' ]; then
    ok 'each mount is detached once, after its daemon ended'
else
    fail "each mount should be detached once, after its daemon ended; saw: $events"
fi
if [ ! -e "$sandbox/study/mount-table" ]; then
    ok 'no mount is left behind'
else
    fail 'a dead mount is left behind'
fi
status="$(cat "$sandbox/control.status")"
if [ "$status" = 1 ] && grep -q 'did not mount .*/base-bs4k.img' "$sandbox/control/log"; then
    ok 'control: a dead mount left attached fails the second step'
else
    fail "control: a dead mount left attached was not noticed (status $status)"
fi

[ "$fails" -gt 0 ] || echo "write-study-detaches-a-dead-mount: all checks passed"
exit $((fails > 0))
