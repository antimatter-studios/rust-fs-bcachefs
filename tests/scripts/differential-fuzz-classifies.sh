#!/usr/bin/env bash
# Differential fuzzing's judge and classifier (#164), scripts/differential-fuzz.py,
# against a stand-in for the reference checker: no docker, no fixture, no
# toolchain. The stand-in answers by the byte each case's patch lays at the
# start of a three-MiB image, and refuses an image laid wrong.
#
# It must:
# - count a finding the reference printed under exit status 0 ("repair
#   success") as a finding, and its usual lines on a clean image as none;
# - take a note it prints on the fixture unchanged (its control) as that
#   fixture's normal, not as a finding in every case laid over it;
# - fail on a disagreement class the baseline does not list, name it, and
#   pass once the baseline lists it (or lists it for any structure, `*`);
# - fail on a control that is not clean to both, and on a panic here;
# - keep nothing of a case on which the reference crashed, hung or faulted:
#   no output, no patch, and no seed in the report or on stdout;
# - and run the reference at the version the other oracles use.
#
#   bash tests/scripts/differential-fuzz-classifies.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PY="$REPO/scripts/differential-fuzz.py"

fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/differential.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/fixtures" "$tmp/out/patches"

# The fixture: `c` at byte 0, data in its second MiB, a hole elsewhere.
python3 - "$tmp/fixtures/tiny.img" <<'PY'
import sys
with open(sys.argv[1], "wb") as f:
    f.write(b"c")
    f.seek(1 << 20)
    f.write(b"DATA" * 1024)
    f.truncate(3 << 20)
PY

# The copy handles multiple patch records, a final partial MiB and bad patches.
python3 - "$PY" "$tmp" <<'PYTEST' || fail "streaming sparse copy or patch handling failed"
import importlib.util, pathlib, struct, sys
spec = importlib.util.spec_from_file_location("differential", sys.argv[1])
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
root = pathlib.Path(sys.argv[2])
fixture = root / "partial.img"
fixture.write_bytes(b"A" + bytes((1 << 20) + 7) + b"Z")
patch = root / "patch"
patch.write_bytes(struct.pack("<QI", 0, 1) + b"B" + struct.pack("<QI", (1 << 20) + 8, 1) + b"Y")
d.lay(root / "copy.img", fixture, patch)
expected = b"B" + bytes((1 << 20) + 7) + b"Y"
assert (root / "copy.img").read_bytes() == expected
for bad in (b"short", struct.pack("<QI", 0, 2) + b"x"):
    patch.write_bytes(bad)
    try:
        d.lay(root / "copy.img", fixture, patch)
    except ValueError:
        pass
    else:
        raise AssertionError("truncated patch accepted")
PYTEST

# The reference's own lines on a clean image, as a fixture's fsck.txt has them.
cat >"$tmp/clean.txt" <<'EOF'
Running userspace offline fsck
Using encoding defined by superblock: utf8-12.1.0
starting version per_dev_fragmentation_lru (1.39)
  with options: degraded=yes,fsck,fix_errors=no,nochanges,nodirect_io,read_only,noreconcile_enabled
recovering from clean shutdown, journal seq 42
Journal keys: 0 read, 0 after sorting and compacting
check_alloc_info... done (0 seconds)
going read-write
check_extents_to_backpointers...scanning for missing backpointers in 0/2048 buckets, 2 buckets with no backpointers
 done (0 seconds)
clean shutdown complete, journal seq 45
EOF

