#!/usr/bin/env bash
# The kept release's assets survive GitHub's release storage being down (#908).
#
# Every release asset is served by one host, which answered HTTP 504 for
# minutes on 2026-11-09. So an asset that passed its checksum is carried in
# actions/cache, and stands in for the download once it passes it again.
#
# This runs the fetch steps of differential.yml and key-fields-focused.yml as
# written, in a stand-in workspace. `gh` is a stub that serves the assets or
# answers 504. The cache is the job's own cache steps: the paths they name are
# carried from one run's workspace to the next, and nothing else is.
#
# A cache saved by a pull request is readable from that pull request alone, so
# each cache must also be saved, under the same path and key, by a scheduled
# job, which runs on main.
#
#   bash tests/scripts/release-assets-are-kept-for-an-outage.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

python3 - <<'PY'
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

import yaml

REPO = Path.cwd()
WORKFLOWS = ("differential.yml", "key-fields-focused.yml")
JOBS = {
    ("differential.yml", "default74-read-controls"): {"default206-reference.zip"},
    ("differential.yml", "pinned-default74"): {"fixtures.tar.gz"},
    ("differential.yml", "differential"): {"fixtures.tar.gz"},
    ("key-fields-focused.yml", "key-fields-focused"): {"fixtures.tar.gz", "default206-reference.zip"},
}
FETCHES = ("gh release download", "kept-fixtures.sh fetch", "fetch-nightly-fixtures.sh")
docs = {name: yaml.safe_load((REPO / ".github/workflows" / name).read_text()) for name in WORKFLOWS}
problems = []


def sha(data):
    return hashlib.sha256(data).hexdigest()


packed = io.BytesIO()
with tarfile.open(fileobj=packed, mode="w:gz") as tar:
    member = tarfile.TarInfo("fixtures/default.img")
    member.size = 7
    tar.addfile(member, io.BytesIO(b"fixture"))
zipped = io.BytesIO()
with zipfile.ZipFile(zipped, "w") as archive:
    archive.writestr("read-proof.json", "{}")
RELEASED = {"fixtures.tar.gz": packed.getvalue(), "default206-reference.zip": zipped.getvalue()}
# The stand-ins have their own checksums, so the pinned ones are swapped for them.
PINNED = {
    "6edbb7c0675ce7735a49ec173c0d371d707847a4885946d2010c1ebad51f36d7": sha(RELEASED["fixtures.tar.gz"]),
    "33232537b5b1862123aca61ce9a75d34c4fdaa588d1f9a969338932cef5a43b6": sha(RELEASED["default206-reference.zip"]),
}

GH = """#!/usr/bin/env bash
[ "$1 $2 $3" = "release download differential-fixtures-1" ] ||
    { echo "gh stub: unexpected: $*" >&2; exit 2; }
while [ $# -gt 0 ]; do
    case "$1" in
        --pattern) asset="$2"; shift ;;
        --dir) dir="$2"; shift ;;
    esac
    shift
done
if [ "$HOST" = down ]; then
    echo "gh: HTTP 504: Gateway Timeout" >&2
    exit 1
fi
mkdir -p "$dir"
cp "$SERVED/$asset" "$dir/$asset"
"""


def swap(text):
    for pinned, stand_in in PINNED.items():
        text = text.replace(pinned, stand_in)
    return text


def resolve(text, env):
    return re.sub(r"\$\{\{\s*env\.(\w+)\s*\}\}", lambda m: str(env[m[1]]), str(text))


def caches(doc, job):
    """(path, key) of each cache step that carries a kept release asset."""
    env = {**(doc.get("env") or {}), **(job.get("env") or {})}
    return [
        (path, resolve(step["with"]["key"], env))
        for step in job.get("steps") or []
        if str(step.get("uses", "")).startswith("actions/cache")
        for path in resolve(step["with"]["path"], env).split()
        if Path(path).name in RELEASED
    ]


