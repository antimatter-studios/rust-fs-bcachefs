#!/usr/bin/env bash
# #702 RUN-06: a failed cleanup of a reference mount is a failed test, never a
# pass. check_oracle's write-through-the-mount helper must not throw away the
# daemon's exit (a daemon that reached its deadline or was killed) after a clean
# unmount, nor the removal of the mount directory it created. Proven to refuse
# the ignored forms.
set -uo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
check() {
    python3 - "$@" <<'PY'
import re, sys
from pathlib import Path
found = []
for name in sys.argv[1:]:
    for n, line in enumerate(Path(name).read_text().splitlines(), 1):
        s = line.strip()
        if re.search(r'let _ = .*\.daemon\.take\(\)\.unwrap\(\)\.wait\(\)', s):
            found.append(f"{name}:{n} ignores the reference daemon's exit")
        if re.search(r'let _ = std::fs::remove_dir\(self\.mount\)', s):
            found.append(f"{name}:{n} ignores a failed mount directory removal")
for f in found:
    print("FAIL  " + f)
sys.exit(1 if found else 0)
PY
}

status=0
if check "$repo/tests/check_oracle.rs"; then
    echo "ok check_oracle.rs keeps the daemon's exit and the directory removal"
else
    status=1
fi
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
printf 'fn f() {\n    let _ = cleanup.daemon.take().unwrap().wait();\n}\n' >"$scratch/a.rs"
printf 'fn f() {\n    let _ = std::fs::remove_dir(self.mount);\n}\n' >"$scratch/b.rs"
for p in a b; do
    if check "$scratch/$p.rs" >/dev/null; then
        echo "FAIL  the check accepts the ignored form in $p.rs"; status=1
    else
        echo "ok the check refuses the ignored form in $p.rs"
    fi
done
exit "$status"
