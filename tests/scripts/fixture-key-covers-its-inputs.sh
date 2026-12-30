#!/usr/bin/env bash
# What a kept fixtures build answers for (#386). A merge queue run reuses a
# build while its fixture key is unchanged (scripts/fixture-key.sh), so a key
# that misses an input would test a change against fixtures it did not make.
#
# No VM, no network, no real release:
#   - the key's FILES hold everything the fixture build reaches: every script
#     from scripts/build-fixtures.sh on, the reference pin, the harness config,
#     and every source file reachable from the write verb. Each entry must be
#     needed, and removing any one fails this guard;
#   - a change to each input changes the key, and a change to a reader-only
#     file, a test or a doc does not;
#   - kept-fixtures.sh builds exactly when it says it does, and refuses bytes
#     that are not the recorded digest;
#   - the workflows ask for what the key cannot see: a tag, a release and a
#     nightly build fresh, and the nightly compares;
#   - fixtures-compare.py fails on what a reference change would look like.
#
#   bash tests/scripts/fixture-key-covers-its-inputs.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

python3 -c 'import yaml' 2>/dev/null || {
    echo "FAIL  the python3 yaml module is required (pip install pyyaml)" >&2
    exit 1
}

python3 - "$REPO" <<'PY' || exit 1
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

import yaml

repo = Path(sys.argv[1])
fails = []


def check(condition, message):
    if not condition:
        fails.append(message)


def run(*args, cwd=None, env=None):
    return subprocess.run(args, cwd=cwd, env=env, capture_output=True, text=True)


# --- What the fixture build reaches, found from the tree itself. -------------

# The file's own scripts, as its code runs them. Comments are not references,
# and $harness/scripts/ is the harness, whose ref the key holds.
SCRIPT = re.compile(r'(?:\$here|\$\{here\}|\$REPO|/repo)/(scripts/[\w./-]+)')


def script_closure(root, roots):
    seen, todo = set(), list(roots)
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        path = root / name
        if path.suffix not in (".sh", ".py"):
            continue
        for line in path.read_text().splitlines():
            if line.lstrip().startswith("#"):
                continue
            todo.extend(SCRIPT.findall(line))
    return seen


# The source the write verb reaches: `crate::x` and `fs_bcachefs::x` name a
# module of the library, `super::x` in the tools a module of the tools, and
# write.rs brings its three halves in by #[path].
WRITER_ROOTS = ["src/cli/main.rs", "src/cli/fs.rs", "src/cli/fs_write.rs", "src/lib.rs", "src/write.rs"]


def source_closure(root):
    seen, todo = set(), list(WRITER_ROOTS)
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        path = root / name
        if not path.is_file():
            continue
        text = "\n".join(l.split("//")[0] for l in path.read_text().splitlines())
        found = [f"src/{m}.rs" for m in re.findall(r"\b(?:crate|fs_bcachefs)::([a-z_]+)", text)]
        found += [f"src/{m}" for m in re.findall(r'#\[path = "([\w.]+)"\]', text)]
        if name.startswith("src/cli/"):
            found += [f"src/cli/{m}.rs" for m in re.findall(r"\bsuper::([a-z_]+)", text)]
        todo.extend(f for f in found if (root / f).is_file())
    return seen


def before_scripts(root, task):
    """The `before:` commands a task runs first, as script paths."""
    data = yaml.safe_load((root / "chores.yml").read_text())
    task = data["tasks"].get(task) or {}
    found = []
    for command in task.get("before") or []:
        found.extend(re.findall(r"(scripts/[\w./-]+)", command))
    return found


def harness_setup(root):
    return re.findall(r'^script = "(scripts/[\w.-]+)"', (root / "fs-linux-test-harness.toml").read_text(), re.M)


def required(root):
    """Each input, with the reason it is one."""
    needed = {}
    roots = ["scripts/build-fixtures.sh"] + before_scripts(root, "fixtures")
    for name in sorted(script_closure(root, roots)):
        needed[name] = "the fixture build runs it"
    for name in harness_setup(root):
        needed[name] = "the harness's [setup] builds the reference tools with it"
    needed["fs-linux-test-harness.toml"] = "it configures the VM the fixtures are built in"
    for name in sorted(source_closure(root)):
        needed[name] = "the write verb reaches it"
    needed["Cargo.toml"] = "the writer's features and dependencies"
    needed["Cargo.lock"] = "the writer's dependency versions"
    needed["rust-toolchain.toml"] = "the compiler that builds the writer"
    return needed