# This fixture's own note, printed on it unchanged (with the image's name)
# and so on every case laid over it that the note survives.
cat >"$tmp/reference" <<EOF
#!/usr/bin/env bash
img="\$1"
[ "\$(wc -c <"\$img" | tr -d ' ')" = 3145728 ] || { echo "laid wrong: size"; exit 125; }
[ "\$(dd if="\$img" bs=1048576 skip=1 count=1 2>/dev/null | head -c 4)" = DATA ] || { echo "laid wrong: data"; exit 125; }
note() { echo "\$(basename "\$img") has \$1k btree buckets and 4.75M marked in bitmap"; echo "  scheduling recovery pass btree_bitmap_gc (49)"; }
case "\$(head -c 1 "\$img")" in
    c) cat "$tmp/clean.txt"; note 608 ;;
    k) cat "$tmp/clean.txt" ;;
    r) cat "$tmp/clean.txt"; note 612; echo "checksum error at btree node 12 offset 0x40: repair success (rewriting node)" ;;
    e) echo "  u64s 7 type inode 0:4096:1"; echo "bad btree header at 7/24, fixing"; exit 9 ;;
    s) kill -SEGV \$\$ ;;
    a) echo "BUG at fs/thing.c:123"; exit 1 ;;
    h) exec sleep 30 ;;
esac
EOF
chmod +x "$tmp/reference"

# id fixture seed structure what ours signature detail, and the byte laid.
while IFS='|' read -r id seed structure ours sig marker; do
    printf '%s\ttiny.img\t%s\t%s\ta change\t%s\t%s\t%s\n' \
        "$id" "$seed" "$structure" "$ours" "$sig" "${sig:+what it said}" >>"$tmp/out/cases.tsv"
    python3 - "$tmp/out/patches/$id.patch" "$marker" <<'PY'
import struct, sys
with open(sys.argv[1], "wb") as f:
    if sys.argv[2]:
        f.write(struct.pack("<QI", 0, 1) + sys.argv[2].encode())
PY
done <<'EOF'
tiny-control|-|control|clean||
tiny-1|1|node|clean||r
tiny-2|2|node|found|check:node_header|e
tiny-3|3|jset|clean||e
tiny-4|4|superblock|found|open:bad-checksum(superblock)|c
tiny-987654|987654|node|clean||s
tiny-876543|876543|node|clean||a
tiny-765432|765432|node|clean||h
EOF

# A second fixture whose unchanged control prints only a clean image's lines
# (the reference's first byte `k`): its control is clean, so the replay passes.
cp "$tmp/fixtures/tiny.img" "$tmp/fixtures/clean.img"
printf 'k' | dd of="$tmp/fixtures/clean.img" conv=notrunc 2>/dev/null
printf 'clean-control\tclean.img\t-\tcontrol\ta change\tclean\t\t\n' >>"$tmp/out/cases.tsv"
: >"$tmp/out/patches/clean-control.patch"

python3 "$PY" judge "$tmp/out" "$tmp/fixtures" --reference "$tmp/reference" --jobs 3 --timeout 2 \
    --keep tiny-1 --keep tiny-2 --keep tiny-4 --keep tiny-control \
    --keep tiny-987654 --keep tiny-876543 --keep tiny-765432 \
    >"$tmp/judge.txt" 2>&1 || fail "the judge failed: $(cat "$tmp/judge.txt")"

# --keep keeps a named case the reference judged, and never a crash's.
for f in mutation.patch case.json reference.txt; do
    [ -s "$tmp/out/kept/tiny-1/$f" ] || fail "tiny-1: named with --keep and judged, but $f was not kept"
done
grep -q 'checksum error at btree node 12' "$tmp/out/kept/tiny-1/reference.txt" || fail "tiny-1: the kept reference output is not the reference's"
for id in tiny-987654 tiny-876543 tiny-765432; do
    [ ! -e "$tmp/out/kept/$id" ] || fail "$id: the reference crashed, hung or faulted, and --keep kept it"
done
[ ! -e "$tmp/out/kept/tiny-3" ] || fail "tiny-3: kept without being named"

# The replay passes only when each named case was kept in its exact class.
printf '#! fixture_run 1\n#! fixture_digest sha256:0\n#! cases 1\n#! first_seed 0\n' >"$tmp/replay.tsv"
printf 'tiny-1\tref-only\tnode\tchecksum error at btree node # offset #: repair success (rewriting node)\t#0\n' >>"$tmp/replay.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay.tsv" >"$tmp/replay.txt" 2>&1 \
    || fail "the replay of a kept case in its class failed: $(cat "$tmp/replay.txt")"
python3 "$PY" replay --expect "$tmp/replay.tsv" --settings | grep -qx 'keep=tiny-1' \
    || fail "the replay's settings do not name its case"
