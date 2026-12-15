#!/usr/bin/env bash
# Guest CI uses the harness's QEMU engine (#864).
set -uo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.." || exit 1

status=0
git grep -ni vagrant -- .github chores.yml scripts fs-linux-test-harness.toml || status=$?
case "$status" in
    0) echo "FAIL  guest CI still references Vagrant" >&2; exit 1 ;;
    1) echo "PASS  guest CI has no Vagrant references" ;;
    *) exit "$status" ;;
esac