def judge(files, needed):
    """Every disagreement between the key's FILES and what is needed."""
    problems = [f"{n} is not in the key: {why}" for n, why in needed.items() if n not in files]
    problems += [f"{n} is in the key and nothing reaches it" for n in files if n not in needed]
    return problems


files = run("bash", "scripts/fixture-key.sh", "--files", cwd=repo).stdout.split()
check(files, "fixture-key.sh --files printed nothing")
needed = required(repo)
for problem in judge(files, needed):
    check(False, problem)

# The controls: this guard fails when the key misses any one input.
for name in files:
    check(judge([f for f in files if f != name], needed),
          f"removing {name} from the key was not noticed")
check(judge(files + ["scripts/an-extra.sh"], needed), "an unneeded input was not noticed")

# Writer reach that must stay out, or every checker fix would rebuild: these are
# what the key leaves out on purpose, and they hold no writer code.
for name in ["src/check.rs", "src/capi.rs", "src/capi_write.rs", "src/cli/fsck.rs"]:
    check(name not in needed, f"{name} now reaches the writer's path, or the writer reaches it: decide if it belongs in the key")


with tempfile.TemporaryDirectory(prefix="fixture-key-guard-") as tmp:
    tree = Path(tmp) / "tree"
    tree.mkdir()
    extra = [
        "chores.yml", ".github/workflows/ci.yml", "scripts/fixture-key.sh", "scripts/kept-fixtures.sh",
        "scripts/fixtures-compare.py", "src/check.rs", "src/capi.rs", "README.md",
        "tests/oracle_kernel.rs", "docs/clean-room.md",
    ]
    for name in files + extra:
        target = tree / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(repo / name, target)
    scratch = Path(tmp) / "bin"
    scratch.mkdir()

    def git(*args):
        result = run("git", "-c", "user.name=guard", "-c", "user.email=guard@example.invalid",
                     "-c", "commit.gpgsign=false", *args, cwd=tree)
        assert result.returncode == 0, result.stdout + result.stderr
        return result.stdout.strip()

    def commit(message):
        # Plumbing: the guard's tree is scratch and must not run anyone's hooks.
        git("add", "-A")
        parent = run("git", "rev-parse", "--verify", "--quiet", "HEAD", cwd=tree).stdout.strip()
        made = git("commit-tree", git("write-tree"), "-m", message, *(["-p", parent] if parent else []))
        git("update-ref", "HEAD", made)
        return made

    git("init", "-q")
    base = commit("base")
    harness_sha = "1" * 40
    os.environ["LINUX_HARNESS_SHA"] = harness_sha
    # What the build resolved, so nothing here asks upstream.
    reference = "1.40.2+git20261222064108.bb3d65943e74"
    os.environ["REFERENCE_VERSION"] = reference

    def key(*args):
        result = run("bash", "scripts/fixture-key.sh", *args, cwd=tree)
        assert result.returncode == 0, result.stderr
        return result.stdout.strip()

    original = key()
    check(re.fullmatch(r"[0-9a-f]{64}", original), f"the key is not a sha256: {original}")

    def mutated(name, change, ask=True):
        """The key with `name` changed and committed; then back to base."""
        path = tree / name
        before = path.read_bytes()
        path.write_text(change(path.read_text()))
        commit("change")
        result = key()
        changed = run("bash", "scripts/fixture-key.sh", "--changed-from", base, cwd=tree).stdout.strip() if ask else None
        path.write_bytes(before)
        git("reset", "-q", "--hard", base)
        return result, changed

    # A new upstream version is a new build (#874, #897).
    check(f"REFERENCE_VERSION: {reference}" in key("--manifest").splitlines(),
          "the fixture manifest did not record the reference version")
    check(key("--reference-version") == reference, "the key does not say which reference it holds")
    os.environ["REFERENCE_VERSION"] = "1.40.3"
    check(key() != original, "a new reference version did not change the fixture key")
    os.environ["REFERENCE_VERSION"] = reference

    # Test both tag styles with a local remote whose latest has moved past the
    # release. The release tag is annotated, so provenance must use its commit.
    git("tag", "-am", "harness release", "v9.8.7", base)
    chores = tree / "chores.yml"
    contents = chores.read_text()
    local_url = re.sub(r"LINUX_HARNESS_URL: \S+", f"LINUX_HARNESS_URL: {tree}", contents)
    chores.write_text(re.sub(r"LINUX_HARNESS_REF: \S+", "LINUX_HARNESS_REF: v9.8.7", local_url))
    git("tag", "latest", commit("pinned harness fixture"))
    del os.environ["LINUX_HARNESS_SHA"]
    check(key("--harness-sha") == base, "fixture provenance did not resolve the pinned harness release")

    chores.write_text(re.sub(r"LINUX_HARNESS_REF: \S+", "LINUX_HARNESS_REF: latest", local_url))
    commit("moving harness fixture")
    check(key("--harness-sha") == git("rev-parse", "latest"), "fixture provenance did not resolve latest")
    os.environ["LINUX_HARNESS_SHA"] = harness_sha
    moving_key = key()
    check(f"LINUX_HARNESS_SHA: {harness_sha}" in key("--manifest"),
          "the fixture manifest did not record the harness commit")
    os.environ["LINUX_HARNESS_SHA"] = "2" * 40
    check(key() != moving_key, "moving latest did not change the fixture key")
    os.environ["LINUX_HARNESS_SHA"] = harness_sha
    git("reset", "-q", "--hard", base)

    # Each input moves the key, and the pull request step sees it.
    for name in files:
        result, _ = mutated(name, lambda t: t + "\n# changed\n", ask=False)
        check(result != original, f"changing {name} leaves the key alone")

    # The pins and sections held by content, not by whole file.
    pin_cases = {
        "the core pin": ("chores.yml", lambda t: re.sub(r"FS_CORE_REF: \S+", "FS_CORE_REF: v9.9.9", t)),
        "the harness pin": ("chores.yml", lambda t: re.sub(r"LINUX_HARNESS_REF: \S+", "LINUX_HARNESS_REF: v9.9.9", t)),
        "the fixtures task": ("chores.yml", lambda t: t.replace("cmds: ['scripts/build-fixtures.sh']", "cmds: ['scripts/other.sh']")),
        "the fixtures job": (".github/workflows/ci.yml", lambda t: t.replace("toolchain: 1.95.0\n      - name: chore fixtures", "toolchain: 1.96.0\n      - name: chore fixtures")),
        "the generation": ("scripts/fixture-key.sh", lambda t: re.sub(r"^GENERATION=\d+", "GENERATION=999", t, flags=re.M)),
    }
    for label, (name, change) in pin_cases.items():
        text = (tree / name).read_text()
        check(change(text) != text, f"the {label} control changed nothing: the guard no longer finds it")
        result, changed = mutated(name, change)
        check(result != original, f"changing {label} leaves the key alone")
        check(changed == "changed=true", f"changing {label}: {changed}")

    # What the key leaves out on purpose reads the same images.
    outside = {
        "src/check.rs": lambda t: t + "\n// changed\n",
        "src/capi.rs": lambda t: t + "\n// changed\n",
        "tests/oracle_kernel.rs": lambda t: t + "\n// changed\n",
        "docs/clean-room.md": lambda t: t + "\nchanged\n",
        "README.md": lambda t: t + "\nchanged\n",
        # A floor or budget of another task, and another job of ci.yml.
        "chores.yml": lambda t: t + "\n# changed\n",
        ".github/workflows/ci.yml": lambda t: t.replace("name: chore test:oracle\n", "name: chore test:oracle again\n"),
    }
    for name, change in outside.items():
        text = (tree / name).read_text()
        check(change(text) != text, f"the {name} control changed nothing")
        result, changed = mutated(name, change)
        check(result == original, f"changing {name} moved the key, so it would rebuild for nothing")
        check(changed == "changed=false", f"changing {name}: {changed}")

    # A removed input fails rather than quietly leaving the key.
    (tree / "scripts/prealloc.c").unlink()
    commit("removed")
    result = run("bash", "scripts/fixture-key.sh", cwd=tree)
    check(result.returncode != 0 and "scripts/prealloc.c" in result.stderr,
          "a key input that is gone did not fail, naming it")
    check(run("bash", "scripts/fixture-key.sh", "--changed-from", base, cwd=tree).returncode != 0,
          "--changed-from accepted a head missing an input")
    git("reset", "-q", "--hard", base)
    # A new input a base does not have is a change.
    newer = tree / "scripts/fixture-key.sh"
    saved = newer.read_text()
    (tree / "scripts/a-new-input.sh").write_text("#!/bin/sh\n")
    newer.write_text(saved.replace("FILES=(\n", "FILES=(\n    scripts/a-new-input.sh\n"))
    commit("new input")
    check(run("bash", "scripts/fixture-key.sh", "--changed-from", base, cwd=tree).stdout.strip() == "changed=true",
          "a new input the base lacks did not read as a change")
    git("reset", "-q", "--hard", base)

    # --- kept-fixtures.sh, against a fake repository. -------------------------
    fake = scratch / "gh"
    fake.write_text(r'''#!/usr/bin/env bash
# The releases and runs of a repository that does not exist. Logs each call.
echo "$*" >>"$FAKE/calls"
case "$1 $2" in
    "api repos/"*)
        case "${FAKE_API:-miss}" in
            hit) echo "sha256:$FAKE_DIGEST" ;;
            miss) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
            race)
                if grep -q '^release create ' "$FAKE/calls"; then
                    echo "sha256:$FAKE_DIGEST"
                else
                    echo "gh: Not Found (HTTP 404)" >&2
                    exit 1
                fi
                ;;
            *) echo "gh: Bad Gateway (HTTP 502)" >&2; exit 7 ;;
        esac
        ;;
    "release download")
        if [ "${FAKE_DOWNLOAD:-ok}" != ok ]; then echo "gh: Service Unavailable (HTTP 503)" >&2; exit 4; fi
        while [ "$#" -gt 0 ]; do
            if [ "$1" = --dir ]; then dir="$2"; fi
            shift
        done
        cp "$FAKE/asset" "$dir/fixtures.tar.gz"
        ;;
    "release create") [ "${FAKE_CREATE:-ok}" = ok ] || exit 4 ;;
    "run list") printf '%s\n' "${FAKE_RUN:-}" ;;
    "run download")
        [ "${FAKE_ARTIFACT:-yes}" = yes ] || { echo "no artifact" >&2; exit 6; }
        while [ "$#" -gt 0 ]; do
            if [ "$1" = --dir ]; then dir="$2"; fi
            shift
        done
        cp "$FAKE/asset" "$dir/fixtures.tar.gz"
        printf '%s\n' "$LINUX_HARNESS_SHA" > "$dir/fixture-harness-sha"
        [ "${FAKE_REFERENCE:-}" = none ] ||
            printf '%s\n' "${FAKE_REFERENCE:-$REFERENCE_VERSION}" > "$dir/fixture-reference-version"
        ;;
    *) echo "fake gh: unexpected: $*" >&2; exit 2 ;;
esac
''')
    fake.chmod(0o755)
    (scratch / "asset").write_bytes(b"the kept bytes")
    digest = subprocess.run(
        ["python3", "-c", "import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],'rb').read()).hexdigest())",
         str(scratch / "asset")], capture_output=True, text=True).stdout.strip()
    tag = "fixtures-" + original[:16]

    def kept(*args, **extra):
        calls = scratch / "calls"
        if calls.exists():
            calls.unlink()
        env = dict(os.environ, GH=str(fake), FAKE=str(scratch), FAKE_DIGEST=digest,
                   KEPT_FIXTURES_TRIES="2", KEPT_FIXTURES_PAUSE="0",
                   GITHUB_REPOSITORY="owner/name", **extra)
        env.pop("FRESH", None) if "FRESH" not in extra else None
        result = run("bash", "scripts/kept-fixtures.sh", *args, cwd=tree, env=env)
        return result, calls.read_text() if calls.exists() else ""

    r, _ = kept("select", FAKE_API="hit")
    check(r.returncode == 0 and r.stdout.split() == ["kept=true", f"tag={tag}", f"sha256={digest}"],
          f"a key with a release did not read as kept: {r.stdout!r} {r.stderr!r}")
    r, _ = kept("select", FAKE_API="miss")
    check(r.returncode == 0 and r.stdout.split() == ["kept=false"], f"a key with no release did not build: {r.stdout!r}")
    r, calls = kept("select", FAKE_API="hit", FRESH="true")
    check(r.returncode == 0 and r.stdout.split() == ["kept=false"], f"FRESH did not build: {r.stdout!r}")
    check(calls == "", "FRESH still asked for a release")
    r, _ = kept("select", FAKE_API="down")
    check(r.returncode != 0 and "kept=" not in r.stdout,
          f"a release API failure was read as an answer: {r.stdout!r}")

    out = scratch / "out"
    r, _ = kept("fetch", tag, digest, str(out))
    check(r.returncode == 0 and (out / "fixtures.tar.gz").read_bytes() == b"the kept bytes",
          f"the recorded digest was refused: {r.stderr}")
    shutil.rmtree(out)
    r, _ = kept("fetch", tag, "0" * 64, str(out))
    check(r.returncode != 0 and "no fallback" in r.stderr, "other bytes than the recorded digest were accepted")
    check(not (out / "fixtures.tar.gz").exists(), "refused bytes were left behind")
    r, calls = kept("fetch", tag, digest, str(out), FAKE_DOWNLOAD="fail")
    check(r.returncode != 0, "a failed download was not a failure")
    check(calls.count("release download") == 2, f"a failed download was not tried KEPT_FIXTURES_TRIES times: {calls}")
    check(f"gh release download {tag}" in r.stderr and "status 4" in r.stderr,
          f"a failed download did not name its command and status: {r.stderr!r}")

    r, calls = kept("publish", str(scratch / "asset"), "123", FAKE_API="miss")
    check(r.returncode == 0, f"publish failed: {r.stderr}")
    for needle in ["release create " + tag, "--prerelease", "--latest=false", "/fixtures.tar.gz", "fixture-key-manifest.txt"]:
        check(needle in calls, f"publish did not pass {needle}: {calls}")
    check("--clobber" not in calls, "publish may replace a kept build")
    r, calls = kept("publish", str(scratch / "asset"), "123", FAKE_API="hit")
    check(r.returncode == 0 and "release create" not in calls, "a key that has a build was published again")
    r, _ = kept("publish", str(scratch / "asset"), "123", FAKE_API="miss", FAKE_CREATE="fail")
    check(r.returncode != 0, "a failed create with no release left was not a failure")
    check("release create" in r.stderr,
          f"a failed publication did not name its command: {r.stderr!r}")
    check(r.returncode == 4 and f"gh release create {tag} failed with status 4" in r.stderr,
          f"publication lost the create status: {r.returncode}, {r.stderr!r}")
    r, _ = kept("publish", str(scratch / "asset"), "123", FAKE_API="race", FAKE_CREATE="fail")
    check(r.returncode == 0 and "was published by another run" in r.stderr,
          f"publication did not recognize a competing publisher: {r.returncode}, {r.stderr!r}")
    check(f"gh release create {tag} failed with status 4" in r.stderr,
          f"a competing publication hid the failed create: {r.stderr!r}")
    r, _ = kept("publish", str(scratch / "absent"), "123", FAKE_API="miss")
    check(r.returncode != 0, "an absent tarball was published")

    r, calls = kept("promote", base, FAKE_API="hit")
    check(r.returncode == 0 and "run list" not in calls, "a kept key was promoted again")
    r, calls = kept("promote", base, FAKE_API="miss", FAKE_RUN="555")
    check(r.returncode == 0, f"promote failed: {r.stderr}")
    check("--event merge_group" in calls and f"--commit {base}" in calls and "--status success" in calls,
          f"promote did not ask for this commit's green queue run: {calls}")
    check("run download 555" in calls and "release create" in calls, f"promote did not keep that run's build: {calls}")
    # Upstream published after the queue run: the build is kept under the
    # version it was made with, not the newest one.
    os.environ["REFERENCE_VERSION"] = "1.40.3"
    older = key()
    os.environ["REFERENCE_VERSION"] = reference
    r, calls = kept("promote", base, FAKE_API="miss", FAKE_RUN="555", FAKE_REFERENCE="1.40.3")
    check(r.returncode == 0 and f"release create fixtures-{older[:16]}" in calls,
          f"promote did not key the build by its recorded reference: {calls} {r.stderr}")
    r, calls = kept("promote", base, FAKE_API="miss", FAKE_RUN="555", FAKE_REFERENCE="none")
    check(r.returncode != 0 and "release create" not in calls, "a build with no recorded reference was kept")
    r, calls = kept("promote", base, FAKE_API="miss", FAKE_RUN="")
    check(r.returncode == 0 and "::warning::" in r.stdout and "release create" not in calls,
          "a commit with no queue run did not warn and go on")
    r, _ = kept("promote", base, FAKE_API="miss", FAKE_RUN="555", FAKE_ARTIFACT="no")
    check(r.returncode != 0, "a green queue run with no artifact was not a failure")
    check("gh run download" in r.stderr,
          f"a failed promotion did not name its command: {r.stderr!r}")

    check(r.returncode == 6 and "gh run download 555 failed with status 6" in r.stderr,
          f"promotion lost the download status: {r.returncode}, {r.stderr!r}")

    for operation, args, forbidden in [
        ("publish", [str(scratch / "asset"), "123"], "release create"),
        ("promote", [base], "run list"),
    ]:
        r, calls = kept(operation, *args, FAKE_API="down", FAKE_RUN="555")
        check(r.returncode == 7 and f"gh api repos/owner/name/releases/tags/{tag}" in r.stderr
              and "status 7" in r.stderr,
              f"{operation} lost the failed lookup's command and status: {r.returncode}, {r.stderr!r}")
        check(forbidden not in calls, f"{operation} carried on after a failed lookup: {calls}")

