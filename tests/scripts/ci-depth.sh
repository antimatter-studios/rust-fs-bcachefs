#!/usr/bin/env bash
# ci.yml's event profile and its ci-ok aggregate, exercised from the
# workflow's own text: the planner step and the aggregate step are extracted
# and run under every event, so no VM and no fixture is needed. A pull request
# is planned from its own diff: one that changes code runs the full pipeline,
# and only one that changes documentation alone is quick. A push to main is
# quick; the merge queue, manual dispatches, tags and anything unexpected run
# the full pipeline. ci-ok must accept only the declared full jobs' skips, and
# only on a quick run.
#
#   bash tests/scripts/ci-depth.sh
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$repo/.github/workflows/ci.yml" <<'PY'
import copy
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import yaml

doc = yaml.safe_load(Path(sys.argv[1]).read_text())
events = doc.get("on", doc.get(True))
assert {"pull_request", "merge_group", "workflow_dispatch", "workflow_call"} <= set(events), events
assert not (events.get("pull_request") or {}).get("branches"), "all stack bases need PR checks"
jobs = doc["jobs"]
# Every job carries the draft guard: true on every event but one of a draft
# pull request without the label run-pipeline:true (#913), which is not a
# change being judged. What the job's condition says beyond it is what these
# checks read.
DRAFT_GUARD = ("github.event_name != 'pull_request' "
               "|| !github.event.pull_request.draft "
               "|| contains(github.event.pull_request.labels.*.name, 'run-pipeline:true')")
def without_guard(condition):
    if condition is None:
        return None
    if condition == DRAFT_GUARD:
        return None
    prefix = f"({DRAFT_GUARD}) && ("
    if condition.startswith(prefix) and condition.endswith(")"):
        return condition[len(prefix):-1]
    return condition
# ci-ok is the required verdict, and a skipped required check reads as
# satisfied. It must therefore run on a draft too, without the draft guard, and
# refuse the skipped draft run; every other job keeps the guard.
assert jobs["ci-ok"].get("if") == "always()", (
    "ci-ok must run on a draft and refuse it, not skip as a satisfied check"
)
for name, job in jobs.items():
    if name != "ci-ok":
        assert DRAFT_GUARD in str(job.get("if", "")), (
            f"{name} must carry the draft guard"
        )
planner = next(s for s in jobs["changes"]["steps"] if s.get("id") == "c")["run"]
aggregate = next(s for s in jobs["ci-ok"]["steps"] if "NEEDS" in s.get("env", {}))
full = set(json.loads(aggregate["env"]["FULL_JOBS"]))
assert full <= set(jobs), "the aggregate must not exempt nonexistent jobs"
assert set(jobs["ci-ok"]["needs"]) == set(jobs) - {"ci-ok"}

# Derive every intentionally skipped job from the dependency graph. A new
# full job must be declared, and a quick job must never receive an exemption.
expected = {n for n, j in jobs.items()
            if without_guard(j.get("if")) == "needs.changes.outputs.code == 'true'"}
while True:
    expanded = set(expected)
    for name, job in jobs.items():
        needs = job.get("needs", [])
        needs = [needs] if isinstance(needs, str) else needs
        if name not in ("ci-ok", "ci-ok-gate") and set(needs) & expected:
            expanded.add(name)
    if expanded == expected:
        break
    expected = expanded
assert full == expected, (full, expected)
assert {"unit", "lint", "semver"}.isdisjoint(full), "quick jobs are never exempt"

# The path answer decides the heavy jobs on its own. The fixtures' key is
# asked by the fixtures job (kept-fixtures.sh select), not here: a change to
# what the fixtures are made from is a code change, so this answer already
# runs everything it needs.
assert jobs["changes"]["outputs"] == {"code": "${{ steps.c.outputs.code }}"}, jobs["changes"]["outputs"]
assert all(step.get("id") != "k" for step in jobs["changes"]["steps"]), (
    "the changes job asks the fixture key again; the path answer already runs "
    "everything a key change needs"
)
focused = {"guest-write-study", "guest-write-study-gate", "crc128-native"}
assert focused <= set(jobs)
assert events["workflow_call"]["inputs"]["reproducer"]["default"] == "full"

