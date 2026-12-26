#!/usr/bin/env python3
"""Remove a draft's do-nothing CI run from a head whose promoted run passed (#971).

A push to a draft and its promotion in the same second leave two ci-ok
verdicts on one commit: the draft run's failure and the full run's. GitHub can
keep the pull request blocked on the failure. The failing run is deleted here,
and only when all of this holds:

  - every open pull request on the head is ready for review;
  - a pull request run of ci.yml on that head succeeded, its own ci-ok included;
  - the run to delete failed in ci-ok alone, with every other job skipped.

Anything else is left as it is. No verdict is written or changed.

Reads GITHUB_API_URL, GITHUB_REPOSITORY, GH_TOKEN and HEAD_SHA.
"""

import json
import os
import urllib.error
import urllib.request

API = f"{os.environ['GITHUB_API_URL']}/repos/{os.environ['GITHUB_REPOSITORY']}"
HEAD = os.environ["HEAD_SHA"]


def call(path, method="GET"):
    request = urllib.request.Request(
        f"{API}/{path}",
        method=method,
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {os.environ['GH_TOKEN']}",
        },
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        body = response.read()
    return json.loads(body) if body else None


def listed(path, key):
    """One page of a list, refused if the page does not hold all of it."""
    answer = call(path)
    if len(answer[key]) != answer["total_count"]:
        raise SystemExit(f"clear-draft-verdict: {path} has more than one page")
    return answer[key]


def results(run):
    jobs = listed(f"actions/runs/{run['id']}/jobs?per_page=100", "jobs")
    return {job["name"]: job["conclusion"] for job in jobs}


def did_nothing(jobs):
    others = {result for name, result in jobs.items() if name != "ci-ok"}
    return jobs.get("ci-ok") == "failure" and others == {"skipped"}


def main():
    pulls = [
        pull
        for pull in call(f"commits/{HEAD}/pulls?per_page=100")
        if pull["state"] == "open" and pull["head"]["sha"] == HEAD
    ]
    if not pulls or any(pull["draft"] for pull in pulls):
        print("clear-draft-verdict: no ready pull request has this head; nothing removed")
        return
    runs = listed(
        f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={HEAD}&per_page=100",
        "workflow_runs",
    )
    done = [run for run in runs if run["status"] == "completed"]
    if not any(
        run["conclusion"] == "success" and results(run).get("ci-ok") == "success"
        for run in done
    ):
        print("clear-draft-verdict: no run of this head has passed; nothing removed")
        return
    removed = 0
    for run in done:
        if run["conclusion"] == "failure" and did_nothing(results(run)):
            try:
                call(f"actions/runs/{run['id']}", "DELETE")
            except urllib.error.HTTPError as error:
                if error.code != 404:  # 404: already gone
                    raise
            print(f"clear-draft-verdict: removed the draft's run {run['id']}")
            removed += 1
    print(f"clear-draft-verdict: {removed} draft runs removed from {HEAD}")


if __name__ == "__main__":
    main()
