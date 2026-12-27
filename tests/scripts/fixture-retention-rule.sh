#!/usr/bin/env bash
# The fixture retention rule (#703 SRC-05, issue #587): keyed fixture
# prereleases are kept for at least 30 days, while the current main key, the
# frozen differential-fixtures-1 release, and every release named by a replay,
# evidence record, open issue or pull request stay protected. Deletion is a
# second, separately guarded mode that resolves origin/main and the release
# inventory fresh and aborts when either cannot be verified or the head moves.
#
# Runs entirely in a sandbox: no VM, no network, no real release.
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

python3 - "$REPO" <<'PY' || exit 1
import hashlib
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

repo = Path(sys.argv[1])
selector = repo / "scripts/fixture-retention.py"
fails = []


def check(condition, message):
    if not condition:
        fails.append(message)


if not selector.is_file():
    print("FAIL  scripts/fixture-retention.py is missing", file=sys.stderr)
    sys.exit(1)

REAL_GIT = shutil.which("git")
PYTHON = sys.executable
NOW = "2026-12-27T12:00:00Z"
CUTOFF = "2026-11-27T12:00:00Z"
CURRENT_KEY = "0123456789abcdef" + "0" * 48
CURRENT_TAG = "fixtures-0123456789abcdef"


def digest(tag):
    return "sha256:" + hashlib.sha256(tag.encode()).hexdigest()


def release(tag, published, draft=False, prerelease=True, size=100):
    return {
        "id": abs(hash(tag)) % 100000000,
        "tag_name": tag,
        "draft": draft,
        "prerelease": prerelease,
        "published_at": published,
        "assets": [
            {"name": "fixtures.tar.gz", "size": size, "digest": digest(tag)},
            {
                "name": "fixture-key-manifest.txt",
                "size": 7,
                "digest": digest(tag + ":manifest"),
            },
        ],
    }


