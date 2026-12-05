#!/usr/bin/env bash
# The guest job must list every test even after a tier failure and retain it.
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
python3 - "$repo/.github/workflows/ci.yml" <<'PY'
import sys
import yaml

with open(sys.argv[1], encoding="utf-8") as source:
    workflow = yaml.safe_load(source)
steps = workflow["jobs"]["suite-in-vm"]["steps"]
listing = next((step for step in steps if step.get("name") == "List every guest test's outcome"), None)
assert listing is not None, "guest job must list test outcomes"
assert "!cancelled()" in listing.get("if", ""), "list outcomes after a failed tier"
assert 'scripts/test-outcomes.py list "tmp/logs/vm.log" "tmp/logs/vm-outcomes.tsv"' in listing.get("run", "")
artifact = next(step for step in steps if step.get("name") == "Keep the tier logs")
assert "tmp/logs/*-outcomes.tsv" in artifact["with"]["path"], "retain outcome lists"
PY
