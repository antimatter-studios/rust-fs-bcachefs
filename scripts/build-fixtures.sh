#!/usr/bin/env bash
# build-fixtures.sh -- build .vm-share/fixtures with the reference tools,
# inside the fs-linux-test-harness VM.
#
# This runs on the host. The fixture build is a harness session; its work is
# scripts/guest-build-fixtures.sh, run as root in the shared guest. CI stops
# that guest after the session, before the separate kernel oracle starts.
set -euo pipefail

# A failing command names itself, so a guest step that aborts (exit 134) says
# which host command saw it fail. Nothing here changes a command or its status.
report_failure() {
    local status=$?
    trap - ERR
    echo "build-fixtures: command failed with status $status: $BASH_COMMAND" >&2
    exit "$status"
}
trap report_failure ERR

export FLTH_ENGINE="${FLTH_ENGINE:-qemu}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
harness="$here/../fs-linux-test-harness"
[ -x "$harness/scripts/vm.sh" ] || {
    echo "build-fixtures: ../fs-linux-test-harness is not checked out -- run 'chore siblings'." >&2
    exit 1
}
# End this run before starting the separate kernel oracle, so CI can stop the
# fixture guest first. Other local sessions retain the harness's shared guest.
share="$("$harness/scripts/vm.sh" share)"
(
    # shellcheck source=/dev/null
    source "$harness/scripts/vm-session.sh"
    "$harness/scripts/vm.sh" run "bash /repo/scripts/guest-build-fixtures.sh"
)
if [ "${BCACHEFS_STOP_FIXTURE_GUEST:-0}" = 1 ]; then
    "$harness/scripts/vm.sh" down
fi
# This crate's tools, whose writes the module judges (#141). Without them
# the oracle records that, and tests/oracle_kernel.rs fails naming them.
bash "$here/scripts/cli-install.sh" ||
    printf 'build-fixtures: scripts/cli-install.sh (chore cli:install) failed with status %s; the module judges no write of ours\n' \
        "$?" >&2
# The reference kernel module, in a VM of its own on this host (#110).
bash "$here/scripts/kernel-oracle.sh" "$share/fixtures"
n="$(find "$share/fixtures" -name '*.img' | wc -l | tr -d ' ')"
[ "$n" -gt 0 ] || { echo "build-fixtures: the guest produced no images" >&2; exit 1; }
echo "build-fixtures: $n images in $share/fixtures"
