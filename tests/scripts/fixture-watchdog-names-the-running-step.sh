#!/usr/bin/env bash
# The fixture watchdog reports the step that is running (#928). Five steps of
# scripts/guest-build-fixtures.sh share the deadline of the step before them.
# They printed their name and did not tell the watchdog, so a build stopped in
# `poison` was reported as `aged`, which had finished four minutes earlier.
#
# The announcements are the scripts' own lines, run over the real
# scripts/guest-watchdog.sh with a stand-in clock. No VM and no reference tool.
#   - a build stopped in each of the five is reported by that step's name, at
#     the deadline of the step before it: not a second earlier, and not later
#   - every line that prints a step's name tells the watchdog that name
#   - only those five leave the deadline alone; every other step sets its own
#
#   bash tests/scripts/fixture-watchdog-names-the-running-step.sh
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

sandbox="$(mktemp -d "${TMPDIR:-/tmp}/watchdog-names.XXXXXX")"
build_pid=''
trap '[ -z "$build_pid" ] || kill -KILL "$build_pid" 2>/dev/null; rm -rf "$sandbox"' EXIT
mkdir "$sandbox/bin"
real_date="$(command -v date)"

# The clock, which moves only when it is told to and records each reading.
cat >"$sandbox/bin/date" <<STUB
#!/usr/bin/env bash
[ "\$*" = +%s ] || exec "$real_date" "\$@"
now="\$(cat "$sandbox/clock")"
echo "\$now" >>"$sandbox/readings"
echo "\$now"
STUB
printf '#!/usr/bin/env bash\necho "stand-in kernel log"\n' >"$sandbox/bin/dmesg"
chmod +x "$sandbox/bin/date" "$sandbox/bin/dmesg"
clock() { echo "$1" >"$sandbox/clock.new" && mv "$sandbox/clock.new" "$sandbox/clock"; }

export GUEST_WATCHDOG_STEP="$sandbox/step" GUEST_WATCHDOG_POLL=0.1
export GUEST_WATCHDOG_SYSRQ="$sandbox/sysrq-trigger" GUEST_WATCHDOG_SYSRQ_ENABLE="$sandbox/sysrq"
unset FLTH_RUN_ROOT WATCHDOG_PID

# Every line of a script that announces a step, whichever way it does it.
announcements() { grep -E "^[[:space:]]*step[[:space:]]|(echo|printf)[^#]*[\"']== " "$1"; }

# The one announcement of the step called NAME.
line_of() { # NAME
    local found
    found="$(announcements "$repo/scripts/guest-build-fixtures.sh" | grep -E "[\" ]$1( \(|\")")"
    [ "$(printf '%s\n' "$found" | grep -c .)" = 1 ] || return 1
    printf '%s\n' "$found"
}

# One announcement, 10 seconds into another step. Prints the name the line
# printed, the watchdog's name, and whether the deadline moved.
cat >"$sandbox/probe.sh" <<'PROBE'
set -euo pipefail
source "$1"
name=stand-in opts=options
step before >/dev/null
read -r due_before _ <"$WATCHDOG_STEP"
echo 1010 >"$2/clock"
eval "$3" >"$2/printed"
read -r due told <"$WATCHDOG_STEP"
printed="$(cat "$2/printed")"
if [ "$due" = "$due_before" ]; then deadline=shared; else deadline=own; fi
printf '%s\n' "${printed#== }" "$told" "$deadline"
PROBE