printf 'tiny-987654\tref-only\tnode\tanything\t#0\n' >>"$tmp/replay.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay.tsv" >"$tmp/replay.txt" 2>&1 \
    && fail "the replay passed with a crashed case absent from its class"
grep -q '1 pinned case(s) have no retained reference verdict' "$tmp/replay.txt" \
    || fail "the replay omitted the unavailable verdict count"
if grep -q 'tiny-987654' "$tmp/replay.txt"; then
    fail "the replay named a case whose reference verdict was withheld"
fi
sed -i.bak 's/repair success/repair failure/' "$tmp/replay.tsv"
grep -v '^tiny-987654' "$tmp/replay.tsv" >"$tmp/replay2.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay2.tsv" >"$tmp/replay.txt" 2>&1 \
    && fail "the replay passed with a case in another class than expected"

# A replay pin can hold an agreement verdict too (#978): both checkers found
# the case, or both called it clean, and either moving fails the replay.
printf '#! fixture_run 1\n#! fixture_digest sha256:0\n#! cases 2\n#! first_seed 0\n' >"$tmp/agree.tsv"
printf 'tiny-2\tboth-found\tnode\tcheck:node_header\t#0\n' >>"$tmp/agree.tsv"
printf 'tiny-control\tboth-clean\tcontrol\t\t#0\n' >>"$tmp/agree.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/agree.tsv" >"$tmp/replay.txt" 2>&1 \
    || fail "the replay of pinned agreement verdicts failed: $(cat "$tmp/replay.txt")"
sed 's/check:node_header/check:missing_backpointer/' "$tmp/agree.tsv" >"$tmp/agree2.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/agree2.tsv" >"$tmp/replay.txt" 2>&1 \
    && fail "the replay passed a both-found case whose signature moved"
grep -v '^tiny-2' "$tmp/agree.tsv" >"$tmp/agree3.tsv"
printf 'tiny-4\tours-only\tsuperblock\topen:bad-checksum(superblock)\t#0\n' >>"$tmp/agree3.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/agree3.tsv" >"$tmp/replay.txt" 2>&1 \
    || fail "the replay of a pinned ours-only verdict failed: $(cat "$tmp/replay.txt")"

# A replay that names listings fails when a kept case lacks them (#230): a
# stand-in reference produces none, so the listings never pass unseen.
printf '#! listings backpointers extents\n' >"$tmp/replay3.tsv"
grep -v '^#! listings' "$tmp/replay2.tsv" | sed 's/repair failure/repair success/' >>"$tmp/replay3.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay3.tsv" >"$tmp/replay.txt" 2>&1 \
    && fail "the replay passed with the reference's listings missing"
# Both published replay pins must use the frozen kept build, never an
# expiring Actions artifact.
for pin in "$REPO/fuzz/differential-replay.tsv" "$REPO/fuzz/differential-replay-230.tsv"; do
    settings="$(python3 "$PY" replay --expect "$pin" --settings)" || fail "$pin does not parse"
    printf '%s\n' "$settings" | grep -qx 'fixture_run=kept' || fail "$pin does not name the kept fixtures"
    printf '%s\n' "$settings" | grep -qx 'fixture_digest=sha256:6edbb7c0675ce7735a49ec173c0d371d707847a4885946d2010c1ebad51f36d7' \
        || fail "$pin does not name the frozen fixture digest"
done
# Execute the workflow's fetch step with each replay's settings. Its
# stand-in accepts the frozen-release route only and never goes to the network.
python3 - "$REPO" "$tmp" <<'PYTEST' || fail "replay workflow did not enforce the pinned fixture source"
import os
from pathlib import Path
import subprocess
import sys
import yaml

repo, tmp = map(Path, sys.argv[1:])
workflow = yaml.safe_load((repo / ".github/workflows/differential.yml").read_text())
fetch = next(step["run"] for step in workflow["jobs"]["differential"]["steps"]
             if step.get("name") == "Fetch the fixtures")