def check_dispatch_default(workflow):
    triggers = workflow.get("on", workflow.get(True))
    selector = triggers["workflow_dispatch"]["inputs"]["reproducer"]
    assert selector.get("default") == "full", (
        "workflow_dispatch.reproducer must default to full; "
        "focused reproducer runs require explicit input"
    )
    assert {"full", "write-study-lifecycle", "crc128-native"} <= set(selector["options"])

guidance = (Path(sys.argv[1]).resolve().parents[2] / "AGENTS.md").read_text()
assert (
    "gh workflow run ci.yml -R antimatter-studios/rust-fs-bcachefs --ref <branch>"
    in guidance.splitlines()
), "AGENTS.md must document the no-input full CI dispatch"
for selected in ["write-study-lifecycle", "crc128-native", None]:
    mutated = copy.deepcopy(doc)
    triggers = mutated.get("on", mutated.get(True))
    selector = triggers["workflow_dispatch"]["inputs"]["reproducer"]
    if selected is None:
        selector.pop("default", None)
    else:
        selector["default"] = selected
    try:
        check_dispatch_default(mutated)
    except AssertionError as error:
        assert "must default to full" in str(error), str(error)
    else:
        raise AssertionError((selected, "an unsafe dispatch default was accepted"))
check_dispatch_default(doc)

# The planner runs against a real repository, with the shared path filter
# beside it: a pull request is diffed, and a documentation-only one is the
# only kind that skips the heavy jobs.
core_source = (
    Path(sys.argv[1]).resolve().parents[2].parent
    / "rust-fs-core"
    / "scripts"
    / "code-changed.sh"
)
assert core_source.is_file(), f"{core_source} missing: run `chore siblings` first"


def git(cwd, *args):
    result = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    assert result.returncode == 0, (args, result.stderr)
    return result.stdout.strip()


def plan(cwd, event, ref, title="", **declared):
    output = Path(cwd) / "output"
    output.unlink(missing_ok=True)
    env = {
        key: value
        for key, value in os.environ.items()
        if key not in {"PR_BASE", "PR_HEAD", "EVENT", "REF", "TITLE", "GITHUB_OUTPUT"}
    }
    env.update(
        EVENT=event, REF=ref, TITLE=title, GITHUB_OUTPUT=str(output), **declared
    )
    result = subprocess.run(
        ["bash", "-c", planner], cwd=cwd, env=env, capture_output=True, text=True
    )
    assert result.returncode == 0, (event, declared, result.stderr)
    return output.read_text().splitlines()


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "rust-fs-core" / "scripts").mkdir(parents=True)
    shutil.copy(core_source, root / "rust-fs-core" / "scripts" / "code-changed.sh")
    project = root / "project"
    project.mkdir()
    git(project, "init", "-q", "-b", "main")
    git(project, "config", "user.email", "ci-depth@example.invalid")
    git(project, "config", "user.name", "ci-depth")
    (project / "README.md").write_text("# the tree\n")
    git(project, "add", "-A")
    git(project, "commit", "-qm", "the tree")
    base = git(project, "rev-parse", "HEAD")
    (project / "docs").mkdir()
    (project / "docs" / "design.md").write_text("the design\n")
    git(project, "add", "-A")
    git(project, "commit", "-qm", "docs: the design is written")
    docs = git(project, "rev-parse", "HEAD")
    (project / "src").mkdir()
    (project / "src" / "lib.rs").write_text("// the reader\n")
    git(project, "add", "-A")
    git(project, "commit", "-qm", "fix: the reader reads")
    code = git(project, "rev-parse", "HEAD")

    for event, ref, declared, decision in [
        ("pull_request", "refs/pull/1/merge", {"PR_BASE": base, "PR_HEAD": docs}, "false"),
        ("pull_request", "refs/pull/1/merge", {"PR_BASE": docs, "PR_HEAD": code}, "true"),
        ("pull_request", "refs/pull/1/merge", {}, "true"),
        ("pull_request", "refs/pull/1/merge", {"PR_BASE": "0" * 40, "PR_HEAD": code}, "true"),
        ("pull_request", "refs/pull/1/merge", {"PR_BASE": "", "PR_HEAD": code}, "true"),
        ("merge_group", "refs/heads/gh-readonly-queue/main/pr-1", {}, "true"),
        ("workflow_call", "refs/tags/v1.0.0", {}, "true"),
        ("workflow_dispatch", "refs/heads/ci/oracle-red", {}, "true"),
        ("push", "refs/heads/main", {}, "false"),
        ("push", "refs/tags/v1.0.0", {}, "true"),
        ("unexpected", "", {}, "true"),
    ]:
        assert plan(project, event, ref, **declared) == ["code=" + decision], (
            event,
            declared,
        )

    # A red: pull request runs every tier, whatever its paths say; a title
    # that only starts alike, or names red: later, does not.
    for title, decision in [
        ("red: the run-end bound is checked", "true"),
        ("Red: the run-end bound is checked", "true"),
        ("reduce: a title that only starts alike", "false"),
        ("fix: a red: run is never cancelled", "false"),
        ('red: $(exit 7) `exit 7` "', "true"),
    ]:
        assert plan(
            project,
            "pull_request",
            "refs/pull/1/merge",
            title,
            PR_BASE=base,
            PR_HEAD=docs,
        ) == ["code=" + decision], title

