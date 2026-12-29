#!/usr/bin/env bash
# Every fixtures download survives GitHub's release storage being down (#914).
#
# release-assets-are-kept-for-an-outage.sh holds the jobs that read the one
# fixed release to this. The jobs here read the release of this tree's fixture
# key, whose digest is known only once `kept-fixtures.sh select` has answered,
# or fall back to it, so what carries the copy has to follow that step.
#
# This runs each job's select, cache and fetch steps in order, as written, with
# their conditions, in a stand-in workspace. `gh` is a stub: the API answers,
# and the release host serves the asset or answers 504. The cache holds exactly
# what the jobs that run on main save in it, because a cache saved by a pull
# request or a queue group is readable from there alone.
#
#   bash tests/scripts/every-fixture-download-has-a-kept-copy.sh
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
from pathlib import Path

import yaml

REPO = Path.cwd()
ASSET = "fixtures.tar.gz"
# (workflow, job): the event whose run reads a kept release there.
JOBS = {
    ("ci.yml", "fixtures"): "merge_group",
    ("check-oracle-focused.yml", "check-oracle-focused"): "pull_request",
    ("write-oracle-focused.yml", "write-oracle-focused"): "pull_request",
    ("fixtures-fresh.yml", "compare"): "schedule",
    ("fuzz.yml", "fuzz"): "schedule",
    ("differential.yml", "differential"): "schedule",
}
FETCHES = ("kept-fixtures.sh fetch", "fetch-nightly-fixtures.sh")
docs = {p.name: yaml.safe_load(p.read_text()) for p in sorted((REPO / ".github/workflows").glob("*.yml"))}
problems = []

packed = io.BytesIO()
with tarfile.open(fileobj=packed, mode="w:gz") as tar:
    for name in ("default.img", "aged.img", "large.img", "write-study/base.img"):
        member = tarfile.TarInfo(f"fixtures/{name}")
        member.size = 7
        tar.addfile(member, io.BytesIO(b"fixture"))
GOOD = packed.getvalue()
PROOF = b"read observations"
# The stand-ins have their own checksums, so the pinned ones are swapped for them.
PINNED = {
    "6edbb7c0675ce7735a49ec173c0d371d707847a4885946d2010c1ebad51f36d7": hashlib.sha256(GOOD).hexdigest(),
    "33232537b5b1862123aca61ce9a75d34c4fdaa588d1f9a969338932cef5a43b6": hashlib.sha256(PROOF).hexdigest(),
}

