#!/usr/bin/env bash
# A guard that has the line it looks for must say so, however much follows it
# (#605). Under pipefail, `printf "$out" | grep -q PATTERN` fails when grep
# finds the line and exits before printf has written the rest: printf dies of
# SIGPIPE and the match reads as a miss. On a loaded host that happens with a
# few lines of output; here a stand-in checker prints more than any pipe
# holds, so it happens every time.
#
#   bash tests/scripts/guard-matches-survive-long-output.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

work="$(mktemp -d "${TMPDIR:-/tmp}/guard-long-output.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# The stand-in reports the copy while copied.rs is there, then 1 MiB more.
cat >"$work/overlap.py" <<'PY'
import sys
from pathlib import Path

if sys.argv[1] == "check":
    root = Path(sys.argv[sys.argv.index("--root") + 1])
    if (root / "copied.rs").exists():
        print("s1-overlap: copied.rs:1-2: 8 words S1 has verbatim")
        sys.stdout.write("padding\n" * 131072)
        sys.exit(1)
PY

# The output is long on purpose, so only the guard's own verdict lines are kept.
S1_OVERLAP_SCRIPT="$work/overlap.py" bash "$REPO/tests/scripts/s1-overlap-detects-copies.sh" \
    >"$work/log" 2>&1
status=$?
if [ "$status" -ne 0 ]; then
    echo "FAIL  s1-overlap-detects-copies exited $status on a checker that caught the copy:" >&2
    grep -E '^(FAIL|PASS)  ' "$work/log" | cut -c1-120 >&2
    exit 1
fi
echo "PASS  a guard's match survives output longer than a pipe holds"