def verdict(code, results, event=None, reproducer=None, title="", draft="false",
            labelled="false"):
    event = event or ("workflow_dispatch" if code == "true" else "pull_request")
    if reproducer is None:
        reproducer = "full" if event == "workflow_dispatch" else ""
    env = dict(os.environ, CODE=code, NEEDS=json.dumps(results), FULL_JOBS=json.dumps(sorted(full)),
               EVENT=event, REPRODUCER=reproducer, TITLE=title, DRAFT=draft,
               LABELLED=labelled)
    return subprocess.run(["bash", "-c", aggregate["run"]], env=env,
                          cwd=Path(sys.argv[1]).resolve().parents[2], capture_output=True, text=True)

assert aggregate["env"].get("DRAFT") == "${{ github.event.pull_request.draft }}", (
    "ci-ok must be told whether its pull request run is a draft"
)
assert aggregate["env"].get("LABELLED") == (
    "${{ contains(github.event.pull_request.labels.*.name, 'run-pipeline:true') }}"
), "ci-ok must be told whether its draft carries run-pipeline:true"
success = {n: {"result": "skipped" if n in focused else "success"} for n in jobs["ci-ok"]["needs"]}
quick = {n: {"result": "skipped" if n in full | focused else "success"} for n in success}
for code, results in [("true", success), ("false", quick)]:
    result = verdict(code, results)
    assert result.returncode == 0, result.stdout + result.stderr

for code in ["", "invalid"]:
    assert verdict(code, success).returncode != 0, "a missing decision must fail closed"
assert verdict("false", quick, "pull_request", title="red: the bound is checked").returncode != 0, (
    "a quick red: run passed"
)
assert verdict("true", success, "pull_request", title="red: the bound is checked").returncode == 0
assert verdict("true", quick).returncode != 0, "a full run with skipped full jobs must fail"
for name in success.keys() - focused:
    for state in ["failure", "cancelled", "skipped"]:
        bad = dict(success)
        bad[name] = {"result": state}
        assert verdict("true", bad).returncode != 0, ("full", name, state)
        if name not in full or state != "skipped":
            bad = dict(quick)
            bad[name] = {"result": state}
            assert verdict("false", bad).returncode != 0, ("quick", name, state)
for selected, reproducer in [("guest-write-study", "write-study-lifecycle"),
                             ("crc128-native", "crc128-native")]:
    isolated = {n: {"result": "success" if n in (selected, selected + "-gate", "ci-ok-gate") else "skipped"} for n in success}
    assert verdict("", isolated, "workflow_dispatch", reproducer).returncode == 0
    for name in isolated:
        for state in ["success", "failure", "cancelled", "skipped"]:
            if state == isolated[name]["result"]:
                continue
            bad = dict(isolated)
            bad[name] = {"result": state}
            assert verdict("", bad, "workflow_dispatch", reproducer).returncode != 0, (selected, name, state)
