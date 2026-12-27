#!/usr/bin/env python3
"""fixture-retention.py: retire old keyed fixture prereleases by the stated rule.

The rule (#703 FIXTURES-REPLAY-SRC-05, issue #587; owner-approved 2026-12-27):

- Keep keyed fixture prereleases for at least 30 days.
- Always protect the current main fixture key, the frozen differential-fixtures-1
  release, and every release named by an active replay, evidence record, open
  issue, or pull request.
- Candidates are published prereleases whose tag matches exactly
  ^fixtures-[0-9a-f]{16}$ and whose publication is at least 30 days old.

Report mode is the default and never deletes anything.  Delete mode resolves
the fixture key from a fresh origin/main, verifies the release inventory and
references, re-checks all of them from a fresh origin/main immediately before
any deletion, aborts if origin/main moved or a candidate changed, deletes only
the verified candidates, and verifies the deletions against a fresh inventory.
Every deleted release is recorded with its tag, publication time, asset sizes
and asset digests (hashes).

Environment overrides for tests:
  GH                    gh binary (default: gh)
  GIT                   git binary (default: git)
  GITHUB_REPOSITORY     owner/repo (default: antimatter-studios/rust-fs-bcachefs)
  RETENTION_NOW         ISO-8601 UTC "now" for age boundaries
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timedelta, timezone
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
REPO = os.environ.get("GITHUB_REPOSITORY") or "antimatter-studios/rust-fs-bcachefs"
GH = os.environ.get("GH", "gh")
GIT = os.environ.get("GIT", "git")
CANDIDATE_RE = re.compile(r"^fixtures-[0-9a-f]{16}$")
TAG_TOKEN_RE = re.compile(r"(?<![0-9a-fA-F])fixtures-[0-9a-f]{16}(?![0-9a-fA-F])")
SHA40_RE = re.compile(r"^[0-9a-f]{40}$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
FROZEN_TAG = "differential-fixtures-1"
KEEP_DAYS = 30
PER_PAGE = 100
MAX_PAGES = 1000


def die(message: str) -> None:
    print(f"fixture-retention: {message}", file=sys.stderr)
    raise SystemExit(1)


def run(
    command: list[str],
    *,
    env: dict[str, str] | None = None,
    cwd: str | None = None,
    input_bytes: bytes | None = None,
    binary: bool = False,
) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            command,
            env=env,
            cwd=cwd,
            input=input_bytes,
            capture_output=True,
            text=not binary,
        )
    except OSError as error:
        die(f"{' '.join(command[:3])} could not run: {error}")


def api_list(path: str, what: str) -> list:
    """Read every page of a GitHub API list, refusing any unverified answer."""
    items: list = []
    page = 1
    while True:
        separator = "&" if "?" in path else "?"
        url = f"{path}{separator}per_page={PER_PAGE}&page={page}"
        result = run([GH, "api", url])
        if result.returncode != 0:
            detail = result.stderr.strip()
            die(
                f"cannot read {what}: gh api {path} failed with status "
                f"{result.returncode}: {detail}"
            )
        if not result.stdout.strip():
            die(f"cannot read {what}: gh api {path} returned no JSON")
        try:
            data = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            die(f"cannot read {what}: gh api {path} returned invalid JSON: {error}")
        if not isinstance(data, list):
            die(
                f"cannot read {what}: gh api {path} returned "
                f"{type(data).__name__}, not a JSON list"
            )
        items.extend(data)
        if len(data) < PER_PAGE:
            break
        page += 1
        if page > MAX_PAGES:
            die(f"cannot read {what}: gh api {path} exceeded {MAX_PAGES} pages")
    return items


def parse_time(value: str, what: str, tag: str) -> datetime:
    if not isinstance(value, str) or not value:
        die(f"cannot verify release inventory: {tag} has no {what}")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        die(f"cannot verify release inventory: {tag} has invalid {what} {value!r}")
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def load_inventory() -> list[dict]:
    raw = api_list(f"repos/{REPO}/releases", "release inventory")
    releases: list[dict] = []
    seen: set[str] = set()
    for item in raw:
        if not isinstance(item, dict):
            die("cannot verify release inventory: a release entry is not an object")
        tag = item.get("tag_name")
        if not isinstance(tag, str) or not tag:
            die("cannot verify release inventory: a release entry has no tag_name")
        if tag in seen:
            die(f"cannot verify release inventory: duplicate release tag {tag}")
        seen.add(tag)
        draft = item.get("draft")
        prerelease = item.get("prerelease")
        release_id = item.get("id")
        if not isinstance(draft, bool) or not isinstance(prerelease, bool):
            die(f"cannot verify release inventory: {tag} has no boolean draft/prerelease flag")
        if not isinstance(release_id, int):
            die(f"cannot verify release inventory: {tag} has no numeric release id")
        published_raw = item.get("published_at")
        if draft:
            published = None
        else:
            published = parse_time(published_raw, "published_at", tag)
        assets_raw = item.get("assets")
        if not isinstance(assets_raw, list):
            die(f"cannot verify release inventory: {tag} has no asset list")
        assets: list[dict] = []
        for asset in assets_raw:
            if not isinstance(asset, dict):
                die(f"cannot verify release inventory: {tag} has a malformed asset")
            name = asset.get("name")
            size = asset.get("size")
            digest = asset.get("digest")
            if not isinstance(name, str) or not name:
                die(f"cannot verify release inventory: {tag} has an asset without a name")
            if not isinstance(size, int) or size < 0:
                die(f"cannot verify release inventory: {tag} asset {name} has no valid size")
            if digest is not None and not isinstance(digest, str):
                die(f"cannot verify release inventory: {tag} asset {name} has an invalid digest")
            assets.append({"name": name, "size": size, "digest": digest})
        releases.append(
            {
                "id": release_id,
                "tag": tag,
                "draft": draft,
                "prerelease": prerelease,
                "published_raw": published_raw,
                "published": published,
                "assets": assets,
                "bytes": sum(asset["size"] for asset in assets),
            }
        )
    return releases


def fetch_origin_main() -> str:
    fetch = run(
        [
            GIT,
            "-C",
            str(REPO_ROOT),
            "fetch",
            "--no-tags",
            "origin",
            "+refs/heads/main:refs/remotes/origin/main",
        ]
    )
    if fetch.returncode != 0:
        die(
            "cannot fetch origin/main: git fetch failed with status "
            f"{fetch.returncode}: {fetch.stderr.strip()}"
        )
    rev = run(
        [
            GIT,
            "-C",
            str(REPO_ROOT),
            "rev-parse",
            "--verify",
            "refs/remotes/origin/main^{commit}",
        ]
    )
    if rev.returncode != 0:
        die(
            "cannot resolve origin/main: git rev-parse failed with status "
            f"{rev.returncode}: {rev.stderr.strip()}"
        )
    sha = rev.stdout.strip()
    if not SHA40_RE.fullmatch(sha):
        die(f"cannot verify origin/main commit: rev-parse returned {sha!r}")
    return sha


def resolve_fixture_key(main_sha: str) -> str:
    """Resolve the key with the fixture-key.sh of origin/main itself."""
    temp = Path(tempfile.mkdtemp(prefix="fixture-retention-key."))
    try:
        archive = run([GIT, "-C", str(REPO_ROOT), "archive", main_sha, "scripts"], binary=True)
        if archive.returncode != 0:
            die(
                "cannot verify fixture key of origin/main: git archive failed with "
                f"status {archive.returncode}: {archive.stderr.decode(errors='replace').strip()}"
            )
        extract = run(["tar", "-x", "-C", str(temp)], input_bytes=archive.stdout, binary=True)
        if extract.returncode != 0:
            die(
                "cannot verify fixture key of origin/main: tar failed with status "
                f"{extract.returncode}: {extract.stderr.strip()}"
            )
        script = temp / "scripts/fixture-key.sh"
        if not script.is_file():
            die("cannot verify fixture key of origin/main: scripts/fixture-key.sh is missing")
        git_dir_result = run(
            [GIT, "-C", str(REPO_ROOT), "rev-parse", "--absolute-git-dir"]
        )
        if git_dir_result.returncode != 0:
            die(
                "cannot verify fixture key of origin/main: cannot locate git directory: "
                f"{git_dir_result.stderr.strip()}"
            )
        env = os.environ.copy()
        env["GIT_DIR"] = git_dir_result.stdout.strip()
        result = run(
            ["bash", str(script), main_sha],
            env=env,
            cwd=str(temp),
        )
        if result.returncode != 0:
            die(
                "cannot verify fixture key of origin/main: fixture-key.sh failed with "
                f"status {result.returncode}: {result.stderr.strip()}"
            )
        key = result.stdout.strip()
        if not SHA256_RE.fullmatch(key):
            die(
                "cannot verify fixture key of origin/main: fixture-key.sh returned "
                f"invalid key {key!r}"
            )
        return key
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def scan_references(main_sha: str) -> dict[str, set[str]]:
    """Every release tag named by a tracked file or an issue/PR record."""
    references: dict[str, set[str]] = {}

    def remember(text: str, reason: str) -> None:
        for tag in TAG_TOKEN_RE.findall(text):
            references.setdefault(tag, set()).add(reason)

    grep = run(
        [
            GIT,
            "-C",
            str(REPO_ROOT),
            "grep",
            "-I",
            "-n",
            "-E",
            "fixtures-[0-9a-f]{16}",
            main_sha,
            "--",
        ]
    )
    if grep.returncode == 0:
        for line in grep.stdout.splitlines():
            prefix = f"{main_sha}:"
            if line.startswith(prefix):
                rest = line[len(prefix):]
                path = rest.split(":", 1)[0]
            else:
                path = "origin/main"
            remember(line, f"file:{path}")
    elif grep.returncode != 1:
        die(
            "cannot verify tracked fixture references at origin/main: git grep failed "
            f"with status {grep.returncode}: {grep.stderr.strip()}"
        )

    issues = api_list(
        f"repos/{REPO}/issues?state=all",
        "issue and pull request references",
    )
    for item in issues:
        if not isinstance(item, dict):
            die("cannot verify issue and pull request references: malformed record")
        number = item.get("number")
        if not isinstance(number, int):
            die("cannot verify issue and pull request references: record has no number")
        kind = "pr" if item.get("pull_request") else "issue"
        text = "\n".join(
            str(part)
            for part in (item.get("title") or "", item.get("body") or "")
            if part
        )
        remember(text, f"{kind}#{number}")

    comments = api_list(
        f"repos/{REPO}/issues/comments",
        "issue and pull request comment references",
    )
    for comment in comments:
        if not isinstance(comment, dict):
            die("cannot verify issue and pull request comment references: malformed record")
        comment_id = comment.get("id")
        if not isinstance(comment_id, int):
            die("cannot verify issue and pull request comment references: comment has no id")
        remember(str(comment.get("body") or ""), f"comment#{comment_id}")

    return references


def classify(
    releases: list[dict],
    *,
    current_tag: str,
    cutoff: datetime,
    references: dict[str, set[str]],
    explicit_protect: set[str],
) -> list[dict]:
    rows: list[dict] = []
    for release in releases:
        tag = release["tag"]
        guard_reasons: list[str] = []
        if tag == current_tag:
            guard_reasons.append("current-main")
        if tag == FROZEN_TAG:
            guard_reasons.append("frozen")
        if tag in explicit_protect:
            guard_reasons.append("explicit")
        if tag in references:
            guard_reasons.extend(sorted(references[tag]))
        if guard_reasons:
            status = "protected"
            reasons = guard_reasons
        elif release["draft"]:
            status = "ignored"
            reasons = ["draft"]
        elif not release["prerelease"]:
            status = "ignored"
            reasons = ["not-prerelease"]
        elif not CANDIDATE_RE.fullmatch(tag):
            status = "ignored"
            reasons = ["not-keyed-fixture"]
        elif release["published"] is None:
            status = "ignored"
            reasons = ["draft"]
        elif release["published"] > cutoff:
            status = "protected"
            reasons = ["younger-than-30-days"]
        else:
            status = "candidate"
            reasons = ["eligible"]
        rows.append({"release": release, "status": status, "reasons": reasons})
    rows.sort(key=lambda row: row["release"]["tag"])
    return rows


def assets_text(release: dict) -> str:
    return ",".join(
        f"{asset['name']}:{asset['size']}:{asset['digest'] or '-'}"
        for asset in release["assets"]
    )


def report_lines(rows: list[dict], *, main_sha: str, key: str, cutoff: datetime, current_tag: str) -> list[str]:
    lines = [
        f"main {main_sha}",
        f"key {key}",
        f"cutoff {cutoff.strftime('%Y-%m-%dT%H:%M:%SZ')}",
        f"current {current_tag}",
    ]
    for row in rows:
        release = row["release"]
        lines.append(
            f"fixture status={row['status']} tag={release['tag']} "
            f"reason={','.join(row['reasons'])} "
            f"published={release['published_raw'] or '-'} bytes={release['bytes']} "
            f"assets={assets_text(release)}"
        )
    protected = sum(1 for row in rows if row["status"] == "protected")
    ignored = sum(1 for row in rows if row["status"] == "ignored")
    candidates = [row for row in rows if row["status"] == "candidate"]
    candidate_bytes = sum(row["release"]["bytes"] for row in candidates)
    lines.append(
        f"summary total={len(rows)} protected={protected} ignored={ignored} "
        f"candidates={len(candidates)} candidate_bytes={candidate_bytes}"
    )
    return lines


def snapshot(
    *,
    expect_main: str | None,
    explicit_protect: set[str],
    cutoff: datetime,
) -> dict:
    main_sha = fetch_origin_main()
    if expect_main is not None and main_sha != expect_main:
        die(
            "origin/main moved or does not match --expect-main: expected "
            f"{expect_main}, got {main_sha}"
        )
    key = resolve_fixture_key(main_sha)
    current_tag = f"fixtures-{key[:16]}"
    releases = load_inventory()
    references = scan_references(main_sha)
    rows = classify(
        releases,
        current_tag=current_tag,
        cutoff=cutoff,
        references=references,
        explicit_protect=explicit_protect,
    )
    return {
        "main": main_sha,
        "key": key,
        "current_tag": current_tag,
        "releases": releases,
        "rows": rows,
    }


def candidate_signature(rows: list[dict]) -> list[tuple]:
    return [
        (
            row["release"]["tag"],
            row["release"]["id"],
            row["release"]["published_raw"],
            tuple(
                (asset["name"], asset["size"], asset["digest"])
                for asset in row["release"]["assets"]
            ),
        )
        for row in rows
        if row["status"] == "candidate"
    ]


def parse_args(argv: list[str]) -> tuple[str, str | None, set[str]]:
    mode = "report"
    expect_main: str | None = None
    explicit_protect: set[str] = set()
    index = 0
    while index < len(argv):
        arg = argv[index]
        if arg in ("report", "--report"):
            mode = "report"
        elif arg in ("delete", "--delete"):
            mode = "delete"
        elif arg == "--expect-main":
            index += 1
            if index >= len(argv):
                die("--expect-main needs a commit")
            expect_main = argv[index]
        elif arg.startswith("--expect-main="):
            expect_main = arg.split("=", 1)[1]
        elif arg == "--protect":
            index += 1
            if index >= len(argv):
                die("--protect needs a release tag")
            explicit_protect.add(argv[index])
        elif arg.startswith("--protect="):
            explicit_protect.add(arg.split("=", 1)[1])
        else:
            die(
                "usage: fixture-retention.py [report|delete] [--protect TAG] "
                "[--expect-main SHA]"
            )
        index += 1
    if expect_main is not None and not SHA40_RE.fullmatch(expect_main):
        die(f"--expect-main is not a 40-character commit SHA: {expect_main!r}")
    return mode, expect_main, explicit_protect


def main() -> None:
    mode, expect_main, explicit_protect = parse_args(sys.argv[1:])
    now_text = os.environ.get("RETENTION_NOW")
    if now_text:
        now = parse_time(now_text, "RETENTION_NOW", "environment")
    else:
        now = datetime.now(timezone.utc)
    cutoff = now - timedelta(days=KEEP_DAYS)

    first = snapshot(
        expect_main=expect_main,
        explicit_protect=explicit_protect,
        cutoff=cutoff,
    )

    if mode == "report":
        for line in report_lines(
            first["rows"],
            main_sha=first["main"],
            key=first["key"],
            cutoff=cutoff,
            current_tag=first["current_tag"],
        ):
            print(line)
        return

    # Delete mode: resolve and verify everything again from a fresh origin/main
    # immediately before any irreversible call.
    second = snapshot(
        expect_main=expect_main,
        explicit_protect=explicit_protect,
        cutoff=cutoff,
    )
    if second["main"] != first["main"]:
        die(
            "origin/main moved before deletion: "
            f"{first['main']} -> {second['main']}"
        )
    if second["key"] != first["key"]:
        die(
            "fixture key changed before deletion: "
            f"{first['key']} -> {second['key']}"
        )
    if candidate_signature(second["rows"]) != candidate_signature(first["rows"]):
        die("fixture retention selection changed before deletion")

    for line in report_lines(
        second["rows"],
        main_sha=second["main"],
        key=second["key"],
        cutoff=cutoff,
        current_tag=second["current_tag"],
    ):
        print(line)

    candidates = [row for row in second["rows"] if row["status"] == "candidate"]
    deleted: list[str] = []
    deleted_bytes = 0
    for row in candidates:
        release = row["release"]
        tag = release["tag"]
        result = run(
            [GH, "release", "delete", tag, "--repo", REPO, "--yes", "--cleanup-tag"]
        )
        if result.returncode != 0:
            die(
                f"gh release delete {tag} failed with status {result.returncode}: "
                f"{result.stderr.strip()}"
            )
        deleted.append(tag)
        deleted_bytes += release["bytes"]
        print(
            f"deleted tag={tag} published={release['published_raw']} "
            f"bytes={release['bytes']} assets={assets_text(release)}",
            flush=True,
        )

    remaining_releases = load_inventory()
    remaining = {release["tag"]: release for release in remaining_releases}
    for tag in deleted:
        if tag in remaining:
            die(f"cannot verify deletion: {tag} is still in the release inventory")
    candidate_tags = set(deleted)
    original_tags = {row["release"]["tag"] for row in second["rows"]}
    for tag in sorted(original_tags - candidate_tags):
        if tag not in remaining:
            die(
                f"cannot verify deletion: protected release {tag} is missing from "
                "the release inventory after deletion"
            )
    print(
        f"summary deleted={len(deleted)} deleted_bytes={deleted_bytes} "
        f"remaining={len(remaining)}"
    )


if __name__ == "__main__":
    main()
