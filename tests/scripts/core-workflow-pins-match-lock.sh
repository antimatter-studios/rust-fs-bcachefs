#!/usr/bin/env bash
# A reusable workflow taken from rust-fs-core is pinned by commit SHA with its
# tag beside it (`@<sha> # vX.Y.Z`), and its `core-ref` input names the clone
# the workflow's scripts come from. All of them must name the rust-fs-core
# release that Cargo.lock and fuzz/Cargo.lock lock (#846): a workflow file from
# one core release running scripts from another is not what was tested.
# Mutated copies of the pins are judged too, so a check that stops looking
# fails here.
#
#   bash tests/scripts/core-workflow-pins-match-lock.sh
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 -I - "$repo" <<'PY'
import re
import sys
from pathlib import Path

import yaml

repo = Path(sys.argv[1])
CORE = "antimatter-studios/rust-fs-core/.github/workflows/"
PIN = re.compile(r"^uses:\s*" + re.escape(CORE) + r"(\S+?)@([0-9a-f]{40})\s+#\s*(v\S+)\s*$")
LATEST_KEEP_CHORE = re.compile(r"^uses:\s*" + re.escape(CORE) + r"keep-chore\.yml@latest\s*$")


def locked(text):
    m = re.search(r'name = "rust-fs-core"\nversion = "([^"]+)"', text)
    return m.group(1) if m else None


def calls(files):
    """(file, job, workflow, sha, tag, core-ref) for every call into core."""
    found, errors = [], []
    for name, text in sorted(files.items()):
        jobs = (yaml.safe_load(text) or {}).get("jobs", {})
        for line in text.splitlines():
            s = line.strip()
            if s.startswith("uses:") and CORE in s:
                # keep-chore.yml is the one core workflow allowed at @latest:
                # it runs no core scripts and installs chore through the
                # action every workflow already takes at @latest (#973).
                if LATEST_KEEP_CHORE.match(s):
                    continue
                if not PIN.match(s):
                    errors.append(f"{name}: `{s}` is not `@<40-hex sha> # vX.Y.Z`")
        for job, body in jobs.items():
            uses = body.get("uses", "")
            if CORE not in uses:
                continue
            line = next((l.strip() for l in text.splitlines() if l.strip().startswith("uses:") and uses in l), "")
            m = PIN.match(line)
            if m:
                found.append((name, job, m[1], m[2], m[3], (body.get("with") or {}).get("core-ref")))
    return found, errors


def judge(files, locks):
    errors = []
    versions = {n: locked(t) for n, t in locks.items()}
    for n, v in versions.items():
        if v is None:
            errors.append(f"{n}: locks no rust-fs-core")
    if len(set(versions.values())) != 1:
        errors.append(f"the lock files disagree on rust-fs-core: {versions}")
    want = "v" + (versions.get("Cargo.lock") or "?")
    found, bad = calls(files)
    errors += bad
    if not found:
        errors.append("no call into rust-fs-core's workflows was found")
    for name, job, wf, sha, tag, ref in found:
        if tag != want:
            errors.append(f"{name}:{job}: pinned at {tag}, the lock has {want}")
        if ref != tag:
            errors.append(f"{name}:{job}: core-ref is {ref!r}, not the pinned {tag}")
    return errors, found


files = {p.name: p.read_text() for p in sorted((repo / ".github/workflows").glob("*.y*ml"))}
locks = {n: (repo / n).read_text() for n in ("Cargo.lock", "fuzz/Cargo.lock")}
errors, found = judge(files, locks)
if errors:
    sys.exit("\n".join("FAIL  " + e for e in errors))
assert len(found) >= 2, found


def refused(wanted, files=files, locks=locks):
    got, _ = judge(files, locks)
    assert any(wanted in e for e in got), (wanted, got)


f0 = found[0]
text = files[f0[0]]
refused("pinned at v0.0.1", {**files, f0[0]: text.replace(f"# {f0[4]}", "# v0.0.1", 1)})
refused("core-ref is 'latest'", {**files, f0[0]: re.sub(r"core-ref: \S+", "core-ref: latest", text, count=1)})
refused("is not `@<40-hex sha>", {**files, f0[0]: text.replace(f0[3], f0[3][:12], 1)})
refused("the lock files disagree", files, {**locks, "fuzz/Cargo.lock": locks["fuzz/Cargo.lock"].replace(
    f'name = "rust-fs-core"\nversion = "{locked(locks["fuzz/Cargo.lock"])}"', 'name = "rust-fs-core"\nversion = "0.0.1"')})
keep = files["keep-chore.yml"]
assert f"{CORE}keep-chore.yml@latest" in keep
refused("is not `@<40-hex sha>", {**files, "keep-chore.yml": keep.replace(
    "keep-chore.yml@latest", "release-cli.yml@latest", 1)})
refused("is not `@<40-hex sha>", {**files, "keep-chore.yml": keep.replace(
    "keep-chore.yml@latest", "keep-chore.yml@v0.8.0", 1)})
print(f"core pins: {len(found)} workflow calls name {found[0][4]}, the locked release; 5 altered pins and 1 altered lock are refused; keep-chore.yml@latest is allowed")
PY
