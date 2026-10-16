"""Resolve available CI fixtures once; explicit replay pins never fall back."""

import argparse
import json
import re
import subprocess
import sys
from datetime import datetime, timezone

INVENTORY_LIMIT = 100
PRODUCER_LIMIT = 20


class FixtureSourceError(ValueError):
    pass


def gh_api(endpoint):
    result = subprocess.run(
        ["gh", "api", endpoint], capture_output=True, text=True, timeout=30, check=True
    )
    return json.loads(result.stdout)


def available(artifact, now):
    if artifact.get("name") != "fixtures" or artifact.get("expired") is not False:
        return False
    try:
        expires = datetime.fromisoformat(artifact["expires_at"].replace("Z", "+00:00"))
        return expires > now and bool(
            re.fullmatch(r"sha256:[0-9a-f]{64}", artifact.get("digest", ""))
        )
    except (KeyError, TypeError, ValueError):
        return False


def resolve(repository, run="", digest="", *, api=gh_api, now=None):
    now = now or datetime.now(timezone.utc)
    prefix = f"repos/{repository}/actions"
    if digest and not run:
        raise FixtureSourceError("fixture_digest requires an explicit fixture_run")
    if run:
        if not re.fullmatch(r"[0-9]+", str(run)):
            raise FixtureSourceError(f"invalid explicit fixture_run: {run}")
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise FixtureSourceError(
                f"explicit fixture_run {run} requires fixture_digest sha256:..."
            )
        artifacts = api(f"{prefix}/runs/{run}/artifacts?per_page={INVENTORY_LIMIT}")[
            "artifacts"
        ]
        named = [a for a in artifacts if a.get("name") == "fixtures"]
        if len(named) != 1:
            raise FixtureSourceError(
                f"explicit fixture_run {run}: expected one fixtures artifact, found {len(named)}; no fallback"
            )
        artifact = named[0]
        if not available(artifact, now):
            raise FixtureSourceError(
                f"explicit fixture_run {run}: fixtures artifact {artifact['id']} is expired or unavailable; no fallback"
            )
        if artifact["digest"] != digest:
            raise FixtureSourceError(
                f"explicit fixture_run {run}: artifact {artifact['id']} digest {artifact['digest']} differs from {digest}; no fallback"
            )
        return {"run": int(run), "artifact_id": artifact["id"], "digest": digest}

    workflow = api(f"{prefix}/workflows/ci.yml")["id"]
    artifacts = api(f"{prefix}/artifacts?name=fixtures&per_page={INVENTORY_LIMIT}")[
        "artifacts"
    ]
    checked = set()
    for artifact in sorted(artifacts, key=lambda a: a["id"], reverse=True):
        producer = artifact.get("workflow_run") or {}
        if not available(artifact, now) or producer.get("head_branch") != "main":
            continue
        run_id = producer.get("id")
        if not run_id or run_id in checked:
            continue
        if len(checked) == PRODUCER_LIMIT:
            break
        checked.add(run_id)
        source = api(f"{prefix}/runs/{run_id}")
        if (
            source.get("workflow_id") == workflow
            and source.get("head_branch") == "main"
            and source.get("event") in ("push", "workflow_dispatch", "schedule")
            and source.get("status") == "completed"
            and source.get("conclusion") == "success"
        ):
            return {
                "run": run_id,
                "artifact_id": artifact["id"],
                "digest": artifact["digest"],
            }
    raise FixtureSourceError(
        f"no available fixtures artifact from an eligible completed successful ci.yml main producer "
        f"in the newest {INVENTORY_LIMIT} fixtures artifacts (checked {len(checked)} producers, "
        f"limit {PRODUCER_LIMIT}); run ci.yml on main with workflow_dispatch to produce fixtures"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--run", default="")
    parser.add_argument("--digest", default="")
    args = parser.parse_args()
    try:
        print(json.dumps(resolve(args.repo, args.run, args.digest)))
    except (
        FixtureSourceError,
        subprocess.SubprocessError,
        KeyError,
        ValueError,
    ) as error:
        print(f"fixture-source: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
