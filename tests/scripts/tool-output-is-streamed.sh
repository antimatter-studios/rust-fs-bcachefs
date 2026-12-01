#!/usr/bin/env bash
# A judge reads a tool's output as a stream, never whole (#759).
#
# The reference tools can print one line tens of millions of times before they
# exit: `fsck -n` printed 1.87 GB on one planted subvolume. A Python judge runs
# tools through scripts/bounded_output.py (bounded_run) or reads their lines as
# they come; a Rust test runs the reference through
# common::reference_runs::bounded_output, never Command::output, and never
# subprocess.run(capture_output=True), .communicate() or check_output on a
# tool's output. Small, fixed outputs (git, a version, a format with -q) are
# named below with why.
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$REPO" <<'PY'
import re
import sys
from pathlib import Path

repo = Path(sys.argv[1])
# path -> number of whole captures allowed, and why.
allowed = {
    "scripts/differential-fuzz.py": (1, "git rev-parse HEAD: one line"),
    "scripts/s1-overlap.py": (1, "git ls-files of this repository"),
    "scripts/third-party-notices.py": (2, "cargo metadata of this crate"),
    "tests/cli/recursive-oracle.py": (3, "this crate's own ls -R JSON of a planted tree, find of that tree, and the reference lister read line by line"),
    "tests/cli/stat-oracle.py": (2, "this crate's one-entry stat JSON"),
}
python_capture = re.compile(r"capture_output\s*=\s*True|\.communicate\(|check_output\(|stdout\s*=\s*subprocess\.PIPE")
bad = []
for path in sorted(list((repo / "scripts").rglob("*.py")) + list((repo / "tests").rglob("*.py"))):
    rel = path.relative_to(repo).as_posix()
    if rel in ("scripts/bounded_output.py", "tests/scripts/support/supervisor_guard.py",
               "tests/scripts/ci-verdict-black-box.py"):
        continue  # the bounded reader itself; guards that run this repo's own short scripts
    n = len(python_capture.findall(path.read_text(errors="replace")))
    limit = allowed.get(rel, (0, ""))[0]
    if n > limit:
        bad.append(f"{rel}: {n} whole capture(s) of a command's output, {limit} allowed")

# Rust: the reference tools through Command::output.
reference_output = re.compile(r'Command::new\("bcachefs-ref"\)(?:(?!;).)*?\.output\(\)', re.S)
for path in sorted((repo / "tests").rglob("*.rs")):
    for m in reference_output.finditer(path.read_text(errors="replace")):
        line = path.read_text(errors="replace").count("\n", 0, m.start()) + 1
        bad.append(f"{path.relative_to(repo)}:{line}: bcachefs-ref through Command::output")

for b in bad:
    print("FAIL  " + b, file=sys.stderr)
if bad:
    print("tool-output-is-streamed: use bounded_output (Python: scripts/bounded_output.py; "
          "Rust: common::reference_runs::bounded_output)", file=sys.stderr)
    sys.exit(1)
print("tool-output-is-streamed: all checks passed")
PY
