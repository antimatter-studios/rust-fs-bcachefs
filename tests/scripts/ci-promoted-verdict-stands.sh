#!/usr/bin/env bash
# A head whose promoted run passed carries no failed ci-ok from a draft (#971).
#
# A push to a draft and its promotion in the same second start two runs of one
# commit. The draft's run does no work and its ci-ok fails, as it must; the
# promoted run does the work. Both report ci-ok on the same head, and GitHub
# kept the pull request blocked on the draft's failure after the full pipeline
# had passed. So once the promoted run has passed, the draft's run must be gone
# from the head, whichever run was created first and whichever finished first.
#
# The two runs are replayed here: the concurrency expression decides whether
# one cancels the other, scripts/ci-verdict.py gives the draft's verdict, and
# every workflow started by a finished CI run has its steps run against a
# stand-in for the Actions API that holds the runs of one head. What is judged
# is the runs left on that head, never how a workflow reads.
#
# The other half is what must stay: a draft's failure while the pull request is
# a draft or its promoted run has not passed, and any failed run that did work.
#
#   bash tests/scripts/ci-promoted-verdict-stands.sh
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$repo" <<'PY'
import http.server
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
from urllib.parse import parse_qs, urlparse

import yaml

root = Path(sys.argv[1])
flows = {p.name: yaml.safe_load(p.read_text()) for p in sorted((root / ".github/workflows").glob("*.y*ml"))}
ci = flows["ci.yml"]
HEAD, REPO = "a" * 40, "owner/project"
WORK = [n for n in ci["jobs"] if n != "ci-ok"]


# GitHub's expressions, as ci-depth.sh evaluates them.
def lookup(ctx, path):
    for key in path.split("."):
        ctx = ctx.get(key) if isinstance(ctx, dict) else None
    return ctx


def text(value):
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    return str(value)


def evaluate(expr, ctx):
    names = {
        "startsWith": lambda s, p: text(s).lower().startswith(text(p).lower()),
        "format": lambda t, *a: re.sub(r"\{(\d+)\}", lambda m: text(a[int(m.group(1))]), t),
        "always": lambda: True,
        "_g": lambda path: lookup(ctx, path),
    }
    py = expr.replace("&&", " and ").replace("||", " or ")
    py = re.sub(r"!(?!=)", " not ", py)
    py = re.sub(r"\bgithub((?:\.[A-Za-z_]+)+)", lambda m: "_g(%r)" % m.group(1)[1:], py)
    return eval(" ".join(py.split()), {"__builtins__": {}}, names)


def render(template, ctx):
    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: text(evaluate(m.group(1), ctx)), text(template))


def group(action, draft):
    ctx = {"workflow": "CI", "event_name": "pull_request", "sha": HEAD[::-1], "event": {
        "action": action, "pull_request": {"number": 7, "draft": draft, "head": {"sha": HEAD},
                                           "title": "fix: the checker reads"}}}
    return render(ci["concurrency"]["group"], ctx)


# The draft's own verdict: ci-ok runs, never skips, and fails.
assert ci["jobs"]["ci-ok"].get("if") == "always()", "ci-ok must run on a draft, not skip"
refused = subprocess.run(
    [sys.executable, str(root / "scripts/ci-verdict.py")], capture_output=True, text=True,
    env=dict(os.environ, NEEDS=json.dumps({n: {"result": "skipped"} for n in WORK}), CODE="",
             EVENT="pull_request", REPRODUCER="", TITLE="fix: the checker reads", DRAFT="true"))
assert refused.returncode != 0 and "draft" in refused.stdout, "a draft that ran no pipeline passed ci-ok"
# Neither order may let the draft's run cancel or replace the promoted one (#896).
assert group("synchronize", True) != group("ready_for_review", False), (
    "the draft's run shares the promoted run's group, so it can cancel it")


def jobs_of(work, verdict):
    return [{"name": n, "status": "completed", "conclusion": work} for n in WORK] + [
        {"name": "ci-ok", "status": "completed", "conclusion": verdict}]