root = tmp / "mock-fetch"
(root / "scripts").mkdir(parents=True)
(root / "scripts/fetch-nightly-fixtures.sh").write_text(
    '[ "$KEPT" = true ] || exit 9\ntouch fetched\necho frozen-release\n'
)
for name in ("differential-replay.tsv", "differential-replay-230.tsv"):
    settings = subprocess.check_output(
        ["python3", str(repo / "scripts/differential-fuzz.py"),
         "replay", "--expect", str(repo / "fuzz" / name), "--settings"], text=True
    )
    pins = dict(line.split("=", 1) for line in settings.splitlines())
    env = dict(os.environ, KEPT="false", FIXTURE_RUN=pins["fixture_run"],
               FIXTURE_DIGEST=pins["fixture_digest"], GITHUB_ENV=str(root / "result"),
               KEPT_TARBALL=workflow["env"]["KEPT_TARBALL"])
    passed = subprocess.run(["bash", "-e", "-c", fetch], cwd=root, env=env)
    assert passed.returncode == 0, f"{name}: kept replay fetch exited {passed.returncode}"
    assert (root / "fetched").is_file(), f"{name}: the frozen release was not fetched"
    (root / "fetched").unlink()
    env["FIXTURE_DIGEST"] = "sha256:" + "0" * 64
    refused = subprocess.run(["bash", "-e", "-c", fetch], cwd=root, env=env,
                             capture_output=True, text=True)
    assert refused.returncode != 0 and "digest" in refused.stderr, refused.stderr
    assert not (root / "fetched").exists(), "fetched despite a pin/release digest mismatch"
PYTEST

# Setup or emission can fail before the cases file exists. The replay still
# gives a verdict rather than replacing that failure with a Python traceback.
python3 "$PY" replay "$tmp/no-cases" --expect "$tmp/replay2.tsv" >"$tmp/replay.txt" 2>&1
status=$?
[ "$status" -eq 1 ] || fail "replay without a cases table exited $status"
grep -q 'differential replay: FAILED: cases.tsv is missing; 0 of 1 pinned classes verified' "$tmp/replay.txt" \
    || fail "replay without a cases table omitted the verdict: $(cat "$tmp/replay.txt")"

# Case emission precedes reference installation. A failed install must
# report that judging never started even when the cases file is present.
mkdir "$tmp/no-judge"
cp "$tmp/out/cases.tsv" "$tmp/no-judge/cases.tsv"
touch "$tmp/no-judge/reference-install.log"
python3 "$PY" replay "$tmp/no-judge" --expect "$tmp/replay2.tsv" >"$tmp/replay.txt" 2>&1
status=$?
[ "$status" -eq 1 ] || fail "replay without a reference judge exited $status"
grep -q 'differential replay: FAILED: reference judging did not start; 0 of 1 pinned classes verified' "$tmp/replay.txt" \
    || fail "replay without a reference judge omitted the setup verdict: $(cat "$tmp/replay.txt")"

# The #230 pin names default-55 in its class, its listings and a clean control.
pin="$REPO/fuzz/differential-replay-230.tsv"
settings="$(python3 "$PY" replay --expect "$pin" --settings)" || fail "the #230 pin does not parse"
for want in fixture_run=kept fixture_digest=sha256:6edbb7c0675ce7735a49ec173c0d371d707847a4885946d2010c1ebad51f36d7 cases=80 first_seed=0 keep=default-55 'listings=backpointers extents'; do
    printf '%s\n' "$settings" | grep -qx "$want" || fail "the #230 pin lacks $want"
done
grep -qx $'default-55\tboth-clean\tnode\t\t.*' "$pin" \
    || fail "the #230 pin does not hold default-55 as both-clean under the newest reference"
