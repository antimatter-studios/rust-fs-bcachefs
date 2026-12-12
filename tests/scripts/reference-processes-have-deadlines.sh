#!/usr/bin/env bash
# #702 RUN-01: every reference tool and mount helper a Rust test starts has a
# deadline. A test starts `bcachefs-ref`, `fusemount`, `mountpoint` or
# `fusermount3` only through `timeout` (reference_runs::deadline, write_oracle's
# deadline_command) or reference_runs::WRAPPER, never with a bare Command::new.
# Proven to refuse a planted bare launch of each.
set -uo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
check() {
    python3 - "$@" <<'PY'
import re, sys
from pathlib import Path
programs = ("bcachefs-ref", "bcachefs", "fusemount", "mountpoint", "fusermount3")
found = []
for name in sys.argv[1:]:
    text = Path(name).read_text()
    for n, line in enumerate(text.splitlines(), 1):
        for m in re.finditer(r'Command::new\(\s*"([^"]+)"\s*\)', line):
            if m.group(1) in programs:
                found.append(f"{name}:{n} starts {m.group(1)} without a deadline")
for f in found:
    print("FAIL  " + f)
sys.exit(1 if found else 0)
PY
}

mapfile -t sources < <(find "$repo/tests" -name '*.rs' -not -path '*/target/*' | sort)
status=0
if check "${sources[@]}"; then
    echo "ok every reference and mount-helper launch in ${#sources[@]} test files has a deadline"
else
    status=1
fi

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
for program in bcachefs-ref fusemount mountpoint fusermount3; do
    printf 'fn planted() {\n    let _ = std::process::Command::new("%s").status();\n}\n' "$program" >"$scratch/planted.rs"
    if check "$scratch/planted.rs" >/dev/null; then
        echo "FAIL  the check accepts a bare launch of $program"
        status=1
    else
        echo "ok the check refuses: a bare launch of $program"
    fi
done
exit "$status"