GH = """#!/usr/bin/env bash
case "$1 $2" in
    "run list") exit 0 ;;
    "api repos/owner/name/releases/tags/fixtures-"*) echo "sha256:$DIGEST"; exit 0 ;;
    "release download") ;;
    *) echo "gh stub: unexpected: $*" >&2; exit 2 ;;
esac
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


def on(doc):
    return doc.get("on", doc.get(True)) or {}


def runs_on_main(doc):
    """The event that runs this workflow on main, if one does."""
    if "schedule" in on(doc):
        return "schedule"
    push = on(doc).get("push") if isinstance(on(doc), dict) else None
    return "push" if push and "main" in (push.get("branches") or []) else None


def carries(step):
    """What a step does with a kept fixtures archive: save, restore, both, or nothing."""
    uses = str(step.get("uses", ""))
    if not uses.startswith("actions/cache") or ASSET not in str((step.get("with") or {}).get("path", "")):
        return ()
    action = uses.split("@")[0]
    return {"actions/cache/restore": ("restore",), "actions/cache/save": ("save",)}.get(action, ("restore", "save"))


class Run:
    """The select, cache and fetch steps of one job, for one event."""

    def __init__(self, top, file, job, event, cache, host, served=GOOD):
        self.doc, self.job = docs[file], docs[file]["jobs"][job]
        self.saved, self.outputs, self.said, self.fetched = {}, {}, "no fetch step ran", False
        self.context = {"github.event_name": event, "github.ref": "refs/heads/main"}
        root = Path(tempfile.mkdtemp(dir=top))
        self.checkout, temp = root / "checkout", root / "runner-temp"
        for made in (temp, root / "stubs", root / "served"):
            made.mkdir()
        shutil.copytree(REPO / "scripts", self.checkout / "scripts")
        (self.checkout / "scripts/fixture-key.sh").write_text(f"echo {'a' * 64}\n")
        (root / "stubs/gh").write_text(GH)
        (root / "stubs/gh").chmod(0o755)
        (root / "served" / ASSET).write_bytes(served)
        (root / "served/default206-reference.zip").write_bytes(PROOF)
        self.env = {
            "PATH": f"{root / 'stubs'}:{os.environ['PATH']}", "TMPDIR": str(temp), "RUNNER_TEMP": str(temp),
            "GITHUB_REPOSITORY": "owner/name", "GITHUB_ENV": str(root / "github-env"), "HOST": host,
            "GITHUB_WORKSPACE": str(self.checkout), "SERVED": str(root / "served"),
            "DIGEST": hashlib.sha256(GOOD).hexdigest(), "KEPT_FIXTURES_TRIES": "2", "KEPT_FIXTURES_PAUSE": "0",
        }
        self.passed = self.steps(cache) and self.fetched

    def value(self, expression):
        def look_up(found):
            name = found[0]
            if name.startswith("'") or name in ("true", "false", "startsWith"):
                return {"true": "True", "false": "False"}.get(name, name)
            if name.startswith("env."):
                return repr(self.vars.get(name[4:], ""))
            if name.startswith("steps."):
                _, step, _, output = name.split(".", 3)
                return repr(self.outputs.get(step, {}).get(output, ""))
            return repr(self.context.get(name, ""))

        text = re.sub(r"'[^']*'|[A-Za-z_][\w.-]*", look_up, expression)
        text = re.sub(r"!(?!=)", " not ", text.replace("&&", " and ").replace("||", " or "))
        return eval(text.strip(), {"startsWith": lambda a, b: str(a).startswith(b)})

    def resolve(self, text):
        def say(found):
            value = self.value(found[1])
            return str(value).lower() if isinstance(value, bool) else str(value)

        return re.sub(r"\$\{\{(.*?)\}\}", say, str(text), flags=re.S)

    def steps(self, cache):
        self.vars = {}
        for scope in (self.doc, self.job):
            self.vars.update({k: swap(self.resolve(v)) for k, v in (scope.get("env") or {}).items()})
        for step in self.job["steps"]:
            run = str(step.get("run", ""))
            does, fetches = carries(step), any(f in run for f in FETCHES)
            if not does and not fetches and "kept-fixtures.sh select" not in run:
                continue
            condition = re.sub(r"^\$\{\{|\}\}$", "", str(step.get("if", "true")))
            if not self.value(condition):
                continue
            if does:
                self.carry(step, does, cache)
                continue
            output = self.checkout / "github-output"
            output.write_text("")
            env = {**self.vars, **{k: swap(self.resolve(v)) for k, v in (step.get("env") or {}).items()}}
            done = subprocess.run(
                ["bash", "-e", "-c", swap(self.resolve(run))], cwd=self.checkout,
                env={**env, **self.env, "GITHUB_OUTPUT": str(output)},
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
            )
            self.said = (done.stdout.strip().splitlines() or ["it said nothing"])[-1]
            if done.returncode:
                return False
            self.fetched = self.fetched or fetches
            self.outputs[step.get("id")] = dict(
                line.split("=", 1) for line in output.read_text().splitlines() if "=" in line)
        for entry in self.saving:
            self.save(entry)
        return True

    saving = ()

    def carry(self, step, does, cache):
        given = step["with"]
        entry = (self.resolve(given["path"]).strip(), swap(self.resolve(given["key"])))
        if "restore" in does:
            hit = entry in cache
            self.outputs[step.get("id")] = {"cache-hit": "true" if hit else ""}
            if hit and not given.get("lookup-only"):
                copy = self.checkout / entry[0]
                copy.parent.mkdir(parents=True, exist_ok=True)
                copy.write_bytes(cache[entry])
        if does == ("save",):
            self.save(entry)
        elif "save" in does:
            # actions/cache saves when the job is over.
            self.saving = (*self.saving, entry)

    def save(self, entry):
        if (self.checkout / entry[0]).is_file():
            self.saved[entry] = (self.checkout / entry[0]).read_bytes()


def check(where, ok, what, said=""):
    if not ok:
        problems.append(f"{where}: {what}" + (f": {said}" if said else ""))


with tempfile.TemporaryDirectory(prefix="kept-copies.") as top:
    # What main's jobs leave in the cache for every branch to read.
    kept, by = {}, {}
    for file, doc in docs.items():
        event = runs_on_main(doc)
        for name, job in doc["jobs"].items():
            if event and any("save" in carries(s) for s in job.get("steps") or []):
                saved = Run(top, file, name, event, {}, "up").saved
                kept.update(saved)
                by.setdefault(file, set()).update(saved)
    landed = ("tmp/kept-assets/" + ASSET, "kept-asset-" + hashlib.sha256(GOOD).hexdigest())
    for file, when in (("fixtures-keep.yml", "a landing"), ("fixtures-fresh.yml", "the nightly")):
        check(file, landed in by.get(file, ()), f"{when} saves no copy of the kept fixtures on main")

    for (file, name), event in JOBS.items():
        where = f"{file}: {name}"
        up = Run(top, file, name, event, {}, "up")
        check(where, up.passed, "a healthy download failed", up.said)
        down = Run(top, file, name, event, kept, "down")
        check(where, down.passed, "the host answers 504 and main kept a copy, yet it failed", down.said)
        # The same name and size, other bytes: only the checksum can tell.
        damaged = {entry: data[:-1] + bytes([data[-1] ^ 0xFF]) for entry, data in kept.items()}
        refused = Run(top, file, name, event, damaged, "down")
        check(where, not refused.passed and "not downloaded" in refused.said,
              "a corrupt kept copy was not refused", refused.said)
        healthy = Run(top, file, name, event, damaged, "up")
        check(where, healthy.passed, "a corrupt kept copy stopped a healthy download", healthy.said)
        check(where, not Run(top, file, name, event, {}, "down").passed, "no download and no kept copy, yet it passed")
        check(where, not Run(top, file, name, event, kept, "up", GOOD + b"\n").passed,
              "a good kept copy hid a download that fails its checksum")
        # 160 MB for each pull request and queue group would push out the
        # caches the other jobs need: only main saves.
        check(where, event == "schedule" or not up.saved, "a run outside main saves a copy of its own")

for file, doc in docs.items():
    for name, job in doc["jobs"].items():
        steps = job.get("steps") or []
        if any(f in str(s.get("run", "")) for s in steps for f in FETCHES):
            check(f"{file}: {name}", any(
                str(s.get("uses", "")).startswith("actions/cache") and "KEPT_ASSETS" in str(s["with"]["path"])
                for s in steps
            ), "it fetches a kept release and carries no copy")

if problems:
    sys.exit("\n".join(f"FAIL  {problem}" for problem in problems))
print("PASS  every fixtures download has a verified copy to use when the release host is down")
PY
