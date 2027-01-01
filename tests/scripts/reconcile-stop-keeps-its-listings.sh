#!/usr/bin/env bash
# A fixture build that stops in the reconcile set keeps what the set recorded
# (#931): its listings and its replay record, reconcile.*.txt.
#
# A failed build packs no fixtures, so what it wrote goes with the runner
# unless a step of ci.yml's fixtures job uploads it. Without the extents
# listing, a build with no reconcile_work key cannot be told apart: writes lost
# before the mount was killed leave no extent, and a reference that queued no
# work leaves extents with no key.
#
# This runs the real set, selected from scripts/guest-build-fixtures.sh with
# the real supervisor and mount helpers, over stand-ins for the reference tools
# and the mount. It then takes the paths ci.yml uploads after a failure and
# looks them up in the tree the stopped set left behind. It needs no VM, and it
# checks what is kept, not the format.
#
#   bash tests/scripts/reconcile-stop-keeps-its-listings.sh
set -uo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

sandbox="$(mktemp -d "${TMPDIR:-/tmp}/reconcile-stop.XXXXXX")"
trap 'rm -rf -- "$sandbox"' EXIT

set_script="$sandbox/set.sh"
python3 -B - "$repo" "$set_script" <<'PY' || { echo "FAIL  the reconcile set could not be selected" >&2; exit 1; }
import importlib.util, sys
repo, dest = sys.argv[1], sys.argv[2]
spec = importlib.util.spec_from_file_location("repro", repo + "/scripts/guest-repro-crc128-overwrite.py")
repro = importlib.util.module_from_spec(spec)
spec.loader.exec_module(repro)
source = open(repo + "/scripts/guest-build-fixtures.sh").read()
parts = [
    repro.section(source, "#!/usr/bin/env bash\n", "# name | formatter options\n"),
    repro.section(source, "fuse_mount() { # IMAGE OPTIONS LOG\n",
                  'step "aged (mounted and aged by the reference implementation)"\n'),
    repro.section(source,
                  'step "reconcile (background compression, written with reconcile off)"\n',
                  "# Stripe pointers link an extent to an erasure-coding stripe"),
]
open(dest, "w").write("".join(parts))
PY
printf 'step() { :; }\n' >"$sandbox/watchdog.sh"

# The stand-ins: one script, named for each tool it replaces.
tools="$sandbox/bin"
mkdir "$tools"
cat >"$tools/stand-in" <<'STANDIN'
#!/usr/bin/env bash
set -u
case "$(basename "$0")" in
    bcachefs-ref)
        op="$1"
        shift
        case "$op" in
            fusemount)
                : >"$FIXTURE_CASE/mounted"
                exec /bin/sleep 300
                ;;
            fsck)
                echo "stand-in checker $1"
                case "$FIXTURE_SCENARIO $1" in
                    "replay-refused -y" | "check-refused -n") exit 4 ;;
                esac
                ;;
            list)
                # list -b BTREE IMAGE
                echo "stand-in listing of $2"
                case "$FIXTURE_SCENARIO $2" in
                    "no-work reconcile_work" | "no-phys reconcile_work_phys") ;;
                    *" reconcile_work"*) echo 'u64s 5 type set 4096:128:U32_MAX len 0 ver 0' ;;
                esac
                ;;
            *) echo "stand-in $op" ;;
        esac
        ;;
    findmnt) [ -f "$FIXTURE_CASE/mounted" ] && echo 1000 ;;
    mountpoint) [ -f "$FIXTURE_CASE/mounted" ] ;;
    fusermount3 | umount) rm -f "$FIXTURE_CASE/mounted" ;;
    cp) /bin/cp "$2" "$3" ;;                  # cp --sparse=always SOURCE DESTINATION
    truncate) printf 'stand-in image\n' >"$3" ;; # truncate -s SIZE PATH
    sleep | sync) ;;