class Api(http.server.BaseHTTPRequestHandler):
    """The runs of one head, answered as the Actions REST API answers."""

    def log_message(self, *args):
        pass

    def send(self, status, body=None):
        data = b"" if body is None else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url, state = urlparse(self.path), self.server.state
        base = f"/repos/{REPO}/"
        path = url.path[len(base):] if url.path.startswith(base) else ""
        asked = {k: v[0] for k, v in parse_qs(url.query).items()}
        if path == f"commits/{HEAD}/pulls":
            return self.send(200, [{"number": 7, "state": "open", "draft": state["draft"],
                                    "head": {"sha": HEAD}}])
        if path in ("actions/workflows/ci.yml/runs", "actions/runs"):
            runs = [r for r in state["runs"].values()
                    if all(asked.get(k, r[k]) == r[k] for k in ("head_sha", "event"))]
            return self.send(200, {"total_count": len(runs), "workflow_runs": [
                {k: v for k, v in r.items() if k != "jobs"} for r in runs]})
        found = re.fullmatch(r"actions/runs/(\d+)(/jobs)?", path)
        run = state["runs"].get(int(found.group(1))) if found else None
        if run is None:
            return self.send(404, {"message": "Not Found"})
        if found.group(2):
            return self.send(200, {"total_count": len(run["jobs"]), "jobs": run["jobs"]})
        return self.send(200, {k: v for k, v in run.items() if k != "jobs"})

    def do_DELETE(self):
        found = re.fullmatch(rf"/repos/{REPO}/actions/runs/(\d+)", self.path)
        run = self.server.state["runs"].get(int(found.group(1))) if found else None
        if run is None:
            return self.send(404, {"message": "Not Found"})
        if run["status"] != "completed":
            return self.send(403, {"message": "Cannot delete a run in progress"})
        del self.server.state["runs"][run["id"]]
        return self.send(204)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Api)
threading.Thread(target=server.serve_forever, daemon=True).start()


def finished(run):
    """Start what the repository starts when a CI run finishes."""
    ctx = {"event_name": "workflow_run", "repository": REPO, "token": "stand-in",
           "event": {"action": "completed", "workflow_run": {k: v for k, v in run.items() if k != "jobs"}}}
    for name, flow in flows.items():
        on = flow.get("on", flow.get(True))
        on = on.get("workflow_run") if isinstance(on, dict) else None
        if not on or ci["name"] not in on["workflows"] or "completed" not in on.get("types", ["completed"]):
            continue
        for job in flow["jobs"].values():
            if job.get("runs-on") == "antimatter-vps-gate" or not evaluate(str(job.get("if", "always()")), ctx):
                continue
            for step in job["steps"]:
                if "run" not in step:
                    continue
                env = dict(os.environ, GITHUB_REPOSITORY=REPO,
                           GITHUB_API_URL=f"http://127.0.0.1:{server.server_port}")
                for scope in (flow, job, step):
                    env.update({k: render(v, ctx) for k, v in (scope.get("env") or {}).items()})
                done = subprocess.run(["bash", "-c", render(step["run"], ctx)], cwd=root, env=env,
                                      capture_output=True, text=True, timeout=60)
                assert done.returncode == 0, f"{name} failed:\n{done.stdout}{done.stderr}"


def replay(first, last_done, draft=False, promoted="success", other=None):
    """Two runs of one head; the names of the runs left on it."""
    second = "promoted" if first == "draft" else "draft"
    ids = {first: 101, second: 102}
    state = {"draft": draft, "runs": {}}
    server.state = state
    for name in (first, second):
        state["runs"][ids[name]] = {
            "id": ids[name], "name": ci["name"], "path": ".github/workflows/ci.yml", "head_sha": HEAD,
            "event": "pull_request", "status": "in_progress", "conclusion": None, "jobs": []}
    order = ["draft", "promoted"] if last_done == "promoted" else ["promoted", "draft"]
    for name in order:
        run = state["runs"][ids[name]]
        if name == "draft":
            run.update(status="completed", conclusion="failure", jobs=other or jobs_of("skipped", "failure"))
        else:
            run.update(status="completed", conclusion=promoted, jobs=jobs_of("success", promoted))
        finished(run)
    return {name for name in ids if ids[name] in state["runs"]}


problems = []
for first in ("draft", "promoted"):
    for last_done in ("promoted", "draft"):
        case = f"{first} run created first, {last_done} run finished last"
        left = replay(first, last_done)
        if "promoted" not in left:
            problems.append(f"{case}: the promoted run's verdict is gone from the head")
        if "draft" in left:
            problems.append(f"{case}: the draft run's failed ci-ok is still on the head the promoted run passed")
        both = {"draft", "promoted"}
        if replay(first, last_done, draft=True) != both:
            problems.append(f"{case}: a pull request that is still a draft lost a verdict")
        if replay(first, last_done, promoted="failure") != both:
            problems.append(f"{case}: a verdict was removed though the promoted run failed")
        worked = jobs_of("skipped", "failure")
        worked[0] = dict(worked[0], conclusion="failure")
        if replay(first, last_done, other=worked) != both:
            problems.append(f"{case}: a failed run that did work was removed")
if problems:
    sys.exit("\n".join("FAIL  " + p for p in problems))
print("ci-promoted-verdict-stands: all checks passed")
PY
