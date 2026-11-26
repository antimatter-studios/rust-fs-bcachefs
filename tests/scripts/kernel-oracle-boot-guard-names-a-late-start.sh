#!/usr/bin/env bash
# The boot-bound guard says what happened when its stand-in QEMU never started
# (#595). On a loaded host the 1-second limit can pass before the stand-in has
# run a line: SIGTERM then ends it at once, and boot returns 124 in time with
# no startup marker. That run says nothing about a guest that ignores SIGTERM.
# The guard must still fail, and name that, not report only a missing marker.
# Here the stand-in is held back past the limit, so it happens every time.
#
#   bash tests/scripts/kernel-oracle-boot-guard-names-a-late-start.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

out="$(BOOT_GUARD_START_DELAY=5 bash "$REPO/tests/scripts/kernel-oracle-boot-is-bounded.sh" 2>&1)"
status=$?
[ "$status" -ne 0 ] || fail "the guard passed although its stand-in QEMU never started"
case "$out" in
    *"the stand-in QEMU did not start within the 1-second limit"*) ;;
    *) fail "the guard does not say the stand-in was stopped before it started: $out" ;;
esac
case "$out" in
    *"boot returned 124"*) ;;
    *) fail "this is not the observed outcome, a boot that returned 124: $out" ;;
esac

if [ "$fails" -gt 0 ]; then
    echo "kernel-oracle-boot-guard-names-a-late-start: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  the boot-bound guard names a stand-in QEMU that started too late"