grep -qx '#! control_clean default.img' "$pin" || fail "the #230 pin does not assert default.img's control clean"
# A missing_backpointer case is corroborated by the reference's own listings
# (#230): the lines below are those the reference printed for default-55 in
# control run 38761923257. The extent's pointer stays at 0:236:20 while its
# backpointer moved to 0:236:19 suboffset 65281, so the reference itself lists
# no backpointer where this crate looked.
k="$tmp/kept-bp"
mkdir -p "$k"
printf '{"id": "default-55", "detail": "extent 2147483894:1:U32_MAX: no backpointer at device sector 15124 offset 0"}\n' >"$k/case.json"
for image in original mutated; do
    printf '%s\n' 'u64s 7 type extent 2147483893:1:U32_MAX len 1 ver 0  : durability: 1 ' \
        "  ptr: default-55.img 0:236:19 gen 0" \
        'u64s 7 type extent 2147483894:1:U32_MAX len 1 ver 0  : durability: 1 ' \
        '  crc32: c_size 1 size 1 offset 0 nonce 0 csum crc32c 0:ef1a78c7  compress none' \
        "  ptr: default-55.img 0:236:20 gen 0" >"$k/$image.list-extents.txt"
done
printf '%s\n' 'u64s 9 type backpointer 0:991166464:0 len 0 ver 0  : bucket=0:236:20 btree=extents level=0 data_type=user suboffset=0 len=1 gen=0 pos=2147483894:1:U32_MAX' >"$k/original.list-backpointers.txt"
printf '%s\n' 'u64s 9 type backpointer 0:991166209:0 len 0 ver 0  : bucket=0:236:19 btree=extents level=0 data_type=user suboffset=65281 len=1 gen=0 pos=2147483894:1:U32_MAX' >"$k/mutated.list-backpointers.txt"
python3 "$PY" corroborate "$k" >"$tmp/corroborate.txt" 2>&1 \
    || fail "the reference's listings of default-55 did not corroborate its missing backpointer: $(cat "$tmp/corroborate.txt")"
cp -R "$k" "$tmp/kept-bp-recorded"
# The mutated image still listing the backpointer at the extent's pointer is
# a false positive of this crate's lookup, and must not corroborate.
cp "$k/original.list-backpointers.txt" "$k/mutated.list-backpointers.txt"
python3 "$PY" corroborate "$k" >"$tmp/corroborate.txt" 2>&1 \
    && fail "a backpointer the reference still lists at the extent's pointer corroborated a missing one"
grep -q 'mutated listing still has the backpointer for 2147483894:1:U32_MAX at 0:236:20' "$tmp/corroborate.txt" \
    || fail "the uncorroborated reason is not named: $(cat "$tmp/corroborate.txt")"
# An original that lacks the backpointer too cannot show it went missing.
: >"$k/original.list-backpointers.txt"
python3 "$PY" corroborate "$k" >"$tmp/corroborate.txt" 2>&1 \
    && fail "a backpointer the original never listed corroborated a missing one"
# The replay itself refuses a pinned missing_backpointer it cannot corroborate
# (#230): a pin listing neither, only backpointers or only extents fails
# uncorroborated, and so do the recorded listings with the original's
# backpointer gone or the mutated one's still present. The recorded
# default-55 listings, original present and mutated missing, pass. The case's
# class is stood in; its listings and the corroboration are the real ones.
r="$tmp/replay-bp"
mkdir -p "$r/kept"
cp -R "$tmp/kept-bp-recorded" "$r/kept/default-55"
for f in mutation.patch reference.txt original.fsck.txt mutated.fsck.txt; do : >"$r/kept/default-55/$f"; done
replay_bp() { # replay_bp <listings> [original|mutated]: a pin of default-55 with those listings
    { printf '#! fixture_run 38680345154\n#! fixture_digest sha256:0\n#! cases 80\n#! first_seed 0\n'
      [ -z "$1" ] || printf '#! listings %s\n' "$1"
      printf 'default-55\tours-only\tnode\tcheck:missing_backpointer\t#230\n'; } >"$r/pin.tsv"
    cp "$tmp/kept-bp-recorded/original.list-backpointers.txt" "$r/kept/default-55/original.list-backpointers.txt"
    cp "$tmp/kept-bp-recorded/mutated.list-backpointers.txt" "$r/kept/default-55/mutated.list-backpointers.txt"
    case "${2:-}" in
    original) : >"$r/kept/default-55/original.list-backpointers.txt" ;;
    mutated) cp "$tmp/kept-bp-recorded/original.list-backpointers.txt" "$r/kept/default-55/mutated.list-backpointers.txt" ;;
    esac
    python3 - "$PY" "$r" >"$tmp/replay-bp.txt" 2>&1 <<'PY'
