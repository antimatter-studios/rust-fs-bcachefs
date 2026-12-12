#!/usr/bin/env bash
# The harness sibling is fetched through its advertised ref, never by bare
# commit.
#
# `LINUX_HARNESS_SHA` is the harness commit the fixtures were made against,
# and `chore siblings` used to run `git fetch origin "$LINUX_HARNESS_SHA"`
# for it first. A remote that refuses a reachable commit by id -- a local
# mirror with `uploadpack.allowReachableSHA1InWant` off -- answers
# `upload-pack: not our ref <sha>` and the fixtures job dies before the VM
# (rust-fs-core#628). `refs/tags/latest` is the advertised ref that carries
# the commit, so the fetch asks for that ref and then proves the commit the
# caller named is there: a commit the tag does not carry fails, naming both
# the tag's commit and the requested one.
#
# A commit the tag has moved past is still one it carries, and it has to
# keep working: `kept-fixtures.sh` hands over the harness commit a kept
# fixture set was built with, which is older than the tag as soon as the
# harness releases.
#
# The `fetch_ref` function is read out of `chores.yml` and run against real
# repositories, so what is tested is the code the task runs.
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
sandbox="$(mktemp -d)"
trap 'rm -rf -- "$sandbox"' EXIT

fails=0
ok() { echo "ok    $*"; }
fail() { echo "FAIL  $*"; fails=$((fails + 1)); }

# The card's own text is part of the contract: a bare-commit fetch here is
# the bug, whatever the function below falls back to.
if grep -q 'fetch --quiet origin "\$LINUX_HARNESS_SHA"' "$repo/chores.yml"; then
    fail "chores.yml still fetches LINUX_HARNESS_SHA by bare commit"
else
    ok "siblings fetches no bare commit"
fi

python3 - "$repo/chores.yml" > "$sandbox/fetch_ref.sh" <<'PY' || exit 1
import sys

from pathlib import Path

import yaml

document = yaml.load(Path(sys.argv[1]).read_text(), Loader=yaml.BaseLoader) or {}
task = (document.get("tasks") or {}).get("siblings")
if not isinstance(task, dict):
    sys.exit("siblings-fetch-by-ref: chores.yml has no siblings task")
lines = "\n".join(task.get("cmds") or []).splitlines()
start = next((i for i, line in enumerate(lines) if line.strip().startswith("fetch_ref()")), None)
if start is None:
    sys.exit("siblings-fetch-by-ref: the siblings task defines no fetch_ref function")
body = []
depth = 0
for line in lines[start:]:
    body.append(line)
    depth += line.count("{") - line.count("}")
    if depth == 0:
        break
indent = min(len(line) - len(line.lstrip()) for line in body if line.strip())
print("#!/usr/bin/env bash")
print("\n".join(line[indent:] for line in body))
PY

harness="$sandbox/harness"
git init -q "$harness" || exit 1
git -C "$harness" config user.email test@example.com
git -C "$harness" config user.name test
printf 'one\n' > "$harness/file"
git -C "$harness" add file
git -C "$harness" commit -q -m 'the harness commit the fixtures were made with'
first="$(git -C "$harness" rev-parse HEAD)"
printf 'two\n' > "$harness/file"
git -C "$harness" commit -q -am 'the harness commit the released tag carries'
second="$(git -C "$harness" rev-parse HEAD)"
git -C "$harness" tag latest "$second"

sibling="$sandbox/sibling"

# Runs the task's own fetch_ref against a fresh sibling repository and
# prints its output; the status is the function's.
fetch_case() {
    rm -rf "$sibling"
    git init -q "$sibling" || return 1
    git -C "$sibling" remote add origin "$harness"
    (
        set -euo pipefail
        dir="$sibling"
        name="fs-linux-test-harness"
        ref=latest
        checkout_target=FETCH_HEAD
        export LINUX_HARNESS_SHA="$1"
        # shellcheck source=/dev/null
        . "$sandbox/fetch_ref.sh"
        fetch_ref
        printf 'checkout %s\n' "$checkout_target"
    ) 2>&1
}

available() { git -C "$sibling" rev-parse --verify --quiet "$1^{commit}" >/dev/null 2>&1; }

# The tag's own commit: fetched through the ref, and what is checked out.
output="$(fetch_case "$second")"
status=$?
if [ "$status" -eq 0 ] && available "$second" &&
   printf '%s' "$output" | grep -qx "checkout $second"; then
    ok "the tag's commit is fetched and checked out"
else
    fail "fetching refs/tags/latest for $second: status $status: $output"
fi

# The tag moved past the commit a kept fixture set was made with. The ref
# carries it, so it is found and checked out, exactly as the bare fetch did.
output="$(fetch_case "$first")"
status=$?
if [ "$status" -eq 0 ] && available "$first" &&
   printf '%s' "$output" | grep -qx "checkout $first"; then
    ok "a commit the tag has moved past is still fetched"
else
    fail "an older harness commit $first: status $status: $output"
fi

# A commit the tag does not carry is a refusal that names both commits,
# rather than a VM booted from whichever commit the tag happens to hold.
other="$sandbox/other"
git init -q "$other" || exit 1
git -C "$other" config user.email test@example.com
git -C "$other" config user.name test
printf 'other\n' > "$other/file"
git -C "$other" add file
git -C "$other" commit -q -m 'a commit this harness never had'
stranger="$(git -C "$other" rev-parse HEAD)"
git -C "$harness" tag -d latest >/dev/null
git -C "$harness" tag latest "$first"
git -C "$harness" fetch -q "$other" HEAD:refs/heads/stranger
output="$(fetch_case "$stranger")"
status=$?
if [ "$status" -eq 0 ]; then
    fail "a tag at $first accepted $stranger"
elif ! printf '%s' "$output" | grep -q "$stranger"; then
    fail "the refusal does not name the requested commit: $output"
elif ! printf '%s' "$output" | grep -q "$first"; then
    fail "the refusal does not name the tag's commit: $output"
else
    ok "a commit the tag does not carry fails, naming both commits"
fi

# A tag that is not there at all is a refusal too, not a silent success.
git -C "$harness" tag -d latest >/dev/null
output="$(fetch_case "$first")"
status=$?
if [ "$status" -ne 0 ]; then
    ok "a missing refs/tags/latest fails"
else
    fail "a missing refs/tags/latest accepted $first: $output"
fi

exit "$((fails > 0))"