# --- The workflows ask for what the key cannot see. --------------------------
# A change to the key is a code change, so the changes job's path answer
# already runs everything, and the fixtures job still asks select by key.


def workflow(name):
    return yaml.safe_load((repo / ".github/workflows" / name).read_text())


def triggers(doc):
    return doc.get("on", doc.get(True)) or {}


# The install step leads with its Windows guard: chore publishes no Windows
# build, and the action fails there rather than silently doing nothing. That
# guard does not change when this job's step runs on Linux, which is the
# condition this test is about.
def without_windows_guard(condition):
    rest = condition.removeprefix("runner.os != 'Windows' && ").strip()
    if rest.startswith("(") and rest.endswith(")"):
        rest = rest[1:-1]
    return rest

ci = workflow("ci.yml")
job = ci["jobs"]["fixtures"]
steps = job["steps"]
source = [s for s in steps if s.get("id") == "source"]
check(len(source) == 1 and "kept-fixtures.sh select" in source[0]["run"], "the fixtures job does not ask select")
fresh = source[0].get("env", {}).get("FRESH", "") if source else ""
check("inputs.fresh_fixtures" in fresh and "refs/tags/" in fresh, f"a tag or a dispatch does not build fresh: {fresh}")
names = [s.get("name", s.get("uses", "")) for s in steps]
for wanted in ["chore fixtures", "Pack the fixtures, keeping their holes",
               "KVM, QEMU", "Install chore", "chore siblings", "Install Rust"]:
    match = [s for s in steps if s.get("name") == wanted]
    check(len(match) == 1 and without_windows_guard(match[0].get("if", "")) == "steps.source.outputs.kept != 'true'",
          f"{wanted} does not run exactly when no build is kept")
