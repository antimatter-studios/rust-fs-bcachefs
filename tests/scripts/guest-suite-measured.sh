#!/usr/bin/env bash
# guest-suite-measured.yml runs the whole guest suite once and records its
# time, memory and disk (#702). It is a measurement, so this holds it to
# measuring, with the same rules as every other run:
#
#   - it runs `chore test:vm` itself, so guest-session.sh judges the disk;
#   - the memory sampler starts after the checkout, and the report runs under
#     `if: always()`, so a failed run still says what it held;
#   - the guest is named by its resource tier, never by a size, and is not
#     shared (FLTH_SHARED_ROOT makes the disk unjudgeable);
#   - nothing in it sets a budget, floor or limit of its own;
#   - it never gates a pull request.
#
# Each rule is proven to refuse a workflow that breaks it before the real one
# is judged.
#
#   bash tests/scripts/guest-suite-measured.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WORKFLOW="$REPO/.github/workflows/guest-suite-measured.yml"

command -v python3 >/dev/null || {
    echo "FAIL  python3 (with PyYAML) is missing: this test reads the workflow with it" >&2
    exit 1
}
[ -f "$WORKFLOW" ] || {
    echo "FAIL  .github/workflows/guest-suite-measured.yml is missing: nothing measures a whole guest run" >&2
    exit 1
}

python3 - "$WORKFLOW" <<'PY'
import copy
import sys

import yaml

JOB = "guest-suite-measured"
OVERRIDES = ("FLTH_SHARED_ROOT", "FLTH_MEMORY", "FLTH_CPUS", "DISK_BUDGET_MB",
             "FS_BCACHEFS_GUEST_ANSWER_LIMIT", "WORK_VOLUME_LIMIT_KIB")


def judge(doc):
    errors = []
    on = doc.get(True, doc.get("on")) or {}
    if "pull_request" in on or "pull_request_target" in on or "merge_group" in on:
        errors.append("it must not gate a pull request or the merge queue")
    env = dict(doc.get("env") or {})
    job = (doc.get("jobs") or {}).get(JOB) or {}
    env.update(job.get("env") or {})
    if env.get("FLTH_RESOURCE_PROFILE") not in ("low", "medium", "high"):
        errors.append("the guest must be named by FLTH_RESOURCE_PROFILE: low, medium or high")
    for name in OVERRIDES:
        if name in env:
            errors.append(f"it sets {name}: a measurement takes the bounds as they are")
    steps = job.get("steps") or []
    runs = [str(s.get("run", "")) for s in steps]
    for i, s in enumerate(steps):
        if any(name in str(s.get("env") or {}) for name in OVERRIDES):
            errors.append(f"step {i} overrides a bound in its env")
    checkout = next((i for i, s in enumerate(steps)
                     if str(s.get("uses", "")).startswith("actions/checkout@")), None)
    start = next((i for i, r in enumerate(runs) if "job-memory.sh start" in r), None)
    suite = next((i for i, r in enumerate(runs) if "chore test:vm" in r), None)
    report = next((i for i, r in enumerate(runs) if "job-memory.sh report" in r), None)
    if suite is None:
        errors.append("it does not run `chore test:vm`, so guest-session.sh judges nothing")
    elif "seconds=" not in runs[suite]:
        errors.append("the suite step does not record the seconds it took")
    if start is None or checkout is None or start < checkout:
        errors.append("the memory sampler must start after the checkout")
    elif suite is not None and start > suite:
        errors.append("the memory sampler must start before the suite")
    if report is None:
        errors.append("nothing reports the memory the job held")
    elif steps[report].get("if") != "always()":
        errors.append("the memory report must run under `if: always()`")
    elif suite is not None and report < suite:
        errors.append("the memory report must come after the suite")
    if "scripts/work-volume.sh" not in "".join(runs):
        errors.append("nothing reports what the job holds on the work volume")
    return errors


with open(sys.argv[1]) as f:
    real = yaml.safe_load(f)

fails = 0


def mutant(description, mutate):
    global fails
    doc = copy.deepcopy(real)
    mutate(doc)
    if not judge(doc):
        print(f"FAIL  a workflow that {description} was accepted", file=sys.stderr)
        fails += 1


def steps(doc):
    return doc["jobs"][JOB]["steps"]


def drop(word):
    def f(doc):
        doc["jobs"][JOB]["steps"] = [s for s in steps(doc) if word not in str(s.get("run", ""))]
    return f


def no_always(doc):
    for s in steps(doc):
        if "job-memory.sh report" in str(s.get("run", "")):
            s.pop("if", None)


def sampler_first(doc):
    st = steps(doc)
    i = next(i for i, s in enumerate(st) if "job-memory.sh start" in str(s.get("run", "")))
    st.insert(0, st.pop(i))


def untimed(doc):
    for s in steps(doc):
        if "chore test:vm" in str(s.get("run", "")):
            s["run"] = "chore test:vm"


mutant("does not run the suite", drop("chore test:vm"))
mutant("does not time the suite", untimed)
mutant("does not start the memory sampler", drop("job-memory.sh start"))
mutant("starts the sampler before the checkout", sampler_first)
mutant("does not report memory", drop("job-memory.sh report"))
mutant("reports memory only on success", no_always)
mutant("does not report the work volume", drop("work-volume.sh"))
mutant("names a size instead of a tier", lambda d: d["env"].update(FLTH_RESOURCE_PROFILE="4096"))
mutant("names no tier", lambda d: d["env"].pop("FLTH_RESOURCE_PROFILE"))
mutant("shares the guest", lambda d: d["env"].update(FLTH_SHARED_ROOT="/x"))
mutant("raises the disk budget", lambda d: d["jobs"][JOB].setdefault("env", {}).update(DISK_BUDGET_MB="20480"))
mutant("enlarges the guest", lambda d: d["env"].update(FLTH_MEMORY="8192"))
mutant("gates pull requests", lambda d: d[True if True in d else "on"].update(pull_request={}))

for error in judge(real):
    print(f"FAIL  guest-suite-measured.yml: {error}", file=sys.stderr)
    fails += 1

sys.exit(1 if fails else 0)
PY
status=$?
[ "$status" -eq 0 ] || exit 1
echo "guest-suite-measured: all checks passed"
