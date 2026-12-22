#!/usr/bin/env bash
# A fixture step the watchdog stops reads like a hung reference mount, and on a
# runner whose host's disk had stalled it was not one (#923). The log therefore
# carries the I/O pressure of both sides: the guest's, printed by the watchdog
# (scripts/guest-watchdog.sh), and the runner's, printed at the end of the job
# (scripts/job-memory.sh report). A figure that cannot be read is reported as
# unreadable: a missing line would read like a disk with nothing to say. None
# of it changes a verdict.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
ok() { [ -z "${VERBOSE:-}" ] || echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }
has() { # TEXT LINE WHAT: LINE is a whole line of TEXT
    if grep -Fxq -- "$2" <<<"$1"; then ok "$3"; else fail "$3: no line '$2' in: $1"; fi
}

mkdir -p "$repo/tmp"
sandbox="$(mktemp -d "$repo/tmp/io-pressure.XXXXXX")"
trap 'rm -rf "$sandbox"' EXIT

# Different figures on each side, so one cannot be printed for the other.
guest_some='some avg10=11.10 avg60=12.20 avg300=13.30 total=1400'
guest_full='full avg10=21.10 avg60=22.20 avg300=23.30 total=2400'
runner_some='some avg10=81.10 avg60=82.20 avg300=83.30 total=8400'
runner_full='full avg10=91.10 avg60=92.20 avg300=93.30 total=9400'
printf '%s\n' "$guest_some" "$guest_full" >"$sandbox/guest-io"
printf '%s\n' "$runner_some" "$runner_full" >"$sandbox/runner-io"
# A path that exists and passes `test -r`, and still cannot be read.
mkdir "$sandbox/refuses"

# -e, as the fixture build has it: the watchdog inherits it, and a figure it
# cannot read must not end it before it has stopped the build.
cat >"$sandbox/build.sh" <<'BUILD'
set -euo pipefail
source "$1"
step hangs 1
sleep 20 &
wait
echo "reached the end" >"$2/end"
BUILD
# The guest's watchdog is root and may read the kernel log; this test may not.
mkdir "$sandbox/bin"
printf '#!/bin/sh\necho "a kernel log line"\n' >"$sandbox/bin/dmesg"
chmod +x "$sandbox/bin/dmesg"

stop_a_step() { # CASE IO_PRESSURE_FILE: leaves CASE/status and CASE/err
    local dir="$sandbox/$1"
    mkdir "$dir"
    timeout -s KILL 15 env PATH="$sandbox/bin:$PATH" FLTH_RUN_ROOT=/run/abc \
        GUEST_WATCHDOG_STEP="$dir/step" GUEST_WATCHDOG_POLL=1 \
        GUEST_WATCHDOG_SYSRQ="$dir/sysrq" GUEST_WATCHDOG_SYSRQ_ENABLE="$dir/sysrq-enable" \
        GUEST_WATCHDOG_IO_PRESSURE="$2" \
        bash "$sandbox/build.sh" "$repo/scripts/guest-watchdog.sh" "$dir" >/dev/null 2>"$dir/err"
    echo $? >"$dir/status"
}
stopped() { # CASE: the verdict, and ERR
    local dir="$sandbox/$1" status
    status="$(cat "$dir/status")"
    ERR="$(cat "$dir/err")"
    # 143 is the watchdog's TERM; 137 would be the 15 s limit above.
    if [ "$status" -eq 143 ] && [ ! -e "$dir/end" ] && [[ "$ERR" == *"step 'hangs' outlived its time"* ]]; then
        ok "$1: the stuck step is still stopped and named"
    else
        fail "$1: the stuck step is still stopped and named (status $status): $ERR"
    fi
}

# Together: each waits for its own watchdog and shares nothing with the others.
# The shell's own notice of a job a signal ended is not this test's output.
stop_a_step readable "$sandbox/guest-io" 2>/dev/null &
stop_a_step no-file "$sandbox/absent" 2>/dev/null &
stop_a_step no-read "$sandbox/refuses" 2>/dev/null &
wait
stopped readable
has "$ERR" "fixtures: guest I/O pressure: $guest_some" "a stopped step prints the guest's 'some' pressure"
has "$ERR" "fixtures: guest I/O pressure: $guest_full" "a stopped step prints the guest's 'full' pressure"
stopped no-file
has "$ERR" "fixtures: guest I/O pressure: unreadable ($sandbox/absent)" "guest pressure with no file is said to be unreadable"
stopped no-read
has "$ERR" "fixtures: guest I/O pressure: unreadable ($sandbox/refuses)" "guest pressure that refuses the read is said to be unreadable"

# The runner's side. With and without the job's memory figures: the pressure
# does not depend on them, and neither changes what `report` returns.
mkdir "$sandbox/cgroup"
printf 'anon 0\nfile 0\nkernel 0\nshmem 0\n' >"$sandbox/cgroup/memory.stat"
printf 'max 0\noom 0\noom_kill 0\n' >"$sandbox/cgroup/memory.events"
echo max >"$sandbox/cgroup/memory.max"
echo "0 0 0 0" >"$sandbox/state"
report() { # CGROUP IO_PRESSURE_FILE: leaves STATUS and OUT
    OUT="$(env -u GITHUB_STEP_SUMMARY JOB_MEMORY_STATE="$sandbox/state" JOB_MEMORY_CGROUP="$1" \
        JOB_MEMORY_IO_PRESSURE="$2" bash "$repo/scripts/job-memory.sh" report 2>&1)"
    STATUS=$?
    if [ "$STATUS" -eq 0 ]; then ok "the report's verdict is unchanged"; else fail "the report returned $STATUS: $OUT"; fi
}
for cgroup in "$sandbox/cgroup" "$sandbox/no-cgroup"; do
    report "$cgroup" "$sandbox/runner-io"
    has "$OUT" "io: runner I/O pressure: $runner_some" "the job's report prints the runner's 'some' pressure"
    has "$OUT" "io: runner I/O pressure: $runner_full" "the job's report prints the runner's 'full' pressure"
    for path in "$sandbox/absent" "$sandbox/refuses"; do
        report "$cgroup" "$path"
        has "$OUT" "io: runner I/O pressure: unreadable ($path)" "runner pressure that cannot be read is said to be unreadable"
    done
done

if [ "$fails" -gt 0 ]; then
    echo "fixture-stop-prints-io-pressure.sh: $fails check(s) failed" >&2
    exit 1
fi
echo "fixture-stop-prints-io-pressure.sh: all checks passed"