import argparse, importlib.util, os, sys
spec = importlib.util.spec_from_file_location("differential", sys.argv[1])
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
case = {"id": "default-55", "fixture": "default.img", "structure": "node", "signature": "check:missing_backpointer"}
d.read_cases = lambda out: [case]
d.controls = lambda out, cases: {}
d.judged = lambda out, case, normal=None: {"verdict": "clean", "signature": ""}
d.verdict_class = lambda case, ref: "ours-only"
r = sys.argv[2]
sys.exit(d.replay(argparse.Namespace(expect=os.path.join(r, "pin.tsv"), settings=False, out=r)))
PY
}
for listings in '' 'backpointers' 'extents'; do
    replay_bp "$listings" && fail "a pinned missing_backpointer listing '${listings:-nothing}' passed uncorroborated"
    grep -q 'default-55: not corroborated: the pin does not list backpointers and extents' "$tmp/replay-bp.txt" \
        || fail "a pin listing '${listings:-nothing}' is not refused as uncorroborated: $(cat "$tmp/replay-bp.txt")"
done
replay_bp 'backpointers extents' \
    || fail "the recorded default-55 listings did not pass the replay: $(cat "$tmp/replay-bp.txt")"
grep -q "default-55: the reference's listings show the backpointer missing" "$tmp/replay-bp.txt" \
    || fail "the replay did not corroborate default-55: $(cat "$tmp/replay-bp.txt")"
replay_bp 'backpointers extents' original && fail "the replay passed with the original's backpointer missing"
grep -q 'not corroborated: the reference.s original listing has no backpointer' "$tmp/replay-bp.txt" \
    || fail "the missing original is not named: $(cat "$tmp/replay-bp.txt")"
replay_bp 'backpointers extents' mutated && fail "the replay passed with the mutated backpointer still present"
grep -q 'not corroborated: the reference.s mutated listing still has the backpointer' "$tmp/replay-bp.txt" \
    || fail "the still-present mutated backpointer is not named: $(cat "$tmp/replay-bp.txt")"
# A control is clean only when it exits 0 and prints no finding (#230): under
# -n the reference exits 0 after a repair it made in memory, so an exit 0
# alone must not let control_clean pass. The stand-in's control on tiny.img
# exits 0 and prints the bitmap note and scheduled recovery pass the reference
# prints on block4k; every other line it prints is a clean image's.
grep -v '^#! listings' "$tmp/replay2.tsv" | sed 's/repair failure/repair success/' >"$tmp/replay4.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay4.tsv" >"$tmp/replay.txt" 2>&1 \
    || fail "the replay of a kept case in its class failed: $(cat "$tmp/replay.txt")"
# The positive case: a control that prints only a clean image's lines is clean.
cp "$tmp/replay4.tsv" "$tmp/replay5.tsv"
printf '#! control_clean clean.img\n' >>"$tmp/replay5.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay5.tsv" >"$tmp/replay.txt" 2>&1 \
    || fail "the replay refused a control that printed only a clean image's lines: $(cat "$tmp/replay.txt")"
printf '#! control_clean tiny.img\n' >>"$tmp/replay4.tsv"
python3 "$PY" replay "$tmp/out" --expect "$tmp/replay4.tsv" >"$tmp/replay.txt" 2>&1 \
    && fail "the replay called a control clean that exits 0 and prints findings"
grep -q 'tiny.img: its unchanged control is not clean' "$tmp/replay.txt" \
    || fail "the control that is not clean is not named: $(cat "$tmp/replay.txt")"

for id in tiny-987654 tiny-876543 tiny-765432; do
    [ ! -e "$tmp/out/ref/$id.txt" ] || fail "$id: the reference crashed, hung or faulted, and its output was kept"
    [ ! -e "$tmp/out/patches/$id.patch" ] || fail "$id: the reference crashed, hung or faulted, and its patch was kept"