class Run:
    """One run of a job's fetch steps: a fresh checkout, and its restored cache."""

    def __init__(self, top, file, name, restored=None):
        self.doc, self.job = docs[file], docs[file]["jobs"][name]
        self.root = Path(tempfile.mkdtemp(dir=top))
        self.temp = self.root / "runner-temp"
        self.temp.mkdir()
        self.checkout = self.root / "checkout"
        shutil.copytree(REPO / "scripts", self.checkout / "scripts")
        # The proof's own judge needs the real observations; it is not on trial.
        (self.checkout / "scripts/pinned-default74-read-controls.py").write_text("")
        (self.root / "stubs").mkdir()
        gh = self.root / "stubs/gh"
        gh.write_text(GH)
        gh.chmod(0o755)
        self.paths = [path for path, _ in caches(self.doc, self.job)]
        for path in self.paths:
            if restored and (restored.checkout / path).is_file():
                (self.checkout / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(restored.checkout / path, self.checkout / path)

    def fetch(self, host, serve=RELEASED):
        """Whether every fetch step passed, and the last thing said."""
        served = self.root / "served"
        shutil.rmtree(served, ignore_errors=True)
        served.mkdir()
        for asset, data in serve.items():
            (served / asset).write_bytes(data)
        said = "no fetch step"
        steps = [s for s in self.job["steps"] if any(f in str(s.get("run", "")) for f in FETCHES)]
        for step in steps:
            env = {**(self.doc.get("env") or {}), **(self.job.get("env") or {}), **(step.get("env") or {})}
            env = {k: swap(resolve(v, env)) for k, v in env.items()}
            env = {k: v for k, v in env.items() if "${{" not in v}
            env.update(
                PATH=f"{self.root / 'stubs'}:{os.environ['PATH']}",
                TMPDIR=str(self.temp), RUNNER_TEMP=str(self.temp), KEPT="true",
                GITHUB_REPOSITORY="owner/name", GITHUB_ENV=str(self.root / "github-env"),
                GITHUB_WORKSPACE=str(self.checkout), HOST=host, SERVED=str(served),
                KEPT_FIXTURES_TRIES="2", KEPT_FIXTURES_PAUSE="0",
            )
            done = subprocess.run(
                ["bash", "-e", "-c", swap(step["run"])], cwd=self.checkout, env=env,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
            )
            said = (done.stdout.strip().splitlines() or ["it said nothing"])[-1]
            if done.returncode:
                return False, said
        return bool(steps), said

    def kept(self):
        return [self.checkout / path for path in self.paths if (self.checkout / path).is_file()]


def check(where, ok, what, said=""):
    if not ok:
        problems.append(f"{where}: {what}" + (f": {said}" if said else ""))


def fetching(doc):
    return {
        name for name, job in doc["jobs"].items()
        if any(f in str(s.get("run", "")) for s in job.get("steps") or [] for f in FETCHES)
    }


# What the scheduled jobs save on main.
on_main = set()
for file in (REPO / ".github/workflows").glob("*.yml"):
    doc = yaml.safe_load(file.read_text())
    if "schedule" in (doc.get("on", doc.get(True)) or {}):
        for name in fetching(doc):
            job = doc["jobs"][name]
            if "schedule" in str(job.get("if", "schedule")):
                on_main.update(caches(doc, job))

with tempfile.TemporaryDirectory(prefix="kept-assets.") as top:
    for (file, name), assets in JOBS.items():
        where = f"{file}: {name}"
        found = caches(docs[file], docs[file]["jobs"][name])
        check(where, {Path(path).name for path, _ in found} == assets,
              f"its cache steps do not carry {', '.join(sorted(assets))}")
        for entry in found:
            check(where, entry in on_main, f"no scheduled job saves {entry[0]} on main under its key")

        first = Run(top, file, name)
        ok, said = first.fetch("up")
        check(where, ok, "a healthy download failed", said)
        check(where, len(first.kept()) == len(assets), "a verified download was not kept")

        ok, said = Run(top, file, name, first).fetch("down")
        check(where, ok, "the host answers 504 and a copy is kept, yet it failed", said)

        # The same name and size, other bytes: only the checksum can tell.
        for number in range(len(first.kept())):
            damaged = Run(top, file, name, first)
            copy = damaged.kept()[number]
            data = bytearray(copy.read_bytes())
            data[-1] ^= 0xFF
            copy.write_bytes(data)
            again = Run(top, file, name, damaged)
            ok, said = damaged.fetch("down")
            check(where, not ok, f"a corrupt kept {copy.name} was used", said)
            ok, said = again.fetch("up")
            check(where, ok, f"a corrupt kept {copy.name} stopped a healthy download", said)
            ok, said = Run(top, file, name, again).fetch("down")
            check(where, ok, f"a corrupt kept {copy.name} was not replaced", said)

        ok, said = Run(top, file, name).fetch("down")
        check(where, not ok, "no download and no kept copy, yet it passed", said)

        for asset in sorted(assets):
            wrong = {**RELEASED, asset: RELEASED[asset] + b"\n"}
            ok, said = Run(top, file, name, first).fetch("up", wrong)
            check(where, not ok, f"a good kept copy hid a downloaded {asset} that fails its checksum", said)
            empty = Run(top, file, name)
            ok, said = empty.fetch("up", wrong)
            check(where, not ok, f"a downloaded {asset} that fails its checksum was used", said)
            check(where, asset not in {copy.name for copy in empty.kept()},
                  f"a downloaded {asset} that fails its checksum was kept")

for file, doc in docs.items():
    for name in sorted(fetching(doc) - {job for listed, job in JOBS if listed == file}):
        check(f"{file}: {name}", caches(doc, doc["jobs"][name]), "it fetches a release asset and keeps no copy")

if problems:
    sys.exit("\n".join(f"FAIL  {problem}" for problem in problems))
print("PASS  a verified release asset is kept, and stands in when the host is down")
PY