fetch = [s for s in steps if "kept-fixtures.sh fetch" in s.get("run", "")]
check(len(fetch) == 1 and fetch[0].get("if") == "steps.source.outputs.kept == 'true'", "the kept build is not fetched when kept")
upload = [s for s in steps if str(s.get("uses", "")).startswith("actions/upload-artifact") and s["with"]["name"] == "fixtures"]
check(len(upload) == 1 and "if" not in upload[0], "the fixtures artifact is not uploaded on both paths")
resolve = [i for i, s in enumerate(steps) if "fixture-key.sh --reference-version" in s.get("run", "")]
check(len(resolve) == 1 and "REFERENCE_VERSION=" in steps[resolve[0]]["run"] and resolve[0] < steps.index(source[0]),
      "the fixtures job does not resolve one reference version before it asks select")
check(upload and "fixture-reference-version" in upload[0]["with"]["path"], "the fixtures artifact does not record its reference version")
for name, consumer in ci["jobs"].items():
    needs = consumer.get("needs", [])
    if "fixtures" in ([needs] if isinstance(needs, str) else needs) and name != "ci-ok" and not name.endswith("-gate"):
        text = json.dumps(consumer["steps"])
        check("actions/download-artifact" in text, f"{name} needs fixtures and does not read the artifact")
        check("kept-fixtures" not in text and "chore fixtures" not in text, f"{name} gets fixtures its own way")