for results, code in [(success, "true"), (quick, "false")]:
    for name in focused:
        for state in ["success", "failure", "cancelled"]:
            bad = dict(results)
            bad[name] = {"result": state}
            assert verdict(code, bad).returncode != 0, (code, name, state)

# The draft-then-ready sequence: every job but ci-ok skips the push of a draft
# without the label, so ci-ok runs there with nothing passed and refuses it. Without that failure a
# skipped required ci-ok would let the head read CLEAN. The promotion
# (ready_for_review) starts a full run whose record passes.
draft_skipped = {n: {"result": "skipped"} for n in jobs["ci-ok"]["needs"]}
draft_run = verdict("", draft_skipped, "pull_request", title="fix: the checker reads",
                    draft="true")
assert draft_run.returncode != 0, "a draft run passed ci-ok"
assert "draft" in (draft_run.stdout + draft_run.stderr), (
    "a draft run did not name the draft verdict", draft_run.stdout, draft_run.stderr
)
assert "run-pipeline:true" in (draft_run.stdout + draft_run.stderr), (
    "a draft run did not name the label that runs its pipeline",
    draft_run.stdout, draft_run.stderr
)
# A draft without the label fails whatever its jobs say, and so does one whose
# label state is missing or unknown.
for labelled in ["false", "", "unknown"]:
    assert verdict("true", success, "pull_request", draft="true",
                   labelled=labelled).returncode != 0, ("draft", labelled)
# A labelled draft is judged like a ready pull request: green only when the
# jobs its diff calls for ran and passed.
for code, results in [("true", success), ("false", quick)]:
    labelled_run = verdict(code, results, "pull_request", draft="true", labelled="true")
    assert labelled_run.returncode == 0, labelled_run.stdout + labelled_run.stderr
for code, results in [("", draft_skipped), ("true", quick), ("true", draft_skipped)]:
    assert verdict(code, results, "pull_request", draft="true",
                   labelled="true").returncode != 0, ("a labelled draft passed unrun", code)
ready_run = verdict("true", success, "pull_request", title="fix: the checker reads",
                    draft="false")
assert ready_run.returncode == 0, ready_run.stdout + ready_run.stderr

# The promotion must get its own concurrency group, so a pending draft run
# cannot replace the ready_for_review run. Evaluate the expression as GitHub
# does (startsWith ignores case; && and || return an operand; null reads '').
conc = doc["concurrency"]
assert isinstance(conc, dict) and "group" in conc
def lookup(ctx, path):
    for key in path.split("."):
        ctx = ctx.get(key) if isinstance(ctx, dict) else None
    return ctx
def starts_with(value, prefix):
    return str("" if value is None else value).lower().startswith(str(prefix).lower())
def fill(template, *args):
    return re.sub(r"\{(\d+)\}", lambda m: text_value(args[int(m.group(1))]), template)
def text_value(value):
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    return str(value)
def evaluate(expr, ctx):
    py = re.sub(r"\bstartsWith\(", "_sw(", expr)
    py = re.sub(r"\bformat\(", "_fmt(", py)
    py = py.replace("&&", " and ").replace("||", " or ")
    py = re.sub(r"!(?!=)", " not ", py)
    py = re.sub(r"\bgithub((?:\.[A-Za-z_]+)+)", lambda m: "_g(%r)" % m.group(1)[1:], py)
    return eval(py, {"__builtins__": {}}, {"_sw": starts_with, "_fmt": fill, "_g": lambda p: lookup(ctx, p)})
def group_for(action, draft, title="fix: the checker reads", head="a" * 40):
    ctx = {"workflow": "CI", "event_name": "pull_request", "sha": head[::-1],
           "ref": "refs/pull/7/merge", "ref_name": "7/merge", "head_ref": "ci/896",
           "event": {"action": action, "pull_request": {
               "number": 7, "draft": draft, "title": title,
               "head": {"sha": head}}}}
    template = str(conc["group"])
    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: text_value(evaluate(m.group(1), ctx)), template)
draft_group = group_for("synchronize", True)
ready_group = group_for("ready_for_review", False)
assert ready_group != draft_group, (
    "a ready_for_review run shares group %r with the pending draft run, "
    "so the draft run replaces the full verdict" % ready_group
)
print("ci-depth: all checks passed")
PY
