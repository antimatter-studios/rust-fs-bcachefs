#!/usr/bin/env bash
# build-fixtures.sh -- build .vm-share/fixtures with the reference tools,
# inside the fs-linux-test-harness VM.
#
# This runs the fixture work in a harness session, then stops the shared guest
# before starting the separate kernel oracle guest. The reference tools live
# in the guest (scripts/vm-setup.sh).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
harness="$here/../fs-linux-test-harness"
[ -x "$harness/scripts/vm.sh" ] || {
    echo "build-fixtures: ../fs-linux-test-harness is not checked out -- run 'chore siblings'." >&2
    exit 1
}
(
    # shellcheck source=/dev/null
    source "$harness/scripts/vm-session.sh"
    "$harness/scripts/vm.sh" run "bash /repo/scripts/guest-build-fixtures.sh"
)
share="$("$harness/scripts/vm.sh" share)"
"$harness/scripts/vm.sh" down
vm_status="$("$harness/scripts/vm.sh" status 2>&1)" || true
case "$vm_status" in
    *"the shared guest is not running (stopped)"* | *"the shared guest is not running (absent)"*) ;;
    *) echo "build-fixtures: shared guest is not confirmed stopped; refusing a second guest: $vm_status" >&2; exit 1 ;;
esac
# This crate's tools, whose writes the module judges (#141). Without them
# the oracle records that, and tests/oracle_kernel.rs fails naming them.
bash "$here/scripts/cli-install.sh" ||
    echo "build-fixtures: chore cli:install failed; the module judges no write of ours" >&2
# The reference kernel module, in a VM of its own on this host (#110).
bash "$here/scripts/kernel-oracle.sh" "$share/fixtures"
n="$(find "$share/fixtures" -name '*.img' | wc -l | tr -d ' ')"
[ "$n" -gt 0 ] || { echo "build-fixtures: the guest produced no images" >&2; exit 1; }
echo "build-fixtures: $n images in $share/fixtures"
