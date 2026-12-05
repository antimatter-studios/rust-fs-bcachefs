#!/usr/bin/env bash
# The formatter must operate on virtio disks in the oracle guest, not on
# image files in the runner container: Ryzen runners have no loop devices.
set -eu
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$repo" <<'PY'
from pathlib import Path
import re
import sys

repo = Path(sys.argv[1])
host = (repo / 'scripts/kernel-oracle.sh').read_text()
guest = (repo / 'scripts/kernel-oracle-init.sh').read_text()
assert not re.search(r'bcachefs format[^\n]*/work/kernel', host), 'host container formats a kernel image'
for disk in ('vda', 'vdb', 'vdc', 'vdd', 'vde'):
    assert re.search(r'bcachefs format[^\n]*/dev/' + disk + r'\b', guest), f'{disk} is not formatted in the guest'
assert re.search(r'bcachefs format[^\n]*--compression=gzip[^\n]*/dev/vdd\b', guest), 'written image loses gzip format'
assert 'written-format:' in guest and 'written-format' in host, 'written format result is not recorded'
assert 'bcachefs fsck -n "$device"' in guest, 'checker does not run on guest devices'
assert 'bcachefs list -b "$tree" "$device"' in guest, 'lister does not run on guest devices'
assert not re.search(r'bcachefs\s+(?:fsck|list)\b', host), 'checker or lister runs on the host'
PY
echo 'PASS  kernel oracle formats its virtio disks inside the guest'