changes = ci["jobs"]["changes"]
check(changes["outputs"]["code"] == "${{ steps.c.outputs.code }}",
      "the heavy jobs do not hang on the path answer alone")
check(not any(s.get("id") == "k" for s in changes["steps"]),
      "the changes job asks the fixture key again: a key change is a code change, so the path answer already runs everything")
check(changes["steps"][0].get("with", {}).get("fetch-depth") == 0, "the changes job lacks the base commit")

gate = workflow("release.yml")["jobs"]["ci"]
check(gate.get("with", {}).get("fresh_fixtures") is True, "a release does not build its fixtures fresh")

nightly = workflow("fixtures-fresh.yml")
check("schedule" in triggers(nightly), "the fresh build has no schedule")
check(nightly["jobs"]["gate"]["with"]["fresh_fixtures"] is True, "the nightly does not build fresh")
compare_steps = nightly["jobs"]["compare"]["steps"]
check(any("fixtures-compare.py" in s.get("run", "") and s.get("if") == "steps.source.outputs.kept == 'true'" for s in compare_steps),
      "the nightly does not compare with the kept build")
check(any("kept-fixtures.sh publish" in s.get("run", "") and s.get("if") == "steps.source.outputs.kept != 'true'" for s in compare_steps),
      "a night with nothing kept for its key does not keep its build")