class Sandbox:
    def __init__(self, releases, issues=None, comments=None, key=CURRENT_KEY):
        self.root = Path(tempfile.mkdtemp(prefix="fixture-retention."))
        self.origin = self.root / "origin.git"
        self.work = self.root / "work"
        self.state = self.root / "state"
        self.state.mkdir()
        self.log = self.root / "gh.log"
        self.git_log = self.root / "git.log"
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.releases = releases
        self.issues = issues or []
        self.comments = comments or []
        self.key = key
        self.write_state()
        subprocess.run(
            [REAL_GIT, "init", "--bare", "-b", "main", str(self.origin)],
            check=True,
            capture_output=True,
        )
        subprocess.run(
            [REAL_GIT, "init", "-b", "main", str(self.work)],
            check=True,
            capture_output=True,
        )
        for key_name, value in (
            ("user.name", "Fixture Test"),
            ("user.email", "fixture-test@example.invalid"),
        ):
            subprocess.run(
                [REAL_GIT, "-C", str(self.work), "config", key_name, value],
                check=True,
            )
        (self.work / "scripts").mkdir()
        (self.work / "docs").mkdir()
        (self.work / "scripts/fixture-key.sh").write_text(
            """#!/usr/bin/env bash
set -euo pipefail
if [ "${TEST_FIXTURE_KEY_FAIL:-}" = 1 ]; then
    echo 'fixture-key: test failure' >&2
    exit 1
fi
printf '%s\\n' "${TEST_FIXTURE_KEY:-__KEY__}"
""".replace("__KEY__", key)
        )
        (self.work / "docs/clean-room.md").write_text(
            "Evidence records `fixtures-2222222222222222` in prose.\n"
        )
        subprocess.run(
            [REAL_GIT, "-C", str(self.work), "add", "scripts/fixture-key.sh", "docs/clean-room.md"],
            check=True,
        )
        subprocess.run(
            [REAL_GIT, "-C", str(self.work), "commit", "-m", "fixture sandbox"],
            check=True,
            capture_output=True,
        )
        subprocess.run(
            [REAL_GIT, "-C", str(self.work), "remote", "add", "origin", str(self.origin)],
            check=True,
        )
        subprocess.run(
            [REAL_GIT, "-C", str(self.work), "push", "origin", "main"],
            check=True,
            capture_output=True,
        )
        self.main_sha = subprocess.check_output(
            [REAL_GIT, "-C", str(self.work), "rev-parse", "HEAD"], text=True
        ).strip()
        shutil.copy2(selector, self.work / "scripts/fixture-retention.py")
        shutil.copy2(repo / "scripts/bounded_output.py", self.work / "scripts/bounded_output.py")
        self.gh = self.bin / "gh"
        self.gh.write_text(
            """#!/usr/bin/env bash
set -euo pipefail
printf '%s\\n' "$*" >> "$GH_LOG"
if [ "${1:-}" = api ]; then
    url="${2:-}"
    case "$url" in
        repos/owner/repo/releases*)
            if [ "${GH_FAIL:-}" = releases ]; then
                echo "inventory failed" >&2
                exit 7
            fi
            cat "$GH_STATE/releases.json" ;;
        repos/owner/repo/issues\\?state=all*)
            if [ "${GH_FAIL:-}" = issues ]; then
                echo "issues failed" >&2
                exit 8
            fi
            cat "$GH_STATE/issues.json" ;;
        repos/owner/repo/issues/comments*)
            if [ "${GH_FAIL:-}" = comments ]; then
                echo "comments failed" >&2
                exit 9
            fi
            cat "$GH_STATE/comments.json" ;;
        *) echo "unexpected gh api url: $url" >&2; exit 2 ;;
    esac
elif [ "${1:-}" = release ] && [ "${2:-}" = delete ]; then
    tag="${3:-}"
    if [ "${GH_FAIL_DELETE:-}" = "$tag" ]; then
        echo "delete failed for $tag" >&2
        exit 3
    fi
    "$PYTHON" - "$GH_STATE/releases.json" "$tag" <<'DELETE_PY'
import json, sys
path, tag = sys.argv[1], sys.argv[2]
values = json.load(open(path))
kept = [r for r in values if r.get("tag_name") != tag]
if len(kept) == len(values):
    raise SystemExit("tag not in inventory: " + tag)
json.dump(kept, open(path, "w"))
DELETE_PY
else
    echo "unexpected gh command: $*" >&2
    exit 2
fi
"""
        )
        self.gh.chmod(0o755)

    def write_state(self):
        (self.state / "releases.json").write_text(json.dumps(self.releases))
        (self.state / "issues.json").write_text(json.dumps(self.issues))
        (self.state / "comments.json").write_text(json.dumps(self.comments))

    def env(self, extra=None):
        env = dict(
            os.environ,
            RETENTION_NOW=NOW,
            GITHUB_REPOSITORY="owner/repo",
            GH=str(self.gh),
            GH_LOG=str(self.log),
            GH_STATE=str(self.state),
            PYTHON=PYTHON,
            PATH=f"{self.bin}:{os.environ['PATH']}",
        )
        if extra:
            env.update(extra)
        return env

    def run(self, *args, extra=None):
        return subprocess.run(
            [PYTHON, str(self.work / "scripts/fixture-retention.py"), *args],
            cwd=self.work,
            env=self.env(extra),
            capture_output=True,
            text=True,
            timeout=60,
        )

    def calls(self):
        return self.log.read_text() if self.log.exists() else ""

    def base_env(self):
        env = self.env()
        env["PYTHON"] = PYTHON
        return env

    def cleanup(self):
        shutil.rmtree(self.root, ignore_errors=True)


def parse_fields(line, kind):
    fields = {}
    for token in line.split()[1:]:
        if "=" in token:
            key, value = token.split("=", 1)
            fields[key] = value
    return fields