esac
STANDIN
chmod +x "$tools/stand-in"
for tool in bcachefs-ref findmnt mountpoint fusermount3 umount cp truncate sleep sync; do
    ln -s stand-in "$tools/$tool"
done

# run_set NAME: the set over stand-ins, bounded, writing where a build's share
# is in a checkout. setsid and timeout come from the support directory only on a
# host that has neither.
run_set() {
    case_dir="$sandbox/$1"
    out="$case_dir/checkout/.vm-share/fixtures"
    mkdir -p "$case_dir/ref" "$out"
    status=0
    output="$(
        PATH="$tools:$PATH:$repo/tests/scripts/support" \
            FIXTURE_CASE="$case_dir" FIXTURE_SCENARIO="$1" \
            BCACHEFS_REF_ROOT="$case_dir/ref" BCACHEFS_FIXTURE_OUT="$out" \
            BCACHEFS_FIXTURE_WATCHDOG="$sandbox/watchdog.sh" \
            timeout --kill-after=5s 60s bash "$set_script" 2>&1
    )" || status=$?
}

# stopped NAME MESSAGE FILE...: the set exits 1 saying MESSAGE, and ci.yml keeps
# each FILE and everything else the set recorded, and no image.
stopped() {
    local name="$1" message="$2" lost
    shift 2
    run_set "$name"
    [ "$status" = 1 ] || fail "$name: the set exited $status, not 1: $output"
    case "$output" in
        *"$message"*) ;;
        *) fail "$name: the set did not say '$message': $output" ;;
    esac
    lost="$(python3 -B - "$repo/.github/workflows/ci.yml" "$case_dir/checkout" "$@" <<'PY'
import glob, os, re, sys
import yaml
workflow, checkout, wanted = sys.argv[1], sys.argv[2], set(sys.argv[3:])
steps = yaml.safe_load(open(workflow))["jobs"]["fixtures"]["steps"]
build = next(i for i, s in enumerate(steps) if s.get("run") == "chore fixtures")
kept = set()
for s in steps[build + 1:]:
    # Only a step that says so runs once the build has failed.
    if not re.search(r"(?<!!)\b(failure|always)\(\)", str(s.get("if", ""))):
        continue
    if not s.get("uses", "").startswith("actions/upload-artifact@"):
        continue
    for path in s["with"]["path"].split():
        kept |= {os.path.basename(p) for p in glob.glob(os.path.join(checkout, path))}
written = set(os.listdir(os.path.join(checkout, ".vm-share/fixtures")))
wanted |= {n for n in written if n.startswith("reconcile.") and n.endswith(".txt")}
problems = [f"{n} (never written)" if n not in written else n for n in sorted(wanted - kept)]
problems += [f"{n} (an image, and kept)" for n in sorted(kept) if n.endswith(".img")]
print(", ".join(problems))
PY
    )" || lost="ci.yml's fixtures job could not be read"
    [ -z "$lost" ] || fail "$name: the build stopped and ci.yml does not keep: $lost"
}

# The control: with a key in both btrees the set goes on and publishes.
run_set good
[ "$status" = 0 ] || fail "good: the set failed with a key in both btrees (status $status): $output"
[ -f "$out/reconcile.img" ] || fail "good: the image was not published"

listings=(reconcile.replay.txt reconcile.extents.txt reconcile.reconcile_work.txt reconcile.reconcile_work_phys.txt)
stopped no-work "the reference lister shows no reconcile_work key" "${listings[@]}"
stopped no-phys "the reference lister shows no reconcile_work_phys key" "${listings[@]}"
stopped replay-refused "the reference checker could not replay reconcile" reconcile.replay.txt
stopped check-refused "the reference checker did not pass reconcile" "${listings[@]}" reconcile.fsck.txt

if [ "$fails" -gt 0 ]; then
    echo "reconcile-stop-keeps-its-listings: $fails check(s) failed" >&2
    exit 1
fi
echo "reconcile-stop-keeps-its-listings: all checks passed"
