#!/usr/bin/env bash
#
# ci-work-volume-measured.sh -- EVERY CI JOB THAT BUILDS ON THE RUNNER PRINTS
# WHAT IT HOLDS ON THE WORK VOLUME (#751, #707 CI-10).
#
# 1. scripts/work-volume.sh prints target, each deps directory (the old
#    combined `du -sh target target/*/deps` never printed it), .vm-share and
#    tmp, flags a part over the limit, and exits 0.
# 2. Every ci.yml job that installs Rust or unpacks fixtures runs it in an
#    `if: always()` step, and no job keeps the old combined du.
#
#   bash tests/scripts/ci-work-volume-measured.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

work="$(mktemp -d "${TMPDIR:-/tmp}/work-volume-check.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# --- 1. the script, on a small tree -------------------------------------
mkdir -p "$work/tree/target/debug/deps" "$work/tree/target/llvm-cov-target/debug/deps" \
         "$work/tree/.vm-share/fixtures" "$work/tree/tmp" "$work/_work/repo"
head -c 300000 /dev/zero > "$work/tree/target/debug/deps/prog"
head -c 100000 /dev/zero > "$work/tree/target/llvm-cov-target/debug/deps/prog"
truncate -s 64M "$work/tree/.vm-share/fixtures/sparse.img"
out="$(cd "$work/tree" && RUNNER_WORKSPACE="$work/_work/repo" GITHUB_STEP_SUMMARY="$work/summary" \
       WORK_VOLUME_LIMIT_KIB=200 bash "$REPO/scripts/work-volume.sh" 2>&1)"; rc=$?
[ "$rc" -eq 0 ] && ok "exits 0 even over the limit" || fail "exit $rc"
grep -q "^test programs (debug/deps)" <<<"$out" && ok "prints target/debug/deps on its own line" \
    || fail "no deps line:"$'\n'"$out"
grep -q "^coverage programs (debug/deps)" <<<"$out" && ok "prints the coverage build's deps" \
    || fail "no coverage deps line"
grep -q "^.vm-share apparent  *64M" <<<"$out" && ok "shows the fixtures' apparent size beside the allocated one" \
    || fail "no apparent .vm-share size:"$'\n'"$out"
grep -q "^work volume " <<<"$out" && ok "measures the whole work directory" || fail "no work volume line"
grep -q "::error::work volume: target holds" <<<"$out" && ok "flags a part over the limit" \
    || fail "no over-limit error"
grep -q "::error::work volume: .vm-share apparent" <<<"$out" && fail "flags the apparent size, which takes no disk" \
    || ok "does not judge the apparent size"
grep -q "| target |" "$work/summary" && ok "writes the step summary" || fail "no step summary"

# --- 2. every building job runs it ---------------------------------------
missing="$(python3 - "$REPO/.github/workflows/ci.yml" <<'PY'
import sys, yaml
wf = yaml.safe_load(open(sys.argv[1]))
for name, job in wf["jobs"].items():
    steps = job.get("steps") or []
    text = yaml.safe_dump(steps)
    builds = "rust-toolchain" in text or "Unpack the fixtures" in text
    if not builds:
        continue
    runs = [s for s in steps if "scripts/work-volume.sh" in str(s.get("run", ""))]
    if not runs:
        print(f"{name}: builds on the runner and never runs scripts/work-volume.sh")
    elif not any("always()" in str(s.get("if", "")) for s in runs):
        print(f"{name}: runs scripts/work-volume.sh only when the job passes")
    if "du -sh target target/" in text:
        print(f"{name}: keeps the combined du that never printed deps")
PY
)"
if [ -z "$missing" ]; then ok "every ci.yml job that builds runs scripts/work-volume.sh always"
else fail "$missing"; fi

[ "$fails" -eq 0 ] || { echo "$fails check(s) failed" >&2; exit 1; }
