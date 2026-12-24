#!/usr/bin/env bash
# release.yml asks crates.io twice about the version it releases: whether it
# is already there, and which checksum is recorded for it (#707, CI-04). This
# runs those two steps, as the workflow holds them, in a sandbox against a
# stand-in for curl, so it needs no network and publishes nothing.
#
# The first must take a version for unpublished on a 404 alone. No answer, or
# a 5xx, is tried again; when no try is answered the step fails, names
# crates.io, the crate and the reason, and leaves no `published` answer for
# the steps after it. The second must still refuse a crate whose checksum
# differs, and when no checksum was read it must give the reason.
#
#   bash tests/scripts/release-names-a-failed-crates-io-lookup.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/release-lookup.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/project/target/package"

# Each step's script, found by name: a renamed or missing step fails here.
python3 - "$REPO/.github/workflows/release.yml" "$tmp" <<'PY' || { echo "FAIL  release.yml's crates.io steps were not found" >&2; exit 1; }
import sys
from pathlib import Path

import yaml

steps = yaml.safe_load(Path(sys.argv[1]).read_text())["jobs"]["publish"]["steps"]
for name, out in (
    ("skip if this version is already on crates.io", "already.sh"),
    ("the packaged crate is the one crates.io serves", "checksum.sh"),
):
    (run,) = [step["run"] for step in steps if step.get("name") == name]
    (Path(sys.argv[2]) / out).write_text(run)
PY

# Fails its first $FAILS calls as $HOW says (refused, or an HTTP status), then
# answers $ANSWER. It honours the options that decide what a caller can see:
# -f, -s, -S, -o and -w.
cat >"$tmp/bin/curl" <<'STAND_IN'
#!/usr/bin/env python3
import os
import sys

with open(os.environ["CALLS"], "a+") as calls:
    calls.write("call\n")
    calls.seek(0)
    count = len(calls.readlines())
code = os.environ["HOW"] if count <= int(os.environ["FAILS"]) else os.environ["ANSWER"]

LONG = {"--fail": "f", "--silent": "s", "--show-error": "S", "--output": "o",
        "--write-out": "w", "--max-time": "m", "--header": "H", "--user-agent": "A"}
flags, values, args = set(), {}, sys.argv[1:]
while args:
    arg = args.pop(0)
    if arg in LONG:
        letters = LONG[arg]
    elif arg.startswith("--"):
        sys.exit(f"stand-in curl: unknown option {arg}")
    elif arg.startswith("-"):
        letters = arg[1:]
    else:
        continue
    for i, letter in enumerate(letters):
        if letter in "owmHA":
            values[letter] = letters[i + 1:] or args.pop(0)
            break
        flags.add(letter)

status, body, said = 0, "", ""
if code == "refused":
    code, status, said = "000", 7, "curl: (7) Failed to connect to crates.io"
elif code == "200":
    body = '{"version":{"checksum":"%s"}}' % os.environ["CHECKSUM"]
elif "f" in flags:
    status, said = 22, f"curl: (22) The requested URL returned error: {code}"
else:
    body = '{"errors":[]}'
if "o" in values:
    with open(values["o"], "w") as out:
        out.write(body)
else:
    sys.stdout.write(body)
sys.stdout.write(values.get("w", "").replace("%{http_code}", code).replace("\\n", "\n"))
if said and ("s" not in flags or "S" in flags):
    print(said, file=sys.stderr)
sys.exit(status)
STAND_IN
# The waits between tries are not what is tested.
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/sleep"
chmod +x "$tmp/bin/"*

cp -R "$REPO/scripts" "$tmp/project/scripts"
printf '[package]\nname = "sandbox-crate"\nversion = "1.2.3"\n' >"$tmp/project/Cargo.toml"
echo "the packaged crate" >"$tmp/project/target/package/sandbox-crate-1.2.3.crate"
packaged="$(sha256sum "$tmp/project/target/package/sandbox-crate-1.2.3.crate" | cut -d' ' -f1)"

# STEP FAILS HOW ANSWER [CHECKSUM]; leaves status, calls, log and output.
step() {
    : >"$tmp/calls"
    : >"$tmp/output"
    (
        cd "$tmp/project" &&
            PATH="$tmp/bin:$PATH" TMPDIR="$tmp" RUNNER_TEMP="$tmp" GITHUB_OUTPUT="$tmp/output" \
                CALLS="$tmp/calls" FAILS="$2" HOW="$3" ANSWER="$4" CHECKSUM="${5:-$packaged}" \
                bash --noprofile --norc -eo pipefail "$tmp/$1.sh"
    ) >"$tmp/log" 2>&1
    status=$?
    calls="$(wc -l <"$tmp/calls" | tr -d ' ')"
}
published() { [ "$(cat "$tmp/output")" = "published=$1" ]; }
names_reason() { grep -q 'crates.io' "$tmp/log" && grep -q 'sandbox-crate' "$tmp/log" && grep -q "$1" "$tmp/log"; }

# The controls: a real answer is taken on one call.
step already 0 - 200
[ "$status" -eq 0 ] && [ "$calls" -eq 1 ] && published true ||
    fail "a published version: status $status, $calls call(s), '$(cat "$tmp/output")'"
step already 0 - 404
[ "$status" -eq 0 ] && [ "$calls" -eq 1 ] && published false ||
    fail "an unpublished version: status $status, $calls call(s), '$(cat "$tmp/output")'"
step checksum 0 - 200
[ "$status" -eq 0 ] || fail "the crate crates.io serves was refused: $(cat "$tmp/log")"
# The index can trail the upload, so a 404 there is asked again.
step checksum 2 404 200
[ "$status" -eq 0 ] && [ "$calls" -eq 3 ] ||
    fail "a checksum that appeared on the third call: status $status after $calls call(s)"
step checksum 0 - 200 0000
[ "$status" -ne 0 ] && grep -q "$packaged" "$tmp/log" && grep -q 0000 "$tmp/log" ||
    fail "a crate with another checksum: status $status, '$(cat "$tmp/log")'"

for how in refused 503; do
    said='Failed to connect'
    [ "$how" = refused ] || said="$how"

    step already 2 "$how" 200
    [ "$status" -eq 0 ] && [ "$calls" -eq 3 ] && published true ||
        fail "already published, after two lookups ending in $how: status $status, $calls call(s), '$(cat "$tmp/output")'"

    step already 999 "$how" 200
    [ "$status" -ne 0 ] || fail "a lookup that always ends in $how passed"
    [ ! -s "$tmp/output" ] || fail "a lookup that always ends in $how answered '$(cat "$tmp/output")'"
    names_reason "$said" || fail "a lookup that always ends in $how does not say so: '$(cat "$tmp/log")'"

    step checksum 999 "$how" 200
    [ "$status" -ne 0 ] || fail "a checksum lookup that always ends in $how passed"
    names_reason "$said" || fail "a checksum lookup that always ends in $how does not say so: '$(cat "$tmp/log")'"
done

[ "$fails" -eq 0 ] || exit 1
echo "PASS  release.yml takes a version for unpublished on a 404 alone, and names a lookup that failed"