done
[ ! -d "$tmp/out/scratch" ] || [ -z "$(ls -A "$tmp/out/scratch")" ] || fail "scratch images were left behind"

printf 'ref-only\tnode\tchecksum error at btree node # offset #: repair success (rewriting node)\t#0\n' >"$tmp/baseline"
printf 'ours-only\t*\topen:bad-checksum(superblock)\texpected\n' >>"$tmp/baseline"
classify() {
    python3 "$PY" classify "$tmp/out" --baseline "$tmp/baseline" --report "$tmp/report.md" --version 9.9 >"$tmp/stdout" 2>&1
}

classify && fail "a disagreement class missing from the baseline passed: $(cat "$tmp/stdout")"
grep -q 'NEW ref-only / jset / bad btree header at #, fixing' "$tmp/stdout" ||
    fail "the new class is not named on stdout: $(cat "$tmp/stdout")"
# Both unchanged controls are counted: tiny-control and clean-control.
for want in '|both clean|2|' '|both found something|1|' "|the reference found something; this crate called it clean|2|" \
    '|this crate found something; the reference did not|1|' '|the reference crashed, hung or faulted (counts only)|3|'; do
    tr -d ' ' <"$tmp/report.md" | grep -qF "$(printf '%s' "$want" | tr -d ' ')" || fail "the report does not count $want"
done
grep -q 'tiny-control.img has 608k btree buckets' "$tmp/report.md" ||
    fail "the report does not show what the reference printed on the fixture unchanged"
for secret in 987654 876543 765432 thing.c; do
    ! grep -q "$secret" "$tmp/report.md" "$tmp/stdout" || fail "the report or stdout names $secret, of a case the reference crashed on"
done

printf 'ref-only\tjset\tbad btree header at #, fixing\t#0\n' >>"$tmp/baseline"
classify || fail "every class is in the baseline, and the run failed: $(cat "$tmp/stdout")"

# The committed baseline parses and records the #994 and #1009 inline-data
# checksum classes as reference-checker gaps, not defects in this crate.
python3 - "$PY" "$REPO/fuzz/differential-baseline.tsv" >"$tmp/committed-baseline.txt" 2>&1 <<'PY' || fail "the committed baseline does not cover #994: $(cat "$tmp/committed-baseline.txt")"
import importlib.util, sys
spec = importlib.util.spec_from_file_location("differential", sys.argv[1])
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
known = d.read_baseline(sys.argv[2])
key = ("ours-only", "node", "walk-read:bad-checksum(inline data)")
assert d.baseline_key(known, key) == key, "the committed baseline lacks the #994 inline-data checksum class"
assert known[key].startswith("#994:"), known[key]
assert "not a defect" in known[key], known[key]
key = ("ours-only", "key-value", "walk-read:bad-checksum(inline data)")
assert d.baseline_key(known, key) == key, "the committed baseline lacks the #1009 key-value inline-data checksum class"
assert known[key].startswith("#1009:"), known[key]
assert "not a defect" in known[key], known[key]
key = ("ref-only", "unchanged", "journal_replay...journal replay: to journal order at entry #, memory short")
assert d.baseline_key(known, key) == key, "the committed baseline lacks the #1003 journal-replay memory-short class"
assert known[key].startswith("#1003:"), known[key]
assert "ref-only, unchanged" in known[key], known[key]
PY

# A control this crate calls damaged.
cp "$tmp/out/cases.tsv" "$tmp/cases.tsv"
awk -F'\t' -v OFS='\t' '$1 == "tiny-control" { $6 = "found" } 1' "$tmp/cases.tsv" >"$tmp/out/cases.tsv"
classify && fail "a control that is not clean to both passed"
grep -q 'control(s) not clean to both' "$tmp/stdout" || fail "the control is not named: $(cat "$tmp/stdout")"
cp "$tmp/cases.tsv" "$tmp/out/cases.tsv"

# A panic here.
printf 'tiny-9\ttiny.img\t9\tunchanged\t(the case panicked)\tpanicked\tpanic at src/x.rs:1\tboom\n' >>"$tmp/out/cases.tsv"
classify && fail "a panic in this crate passed"

