"""CI regression controls for discovery and immutable fixture pins; no network."""

import copy
import importlib.util
import unittest
from datetime import datetime, timezone
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "fixture_source",
    Path(__file__).resolve().parents[1] / "scripts/resolve-differential-fixtures.py",
)
source = importlib.util.module_from_spec(spec)
spec.loader.exec_module(source)

REPO = "owner/repo"
PREFIX = f"repos/{REPO}/actions"
DIGEST = "sha256:" + "a" * 64
NOW = datetime(2026, 10, 16, tzinfo=timezone.utc)


def artifact(ident=2, run=20, **changes):
    value = {
        "id": ident,
        "name": "fixtures",
        "expired": False,
        "expires_at": "2026-10-23T00:00:00Z",
        "digest": DIGEST,
        "workflow_run": {"id": run, "head_branch": "main"},
    }
    value.update(changes)
    return value


def producer(**changes):
    value = {
        "workflow_id": 7,
        "head_branch": "main",
        "status": "completed",
        "conclusion": "success",
        "event": "workflow_dispatch",
    }
    value.update(changes)
    return value


class FixtureSource(unittest.TestCase):
    def resolve(self, artifacts, producers=None, run="", digest=""):
        self.calls = []
        routes = {
            f"{PREFIX}/workflows/ci.yml": {"id": 7},
            f"{PREFIX}/artifacts?name=fixtures&per_page=100": {"artifacts": artifacts},
        }
        routes.update({f"{PREFIX}/runs/{k}": v for k, v in (producers or {}).items()})
        if run:
            routes = {
                f"{PREFIX}/runs/{run}/artifacts?per_page=100": {"artifacts": artifacts}
            }

        def api(endpoint):
            self.calls.append(endpoint)
            self.assertIn(endpoint, routes, "unexpected discovery/fallback request")
            return copy.deepcopy(routes[endpoint])

        return source.resolve(REPO, run, digest, api=api, now=NOW)

    def test_absent_and_expired_artifacts_fail_by_name(self):
        for artifacts in (
            [],
            [artifact(expired=True)],
            [artifact(expires_at="2026-10-15T00:00:00Z")],
        ):
            with (
                self.subTest(artifacts=artifacts),
                self.assertRaisesRegex(
                    source.FixtureSourceError,
                    "no available fixtures artifact.*ci.yml main producer",
                ),
            ):
                self.resolve(artifacts)

    def test_available_completed_producer_is_selected_despite_newer_ineligible_runs(
        self,
    ):
        artifacts = [
            artifact(9, 90, expired=True),
            artifact(8, 80),
            artifact(7, 70),
            artifact(6, 60),
            artifact(5, 50),
            artifact(),
        ]
        producers = {
            80: producer(status="in_progress", conclusion=None),
            70: producer(conclusion="failure"),
            60: producer(workflow_id=8),
            50: producer(event="pull_request"),
            20: producer(),
        }
        self.assertEqual(
            self.resolve(artifacts, producers),
            {"run": 20, "artifact_id": 2, "digest": DIGEST},
        )
        self.assertNotIn(f"{PREFIX}/runs/90", self.calls)

    def test_explicit_pin_uses_only_its_run_and_preserves_digest(self):
        selected = artifact(workflow_run={"id": 20, "head_branch": "old-replay-branch"})
        self.assertEqual(
            self.resolve([selected], run="20", digest=DIGEST),
            {"run": 20, "artifact_id": 2, "digest": DIGEST},
        )
        self.assertEqual(self.calls, [f"{PREFIX}/runs/20/artifacts?per_page=100"])

    def test_explicit_absent_expired_or_changed_pin_never_discovers(self):
        for artifacts in (
            [],
            [artifact(expired=True)],
            [artifact(digest="sha256:" + "b" * 64)],
            [artifact(), artifact(3)],
        ):
            with (
                self.subTest(artifacts=artifacts),
                self.assertRaisesRegex(
                    source.FixtureSourceError, "explicit fixture_run 20:.*no fallback"
                ),
            ):
                self.resolve(artifacts, run="20", digest=DIGEST)
            self.assertEqual(self.calls, [f"{PREFIX}/runs/20/artifacts?per_page=100"])

    def test_incomplete_pins_fail_before_api_access(self):
        for run, digest in (("20", ""), ("", DIGEST), ("invalid", DIGEST)):
            with self.subTest(run=run), self.assertRaises(source.FixtureSourceError):
                self.resolve([], run=run, digest=digest)
            self.assertEqual(self.calls, [])

    def test_inventory_is_bounded_and_each_producer_is_read_once(self):
        artifacts = [artifact(i, i) for i in range(1, 31)]
        producers = {i: producer(conclusion="failure") for i in range(1, 31)}
        with self.assertRaisesRegex(
            source.FixtureSourceError, "checked 20 producers, limit 20"
        ):
            self.resolve(artifacts, producers)
        self.assertEqual(len(self.calls), 22)
        self.assertEqual(len(set(self.calls)), len(self.calls))


if __name__ == "__main__":
    unittest.main()