shared='crc128
crc128-overwrite
poison
probe: erasure coding on three devices
casefold'
for script in guest-build-fixtures.sh guest-write-study.sh; do
    seen=0
    while IFS= read -r line; do
        seen=$((seen + 1))
        clock 1000
        # An inherited watchdog: none is started for a probe.
        if ! probed="$(PATH="$sandbox/bin:$PATH" WATCHDOG_PID=inherited \
            bash "$sandbox/probe.sh" "$repo/scripts/guest-watchdog.sh" "$sandbox" "$line" 2>&1)"; then
            fail "$script: this announcement could not be run: $line: $probed"
            continue
        fi
        { IFS= read -r printed; IFS= read -r told; IFS= read -r deadline; } <<<"$probed"
        [ "$told" = "$printed" ] ||
            fail "$script: step '$printed' prints its name without telling the watchdog, which would report '$told'"
        expected=own
        ! grep -Fxq -- "${printed%% (*}" <<<"$shared" || expected=shared
        [ "$deadline" = "$expected" ] ||
            fail "$script: step '$printed' has the wrong deadline: $deadline, expected $expected"
    done < <(announcements "$repo/scripts/$script")
    [ "$seen" -gt 0 ] || fail "$script: no step announcement was found"
done

# A build that announces its steps at the times given and then hangs.
cat >"$sandbox/build.sh" <<'BUILD'
set -uo pipefail
source "$1"
sandbox="$2"
while IFS= read -r now && IFS= read -r line; do
    echo "$now" >"$sandbox/clock.new" && mv "$sandbox/clock.new" "$sandbox/clock"
    eval "$line"
done <"$sandbox/steps"
: >"$sandbox/hanging"
# In place of this shell, so ending the build leaves no sleep behind.
exec sleep 120
BUILD

# within CONDITION...: it holds within 30 seconds.
within() {
    local n=0
    until "$@"; do
        n=$((n + 1))
        [ "$n" -lt 300 ] || return 1
        sleep 0.1
    done
}
read_twice_at() { [ "$(grep -cx "$1" "$sandbox/readings")" -ge 2 ]; }

# stopped_in NAME...: the first step sets the deadline, 300 seconds from 1000;
# the others follow it 50 seconds apart, and the build hangs in the last one.
stopped_in() {
    local now=1000 name line last=''
    rm -f "$sandbox"/sysrq* "$sandbox/hanging" "$sandbox/step"
    : >"$sandbox/readings"
    : >"$sandbox/steps"
    for name in "$@"; do
        line="$(line_of "$name")" || { fail "$name: its one announcement was not found"; return; }
        printf '%s\n' "$now" "$line" >>"$sandbox/steps"
        now=$((now + 50))
        last="$name"
    done
    clock 1000
    PATH="$sandbox/bin:$PATH" bash "$sandbox/build.sh" "$repo/scripts/guest-watchdog.sh" "$sandbox" \
        >"$sandbox/out" 2>"$sandbox/err" &
    build_pid=$!
    if ! within test -e "$sandbox/hanging"; then
        fail "$last: the stand-in build never reached it: $(cat "$sandbox/err")"
    else
        clock 1299
        # Two readings, so one whole look at the deadline was made at 1299.
        within read_twice_at 1299 || fail "$last: the watchdog stopped looking before the deadline"
        [ ! -e "$sandbox/sysrq-trigger" ] || fail "$last: stopped before the deadline of '$1'"
        clock 1300
        if ! within test -s "$sandbox/sysrq-trigger"; then
            fail "$last: not stopped at the deadline of '$1': the shared deadline was set again"
        elif ! grep -Eq "step '$last( \(.*)?' outlived" "$sandbox/err"; then
            fail "a build stopped during '$last' is reported as another step: $(grep outlived "$sandbox/err")"
        fi
    fi
    # The watchdog ends itself once it has stopped the guest; else it is ended here.
    [ -s "$sandbox/sysrq-trigger" ] || pkill -KILL -P "$build_pid" 2>/dev/null
    kill -KILL "$build_pid" 2>/dev/null
    { wait "$build_pid"; } 2>/dev/null
    build_pid=''
}
stopped_in aged crc128
stopped_in aged crc128 crc128-overwrite
stopped_in aged crc128 crc128-overwrite poison
stopped_in reconcile 'probe: erasure coding on three devices'
stopped_in multi casefold

if [ "$fails" -gt 0 ]; then
    echo "fixture-watchdog-names-the-running-step: $fails check(s) failed" >&2
    exit 1
fi
echo "fixture-watchdog-names-the-running-step: all checks passed"