# The same reference everywhere.
versions="$(grep -h '^REF_VERSION=' "$REPO/scripts/vm-setup.sh" "$REPO/scripts/kernel-oracle.sh" \
    "$REPO/scripts/differential-fuzz.sh" | sort -u)"
[ "$(printf '%s\n' "$versions" | wc -l | tr -d ' ')" = 1 ] ||
    fail "the reference tools' version differs between vm-setup.sh, kernel-oracle.sh and differential-fuzz.sh: $versions"

# Lines the reference 1.39.7 printed in the nightly run of 648 cases. On
# aged.img seed 3 (exit 0) its only line outside the usual ones was a pass's
# progress broken by its own header; the rest are real findings it printed
# behind a pass's progress or alone, and must stay findings.
python3 - "$PY" >"$tmp/recorded.txt" 2>&1 <<'PY' || fail "a recorded reference line is judged wrong: $(cat "$tmp/recorded.txt")"
import importlib.util, sys
spec = importlib.util.spec_from_file_location("differential", sys.argv[1])
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
bad = 0
for line in (
    "check_allocations...Running userspace offline fsck",
):
    if d.findings(line):
        print(f"a pass's progress broken by the reference's header is a finding: {line!r}")
        bad += 1
for line in (
    "  Doing compatible version upgrade from per_dev_fragmentation_lru (1.39) to inline_data_csum (1.40)",
):
    if d.findings(line):
        print(f"a clean image's compatible version upgrade is a finding: {line!r}")
        bad += 1
for line in (
    "check_btree_backpointers...backpointer for nonexistent alloc key: 0:4398046511103:0",
    "check_alloc_info...hole in alloc btree missing in freespace btree",
    "check_extents...incorrect i_sectors: got 18446744073709551615, should be 1",
    "invalid bkey in btree_node btree=logged_ops level=0: u64s 7 type inode_alloc_cursor 1:1:0 len 1 ver 0  : min 2147483648 max 9223372036854775807 consumed 314 idx 2147483962 generation 0",
    "  size != 0, deleting",
    "  bkey_size_nonzero    1",
    # Not recorded: a pass's progress with nothing after it is no usual line.
    "check_allocations...",
):
    if d.findings(line) != [line]:
        print(f"a real finding is not a finding: {line!r}")
        bad += 1
sys.exit(bad)
PY

# The reference's output is read as a stream (run 46541103012): a repeated line
# is kept once, a long stream keeps its start and its end, and a run past its
# deadline is stopped with its children and reads as status 124.
python3 - "$PY" >"$tmp/bounded.txt" 2>&1 <<'PY' || fail "the reference's output is not read as a bounded stream: $(cat "$tmp/bounded.txt")"
import importlib.util, sys, time
spec = importlib.util.spec_from_file_location("differential", sys.argv[1])
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
st, text = d.bounded_run(["sh", "-c", "echo first; yes 'reconstructing subvol 1' | head -n 200000; echo last; exit 3"], 60)
assert (st, text) == (3, "first\nreconstructing subvol 1\nlast\n"), (st, text[:200])
st, text = d.bounded_run(["sh", "-c", "seq 1 2000000; echo the end"], 60)
assert st == 0 and text.startswith("1\n2\n") and text.endswith("the end\n"), (st, len(text))
assert len(text) <= d.KEPT_HEAD + d.KEPT_TAIL, len(text)
st, text = d.bounded_run(
    ["sh", "-c", "seq 1 2000000; echo BUG; seq 2000001 2300000"],
    60,
    reject=d.INTERNAL.search,
)
assert (st, text) == (0, None), "an internal fault in omitted output was retained"
t = time.monotonic()
assert d.bounded_run(["sh", "-c", "echo x; sleep 60"], 1) == (124, "")
assert time.monotonic() - t < 30, "a child holding the pipe kept the read open"
PY

if [ "$fails" -gt 0 ]; then
    echo "differential-fuzz-classifies: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  the differential classifier counts by printed findings, fails on a new class and keeps nothing of a reference crash"
