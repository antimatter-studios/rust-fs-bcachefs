#!/usr/bin/env bash
# A format command that fails in the write study is named in the log, with its
# status and what it printed (#943).
#
# A fresh fixture build stopped at `write-study: base-small-nodes` and said no
# more: the formatter's message had gone to a file in the guest's share, which
# goes with the runner. This runs the real script with stand-ins for its tools,
# once to count its format commands, then once for each with that one refused.
# No VM, no reference tool.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo/scripts/guest-write-study.sh"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
fails=0
fail() { echo "FAIL  $*"; fails=$((fails + 1)); }

REAL_CP="$(command -v cp)"
REAL_SLEEP="$(command -v sleep)"
export REAL_CP REAL_SLEEP
tools="$sandbox/bin"
mkdir "$tools"
stand_in() { { echo '#!/bin/sh'; cat; } >"$tools/$1"; chmod 0755 "$tools/$1"; }
# An image's files are kept beside it, in IMAGE.tree, while it is not mounted.
stand_in bcachefs-ref <<'SH'
for last; do before="${image:-}"; image="$last"; done
case "$1" in
    format)
        echo "$*" >>"$CASE/formats"
        if [ "$(wc -l <"$CASE/formats")" -eq "$REFUSE" ]; then
            echo "stand-in formatter: refused on stdout"
            echo "stand-in formatter: refused on stderr" >&2
            exit 31
        fi
        mkdir "$BCACHEFS_REF_ROOT$image.tree" ;;
    fusemount)
        "$REAL_CP" -R "$BCACHEFS_REF_ROOT$before.tree/." "$BCACHEFS_REF_ROOT$image"
        echo "$BCACHEFS_REF_ROOT$before.tree" >"$CASE/mounted"
        exec "$REAL_SLEEP" 600 ;;
esac
SH
stand_in mountpoint <<'SH'
[ -e "$CASE/mounted" ]
SH
stand_in fusermount3 <<'SH'
for mnt; do :; done
tree="$(cat "$CASE/mounted")"
rm -rf "$tree"
"$REAL_CP" -R "$mnt" "$tree"
rm -rf "$mnt"
mkdir "$mnt"
rm "$CASE/mounted"
SH
stand_in cp <<'SH'
"$REAL_CP" "$2" "$3"
if [ -d "$2.tree" ]; then "$REAL_CP" -R "$2.tree" "$3.tree"; fi
SH
stand_in truncate <<'SH'
for file; do :; done
: >"$file"
SH
# One pass of each long loop is enough here; the wait for a mount keeps its own.
stand_in seq <<'SH'
if [ "$*" = '1 60' ]; then i=0; while [ $i -lt 60 ]; do echo $i; i=$((i + 1)); done; else echo "$1"; fi
SH
stand_in sleep <<'SH'
exec "$REAL_SLEEP" 0.05
SH
for name in sync python3 stat; do stand_in "$name" </dev/null; done
# shellcheck disable=SC2016 # expanded by the script that sources it
echo 'step() { echo "== $1"; }' >"$sandbox/watchdog.sh"

run_study() { # CASE REFUSED-FORMAT
    local case="$sandbox/$1" status=0
    mkdir -p "$case/root"
    # The host's own setsid wins; support holds one for a host with none.
    CASE="$case" REFUSE="$2" WATCHDOG_PID=not-owned \
        BCACHEFS_REF_ROOT="$case/root" BCACHEFS_STUDY_OUT="$case/out" \
        BCACHEFS_STUDY_WATCHDOG="$sandbox/watchdog.sh" \
        PATH="$tools:$PATH:$repo/tests/scripts/support" \
        bash "$script" >"$case/log" 2>&1 </dev/null || status=$?
    echo "$status" >"$case/status"
}

run_study none 0
if [ "$(cat "$sandbox/none/status")" != 0 ]; then
    fail "the write study does not finish with every format accepted:"
    tail -n 5 "$sandbox/none/log"
    exit 1
fi
count="$(wc -l <"$sandbox/none/formats" | tr -d ' ')"
sites="$(grep -v '^ *#' "$script" | grep -c 'bcachefs-ref format ')"
if [ "$sites" -lt 1 ] || [ "$count" -lt "$sites" ]; then
    fail "the study holds $sites format commands and only $count ran"
fi

# Four at a time: each run is a few hundred short processes.
for n in $(seq 1 "$count"); do
    run_study "$n" "$n" &
    [ $((n % 4)) != 0 ] || wait
done
wait

for n in $(seq 1 "$count"); do
    case="$sandbox/$n"
    command="bcachefs-ref $(tail -n 1 "$case/formats")"
    # The scratch directory's name differs from run to run.
    shown="$(printf '%s\n' "$command" | sed 's| /var/tmp/write-study\.[^/]*/| |')"
    [ "$(cat "$case/status")" = 31 ] ||
        fail "$shown: the study exited $(cat "$case/status"), not the formatter's 31"
    [ "$(wc -l <"$case/formats" | tr -d ' ')" = "$n" ] ||
        fail "$shown: the study went on to another format"
    missing=
    grep -F -- "$command" "$case/log" | grep -q 'status 31' || missing=' its command and status;'
    for stream in stdout stderr; do
        grep -qF "stand-in formatter: refused on $stream" "$case/log" ||
            missing="$missing its $stream;"
    done
    [ -z "$missing" ] || fail "$shown: refused, and the log does not show${missing%;}"
done

[ "$fails" = 0 ] && echo "PASS  each of the write study's $count format commands is reported when it fails"
exit $((fails > 0))