check("failure()" in nightly["jobs"]["file"]["if"], "a failed night is not filed")

keep = workflow("fixtures-keep.yml")
check(triggers(keep)["push"]["branches"] == ["main"], "the landed build is not kept on a push to main")
check("promote" in keep["jobs"]["keep"]["steps"][-1]["run"], "a landing does not promote")
check(keep["jobs"]["keep"]["permissions"].get("contents") == "write", "the keep job cannot create a release")
check(keep["permissions"] == {"contents": "read"}, "the keep workflow's default token should stay read-only")

# --- fixtures-compare.py fails on what a reference change looks like. --------

with tempfile.TemporaryDirectory(prefix="fixtures-compare-guard-") as tmp:
    root = Path(tmp)
    base_files = {
        "fixtures/default.img": b"\0" * 4096,
        "fixtures/default.json": b'{"uuid": "03b23b04-23a8-4d1b-b166-6a41cf6962af", "seq": 12}\n',
        "fixtures/default.format.txt": b"version 1.39.7\nb\na\n",
        "fixtures/kernel.txt": b"kernel: 7.2.11+deb13-amd64\nmodule: loaded\nwritten: ok\n",
        "fixtures/default.super.txt": b"Created: Wed Nov  4 09:33:32 2026\nLast mount: 2026-12-30T05:40:16\nName: default\n",
        "fixtures/default.freespace.txt": b"u64s 5 type set 0:1 len 3\n",
        "fixtures/encrypted.mounted.txt": b"written through the reference mount\n",
        "fixtures/probe.txt": b"reference probe output\n",
        "fixtures/aged.extents.txt": (
            b"u64s 7 type extent 1:1:U32_MAX len 4 ver 0  : durability: 1 \n"
            b"  crc32: c_size 4 size 4 offset 0 nonce 0 csum crc32c 0:1  compress none\n"
            b"  ptr: aged.img 0:1:0 gen 0\n"
        ),
        "fixtures/aged.inodes.txt": b"u64s 6 type inode 2147483649:1:U32_MAX len 0 ver 0  : mode 0100644\n",
        "fixtures/write-study/base.super.txt": (
            b"Features: journal_seq_blacklist_v3,new_siphash\n"
            b"Sections: replicas_v0,clean,journal_seq_blacklist,journal_v2\n"
        ),
    }

    def pack(name, changes=None, removed=()):
        members = dict(base_files, **(changes or {}))
        path = root / name
        with tarfile.open(path, "w:gz") as tar:
            for member, data in members.items():
                if member in removed:
                    continue
                source = root / "member"
                source.write_bytes(data)
                tar.add(source, arcname=member)
        return str(path)

    def verdict(other):
        return run("python3", "-I", str(repo / "scripts/fixtures-compare.py"), str(kept_tar), other)

    kept_tar = pack("kept.tar.gz")
    r = verdict(pack("same.tar.gz"))
    check(r.returncode == 0 and "0 differences" in r.stdout, f"the same build differs: {r.stdout}")
    r = verdict(pack("noise.tar.gz", {
        "fixtures/default.json": b'{"uuid": "1fc9f28a-0bc6-4d24-8140-9a3231e2a544", "seq": 99}\n',
        "fixtures/default.format.txt": b"version 1.39.7\na\nb\n",
        "fixtures/default.super.txt": b"Created: Tue Mar 10 21:01:02 2026\nLast mount: 2026-12-30T08:43:10\nName: default\n",
        "fixtures/default.freespace.txt": b"u64s 5 type set 0:1 len 3\nu64s 5 type set 0:9 len 1\n",
    }))
    check(r.returncode == 0, f"what differs between any two builds failed the compare: {r.stdout}")
    # The reference prints ISO Last mount times in superblocks now; a build
    # time is folded like the older date forms, but the label and format stay
    # judged.
    r = verdict(pack("iso-time.tar.gz", {
        "fixtures/default.super.txt": b"Created: Wed Nov  4 09:33:32 2026\nLast mount: 2026-12-31T23:59:59\nName: default\n",
    }))
    check(r.returncode == 0, f"an ISO Last mount time failed the compare: {r.stdout}")
    r = verdict(pack("iso-label.tar.gz", {
        "fixtures/default.super.txt": b"Created: Wed Nov  4 09:33:32 2026\nFirst mount: 2026-12-30T05:40:16\nName: default\n",
    }))
    check(r.returncode == 1 and "fixtures/default.super.txt" in r.stdout,
          f"a changed Last mount field was folded away: {r.stdout}")
    # The shell's job-control notice for the killed reference FUSE mount is not
    # reference output; it is dropped wherever a build captured it.
    r = verdict(pack("killed-notice.tar.gz", {
        "fixtures/encrypted.mounted.txt": (
            b'/repo/scripts/guest-build-fixtures.sh: line 68:  8029 Killed                  '
            b'setsid -- bcachefs-ref fusemount -f -o "$2" "$1" "$mnt" > "$3" 2>&1\n'
            b"written through the reference mount\n"
        ),
        "fixtures/probe.txt": (
            b'/repo/scripts/guest-build-fixtures.sh: line 106: 29120 Killed                  '
            b'setsid -- bcachefs-ref fusemount -f -o "$2" "$1" "$mnt" > "$3" 2>&1\n'
            b"reference probe output\n"
        ),
    }))
    check(r.returncode == 0, f"a build-script Killed notice failed the compare: {r.stdout}")
    r = verdict(pack("other-killed.tar.gz", {
        "fixtures/default.format.txt": b"version 1.39.7\nb\na\nPID Killed setsid -- other\n",
    }))
    check(r.returncode == 1 and "fixtures/default.format.txt" in r.stdout,
          f"a Killed line that is not the build-script notice was dropped: {r.stdout}")
    # aged.extents.txt is a measured variable record (#1008): two builds of the
    # same key split the same 19328 sectors into 493 and 485 extents. Its
    # difference is counted only, while another aged record is still judged.
    r = verdict(pack("aged-extents-vary.tar.gz", {
        "fixtures/aged.extents.txt": (
            b"u64s 7 type extent 1:1:U32_MAX len 8 ver 0  : durability: 1 \n"
            b"  crc32: c_size 8 size 8 offset 0 nonce 0 csum crc32c 0:2  compress none\n"
            b"  ptr: aged.img 0:2:0 gen 0\n"
            b"u64s 7 type extent 1:9:U32_MAX len 4 ver 0  : durability: 1 \n"
            b"  crc32: c_size 4 size 4 offset 0 nonce 0 csum crc32c 0:3  compress none\n"
            b"  ptr: aged.img 0:3:0 gen 0\n"
        ),
    }))
    check(r.returncode == 0 and "3 variable records counted only" in r.stdout,
          f"an aged extent split count failed the compare: {r.stdout}")
    r = verdict(pack("aged-inodes-change.tar.gz", {
        "fixtures/aged.inodes.txt": (
            b"u64s 6 type inode 2147483649:1:U32_MAX len 0 ver 0  : mode 0100644\n"
            b"u64s 6 type inode 2147483650:1:U32_MAX len 0 ver 0  : mode 0100600\n"
        ),
    }))
    check(r.returncode == 1 and "fixtures/aged.inodes.txt" in r.stdout,
          f"a changed aged inode was passed over as variable: {r.stdout}")
    # A write-study image goes through the reference mount and its replay; the
    # journal blacklist feature and section toggle together between builds of
    # one key (#1008), like the write-study supers already counted only.
    r = verdict(pack("write-study-super-vary.tar.gz", {
        "fixtures/write-study/base.super.txt": (
            b"Features: new_siphash\n"
            b"Sections: replicas_v0,clean,journal_v2\n"
        ),
    }))
    check(r.returncode == 0 and "3 variable records counted only" in r.stdout,
          f"a write-study superblock's journal blacklist state failed the compare: {r.stdout}")
    for label, changes, removed in [
        ("the kernel the module runs on", {"fixtures/kernel.txt": b"kernel: 7.3.1+deb13-amd64\nmodule: loaded\nwritten: ok\n"}, ()),
        ("a stage the module records", {"fixtures/kernel.txt": b"kernel: 7.2.11+deb13-amd64\nmodule: loaded\nwritten: failed\n"}, ()),
        ("what the reference prints", {"fixtures/default.format.txt": b"version 1.39.7\na\nb\nc\n"}, ()),
        ("the reference's version", {"fixtures/default.format.txt": b"version 1.40.0\nb\na\n"}, ()),
        ("an image's size", {"fixtures/default.img": b"\0" * 8192}, ()),
        ("a new record", {"fixtures/extra.txt": b"x\n"}, ()),
        ("a record gone", {}, ("fixtures/default.json",)),
    ]:
        r = verdict(pack("changed.tar.gz", changes, removed))
        check(r.returncode == 1 and "fixtures-compare: fixtures/" in r.stdout, f"{label} changed and the compare passed: {r.stdout}")

if fails:
    for line in fails:
        print(f"FAIL  {line}", file=sys.stderr)
    sys.exit(1)
PY
echo "fixture-key-covers-its-inputs: all checks passed"