# --- Report mode: the rule itself --------------------------------------------
releases = [
    release(CURRENT_TAG, "2026-10-01T00:00:00Z"),                 # old current main key
    release("differential-fixtures-1", "2026-09-01T00:00:00Z"),   # old frozen release
    release("fixtures-1111111111111111", "2026-11-01T00:00:00Z"), # eligible
    release("fixtures-2222222222222222", "2026-11-01T00:00:00Z"), # named in repo file
    release("fixtures-3333333333333333", "2026-11-01T00:00:00Z"), # named in issue body
    release("fixtures-4444444444444444", "2026-11-01T00:00:00Z"), # named in issue comment
    release("fixtures-5555555555555555", "2026-11-01T00:00:00Z"), # named in PR body
    release("fixtures-6666666666666666", CUTOFF),                 # exactly 30 days old
    release("fixtures-7777777777777777", "2026-11-27T12:00:01Z"), # one second too young
    release("fixtures-8888888888888888", "2026-11-01T00:00:00Z", draft=True),
    release("fixtures-9999999999999999", "2026-11-01T00:00:00Z", prerelease=False),
    release("fixtures-1234", "2026-11-01T00:00:00Z"),
    release("fixtures-ABCDEF0123456789", "2026-11-01T00:00:00Z"),
    release("fixtures-0123456789abcdef0", "2026-11-01T00:00:00Z"),
    release("fixtures-0123456789abcdef-extra", "2026-11-01T00:00:00Z"),
    release("fixtures-0123456789abcde", "2026-11-01T00:00:00Z"),
    release("v0.5.0", "2026-11-01T00:00:00Z", prerelease=False),
]
issues = [
    {
        "number": 100,
        "state": "closed",
        "title": "evidence record",
        "body": "The release fixtures-3333333333333333 showed it.",
    },
    {
        "number": 102,
        "state": "open",
        "title": "a pull request",
        "body": "Uses fixtures-5555555555555555 for the replay.",
        "pull_request": {"url": "https://example.invalid/pr/102"},
    },
]
comments = [
    {
        "id": 200,
        "body": "Comment names fixtures-4444444444444444 too.",
        "issue_url": "https://api.github.com/repos/owner/repo/issues/101",
    }
]
sandbox = Sandbox(releases, issues, comments)
try:
    result = sandbox.run()
    check(result.returncode == 0,
          f"report mode failed: status={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r}")
    lines = result.stdout.splitlines()
    by_tag = {}
    for line in lines:
        if line.startswith("fixture "):
            fields = parse_fields(line, "fixture")
            by_tag[fields.get("tag")] = fields
    check(f"main {sandbox.main_sha}" in lines, f"report does not name the fresh main commit: {lines}")
    check(f"key {CURRENT_KEY}" in lines, f"report does not name the verified key: {lines}")
    check(f"cutoff {CUTOFF}" in lines, f"report does not name the cutoff: {lines}")

    def expect_status(tag, status, reason_part=None):
        fields = by_tag.get(tag)
        if fields is None:
            fails.append(f"report has no row for {tag}")
            return
        check(fields.get("status") == status,
              f"{tag}: expected status {status}, got {fields.get('status')}")
        if reason_part is not None:
            check(reason_part in fields.get("reason", ""),
                  f"{tag}: expected reason containing {reason_part!r}, got {fields.get('reason')!r}")

    expect_status(CURRENT_TAG, "protected", "current-main")
    expect_status("differential-fixtures-1", "protected", "frozen")
    expect_status("fixtures-1111111111111111", "candidate")
    expect_status("fixtures-6666666666666666", "candidate")
    expect_status("fixtures-2222222222222222", "protected", "docs/clean-room.md")
    expect_status("fixtures-3333333333333333", "protected", "issue#100")
    expect_status("fixtures-4444444444444444", "protected", "comment#200")
    expect_status("fixtures-5555555555555555", "protected", "pr#102")
    expect_status("fixtures-7777777777777777", "protected", "younger-than-30-days")
    for tag, reason in (
        ("fixtures-8888888888888888", "draft"),
        ("fixtures-9999999999999999", "not-prerelease"),
        ("fixtures-1234", "not-keyed-fixture"),
        ("fixtures-ABCDEF0123456789", "not-keyed-fixture"),
        ("fixtures-0123456789abcdef0", "not-keyed-fixture"),
        ("fixtures-0123456789abcdef-extra", "not-keyed-fixture"),
        ("fixtures-0123456789abcde", "not-keyed-fixture"),
        ("v0.5.0", "not-prerelease"),
    ):
        expect_status(tag, "ignored", reason)
    candidates = sorted(tag for tag, f in by_tag.items() if f.get("status") == "candidate")
    check(candidates == ["fixtures-1111111111111111", "fixtures-6666666666666666"],
          f"candidate set is wrong: {candidates}")
    summary = [line for line in lines if line.startswith("summary ")]
    check(len(summary) == 1, f"report must end with one summary line: {summary}")
    if summary:
        fields = parse_fields(summary[0], "summary")
        check(fields.get("candidates") == "2", f"summary candidate count wrong: {fields}")
        check(fields.get("candidate_bytes") == "214", f"summary candidate bytes wrong: {fields}")
    check("release delete" not in sandbox.calls(),
          f"report-only mode must not delete a release: {sandbox.calls()}")

    protected_explicit = sandbox.run("--protect", "fixtures-1111111111111111")
    check(protected_explicit.returncode == 0,
          f"--protect run failed: {protected_explicit.stderr!r}")
    explicit_rows = [
        parse_fields(line, "fixture")
        for line in protected_explicit.stdout.splitlines()
        if line.startswith("fixture ")
    ]
    explicit = [r for r in explicit_rows if r.get("tag") == "fixtures-1111111111111111"]
    check(explicit and explicit[0].get("status") == "protected" and "explicit" in explicit[0].get("reason", ""),
          f"--protect did not protect its named release: {explicit}")

    bad_key = sandbox.run(extra={"TEST_FIXTURE_KEY": "not-a-key"})
    check(bad_key.returncode != 0, "report accepted a malformed fixture key")
    check("fixture key" in bad_key.stderr.lower(), f"bad key error is not named: {bad_key.stderr!r}")

    key_failed = sandbox.run(extra={"TEST_FIXTURE_KEY_FAIL": "1"})
    check(key_failed.returncode != 0, "report accepted a failing fixture-key command")
    check("fixture-key" in key_failed.stderr, f"fixture-key failure is not named: {key_failed.stderr!r}")

    inventory_failed = sandbox.run(extra={"GH_FAIL": "releases"})
    check(inventory_failed.returncode != 0, "report accepted a failed release inventory call")
    check("release inventory" in inventory_failed.stderr, f"inventory failure is not named: {inventory_failed.stderr!r}")

    # Malformed and duplicate inventories are refused rather than treated as empty.
    for bad_name, bad_releases in (
        ("object", {"tag_name": "x"}),
        ("missing-tag", [{"draft": False, "prerelease": True, "published_at": "2026-01-01T00:00:00Z", "assets": []}]),
        ("duplicate", [release("fixtures-1111111111111111", "2026-10-01T00:00:00Z"),
                       release("fixtures-1111111111111111", "2026-10-01T00:00:00Z")]),
        ("bad-date", [release("fixtures-1111111111111111", "not-a-date")]),
    ):
        other = Sandbox(bad_releases)
        try:
            malformed = other.run()
            check(malformed.returncode != 0, f"malformed {bad_name} inventory was accepted")
            check("inventory" in malformed.stderr.lower(),
                  f"malformed {bad_name} error is not named: {malformed.stderr!r}")
            check("release delete" not in other.calls(),
                  f"malformed {bad_name} inventory deleted something")
        finally:
            other.cleanup()

    issues_failed = sandbox.run(extra={"GH_FAIL": "issues"})
    check(issues_failed.returncode != 0, "report accepted a failed issue-reference scan")
    check("reference" in issues_failed.stderr.lower() or "issue" in issues_failed.stderr.lower(),
          f"issue scan failure is not named: {issues_failed.stderr!r}")

    # --- Delete mode: report first is not enough; the guard is in the mode ----
    delete_releases = [
        release(CURRENT_TAG, "2026-10-01T00:00:00Z"),
        release("differential-fixtures-1", "2026-09-01T00:00:00Z"),
        release("fixtures-1111111111111111", "2026-11-01T00:00:00Z"),
        release("fixtures-6666666666666666", CUTOFF),
        release("fixtures-2222222222222222", "2026-11-01T00:00:00Z"),
    ]
    delete_box = Sandbox(delete_releases)
    try:
        result = delete_box.run("--delete", "--expect-main", delete_box.main_sha)
        check(result.returncode == 0,
              f"delete mode failed: status={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r}")
        called_tags = []
        for line in delete_box.calls().splitlines():
            if line.startswith("release delete "):
                called_tags.append(line.split()[2])
        check(sorted(called_tags) == ["fixtures-1111111111111111", "fixtures-6666666666666666"],
              f"delete mode touched the wrong releases: {called_tags}")
        check("--yes" in delete_box.calls() and "--cleanup-tag" in delete_box.calls(),
              f"delete did not confirm and clean up its tag: {delete_box.calls()}")
        deleted_lines = [line for line in result.stdout.splitlines() if line.startswith("deleted ")]
        check(len(deleted_lines) == 2, f"delete did not record each deleted release: {deleted_lines}")
        for line in deleted_lines:
            fields = parse_fields(line, "deleted")
            tag = fields.get("tag", "")
            check(digest(tag) in fields.get("assets", ""),
                  f"deleted record does not carry the asset hash of {tag}: {line}")
        remaining = json.loads((delete_box.state / "releases.json").read_text())
        remaining_tags = {r["tag_name"] for r in remaining}
        check(CURRENT_TAG in remaining_tags and "differential-fixtures-1" in remaining_tags,
              f"protected releases were removed: {remaining_tags}")
        check("fixtures-1111111111111111" not in remaining_tags and
              "fixtures-6666666666666666" not in remaining_tags,
              f"candidates remain after delete: {remaining_tags}")

        # Expected main mismatch aborts before any deletion.
        mismatch = Sandbox(delete_releases)
        try:
            result = mismatch.run("--delete", "--expect-main", "f" * 40)
            check(result.returncode != 0, "--expect-main mismatch was accepted")
            check("moved" in result.stderr.lower() or "expect" in result.stderr.lower(),
                  f"expect-main mismatch is not named: {result.stderr!r}")
            check("release delete" not in mismatch.calls(), "expect-main mismatch deleted a release")
        finally:
            mismatch.cleanup()

        # A failed release delete names the command and status, and is not reported as success.
        failed_delete = Sandbox(delete_releases)
        try:
            result = failed_delete.run(
                "--delete",
                extra={"GH_FAIL_DELETE": "fixtures-1111111111111111"},
            )
            check(result.returncode != 0, "failed gh release delete was accepted")
            check("gh release delete" in result.stderr, f"failed delete does not name the command: {result.stderr!r}")
            check("3" in result.stderr, f"failed delete does not name the status: {result.stderr!r}")
        finally:
            failed_delete.cleanup()

        # The head moving during the run aborts deletion before the first delete.
        moved = Sandbox(delete_releases)
        try:
            moved_commit = subprocess.check_output(
                [REAL_GIT, "-C", str(moved.work), "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "moved"],
                text=True,
            ).strip()
            real_git = moved.bin / "real-git"
            real_git.write_text(
                f"#!/usr/bin/env bash\nexec {shlex.quote(REAL_GIT)} \"$@\"\n"
            )
            real_git.chmod(0o755)
            count_file = moved.root / "fetch-count"
            wrapper = moved.bin / "git"
            wrapper.write_text(
                f"""#!/usr/bin/env bash
set -euo pipefail
printf '%s\\n' "$*" >> {shlex.quote(str(moved.git_log))}
if [[ " $* " == *" fetch "* ]]; then
    n=0
    [ -f {shlex.quote(str(count_file))} ] && n="$(cat {shlex.quote(str(count_file))})"
    n=$((n + 1))
    printf '%s\\n' "$n" > {shlex.quote(str(count_file))}
    if [ "$n" = 2 ]; then
        {shlex.quote(str(real_git))} -C {shlex.quote(str(moved.work))} update-ref refs/remotes/origin/main {moved_commit}
        exit 0
    fi
fi
exec {shlex.quote(str(real_git))} "$@"
"""
            )
            wrapper.chmod(0o755)
            result = moved.run("--delete", extra={"PATH": f"{moved.bin}:{os.environ['PATH']}"})
            check(result.returncode != 0, "delete accepted origin/main moving during the run")
            check("moved" in result.stderr.lower(), f"moved head is not named: {result.stderr!r}")
            check("release delete" not in moved.calls(),
                  f"head moved but a release was still deleted: {moved.calls()}")
        finally:
            moved.cleanup()
    finally:
        delete_box.cleanup()
finally:
    sandbox.cleanup()

if fails:
    for line in fails:
        print(f"FAIL  {line}", file=sys.stderr)
    sys.exit(1)
print("PASS  fixture retention rule, exclusions, inventory safety and protected deletion")
PY
echo "fixture-retention-rule: all checks passed"
