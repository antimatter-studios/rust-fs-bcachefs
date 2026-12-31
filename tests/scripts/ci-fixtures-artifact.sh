#!/usr/bin/env bash
#
# ci-fixtures-artifact.sh -- the fixtures artifact is checked before it is
# unpacked (#898). A merge-queue run downloaded a truncated fixtures.tar.gz
# and failed in coverage as `tar: Unexpected EOF in archive`, naming neither
# the artifact nor the transfer. The fixtures job records the tarball's digest
# with the artifact, and every job that unpacks it checks that digest first.
#
#   bash tests/scripts/ci-fixtures-artifact.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$REPO/scripts/unpack-fixtures.sh"

fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

work="$(mktemp -d "${TMPDIR:-/tmp}/fixtures-artifact.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# The stand-in transfer: a valid tarball with its recorded digest, and a short
# copy of the same bytes with the digest the fixtures job recorded.
mkdir -p "$work/source/fixtures"
printf 'a fixture\n' >"$work/source/fixtures/default.img"
tar -czf "$work/fixtures.tar.gz" -C "$work/source" fixtures
digest="$(sha256_of "$work/fixtures.tar.gz")"
printf '%s  fixtures.tar.gz\n' "$digest" >"$work/fixtures.tar.gz.sha256"
size="$(wc -c <"$work/fixtures.tar.gz")"
head -c "$((size / 2))" "$work/fixtures.tar.gz" >"$work/short.tar.gz"

[ -f "$SCRIPT" ] || {
    fail "scripts/unpack-fixtures.sh is missing: the fixtures artifact has no digest check"
    echo "ci-fixtures-artifact: $fails check(s) failed"
    exit 1
}

# An intact artifact unpacks.
mkdir -p "$work/intact-temp" "$work/intact-dest"
cp "$work/fixtures.tar.gz" "$work/fixtures.tar.gz.sha256" "$work/intact-temp/"
out="$(cd "$work" && RUNNER_TEMP="$work/intact-temp" bash "$SCRIPT" "$work/intact-dest" 2>&1)"
rc=$?
if [ "$rc" -eq 0 ] && [ "$(cat "$work/intact-dest/fixtures/default.img" 2>/dev/null)" = "a fixture" ]; then
    ok "an intact fixtures artifact unpacks"
else
    fail "an intact fixtures artifact did not unpack (exit $rc): $out"
fi

# A truncated artifact is refused before tar runs, naming the transfer.
mkdir -p "$work/short-temp" "$work/short-dest"
cp "$work/short.tar.gz" "$work/short-temp/fixtures.tar.gz"
cp "$work/fixtures.tar.gz.sha256" "$work/short-temp/fixtures.tar.gz.sha256"
out="$(cd "$work" && RUNNER_TEMP="$work/short-temp" bash "$SCRIPT" "$work/short-dest" 2>&1)"
rc=$?
if [ "$rc" -ne 0 ] && printf '%s' "$out" | grep -q 'fixtures artifact' &&
   printf '%s' "$out" | grep -q 'sha256:' &&
   ! printf '%s' "$out" | grep -qi 'unexpected end of file' &&
   [ ! -e "$work/short-dest/fixtures/default.img" ]; then
    ok "a truncated fixtures artifact is refused, naming the transfer"
else
    fail "a truncated fixtures artifact was not refused by its digest (exit $rc): $out"
fi

# A digest that disagrees with the bytes is refused too.
mkdir -p "$work/wrong-temp" "$work/wrong-dest"
cp "$work/fixtures.tar.gz" "$work/wrong-temp/"
printf '%064d  fixtures.tar.gz\n' 0 >"$work/wrong-temp/fixtures.tar.gz.sha256"
out="$(cd "$work" && RUNNER_TEMP="$work/wrong-temp" bash "$SCRIPT" "$work/wrong-dest" 2>&1)"
rc=$?
if [ "$rc" -ne 0 ] && printf '%s' "$out" | grep -q 'sha256:' &&
   [ ! -e "$work/wrong-dest/fixtures/default.img" ]; then
    ok "a fixtures artifact with the wrong digest is refused"
else
    fail "a fixtures artifact with the wrong digest was accepted (exit $rc): $out"
fi

# A missing digest is not presented as a complete artifact.
mkdir -p "$work/none-temp" "$work/none-dest"
cp "$work/fixtures.tar.gz" "$work/none-temp/"
out="$(cd "$work" && RUNNER_TEMP="$work/none-temp" bash "$SCRIPT" "$work/none-dest" 2>&1)"
rc=$?
if [ "$rc" -ne 0 ] && printf '%s' "$out" | grep -q 'fixtures artifact' &&
   [ ! -e "$work/none-dest/fixtures/default.img" ]; then
    ok "a fixtures artifact with no recorded digest is refused"
else
    fail "a fixtures artifact with no recorded digest was accepted (exit $rc): $out"
fi

# The workflow records the digest with the artifact and every job that unpacks
# the fixtures checks it through the script.
if python3 - "$REPO/.github/workflows/ci.yml" <<'PY'
import sys, yaml
doc = yaml.safe_load(open(sys.argv[1]))
jobs = doc["jobs"]
fixtures = jobs["fixtures"]
uploads = [s for s in fixtures.get("steps", [])
           if str(s.get("uses", "")).startswith("actions/upload-artifact")
           and (s.get("with") or {}).get("name") == "fixtures"]
assert uploads, "the fixtures job uploads no fixtures artifact"
paths = str((uploads[0].get("with") or {}).get("path", ""))
assert "fixtures.tar.gz.sha256" in paths, "the fixtures artifact carries no recorded digest"
runs = "\n".join(str(s.get("run", "")) for s in fixtures.get("steps", []))
assert "fixtures.tar.gz.sha256" in runs, "the fixtures job never records the artifact's digest"
assert "sha256sum" in runs or "shasum -a 256" in runs, "the fixtures job records no sha256"
download = []
for name, job in jobs.items():
    steps = job.get("steps") or []
    for s in steps:
        if str(s.get("uses", "")).startswith("actions/download-artifact") \
           and (s.get("with") or {}).get("name") == "fixtures":
            download.append(name)
            unpack = [u for u in steps if "unpack" in str(u.get("name", "")).lower()]
            assert unpack, f"{name} downloads fixtures and has no unpack step"
            text = "\n".join(str(u.get("run", "")) for u in unpack)
            assert "scripts/unpack-fixtures.sh" in text, f"{name} does not check the fixtures digest"
            assert "tar -xzf" not in text, f"{name} still unpacks the fixtures without checking the digest"
            break
assert set(download) == {"oracle", "test-arm64", "cli", "cli-windows-x86_64", "cli-windows-arm64", "coverage"}, download
PY
then
    ok "the workflow records the fixtures digest and every unpacker checks it"
else
    fail "the workflow does not check the fixtures artifact digest before unpacking"
fi

if [ "$fails" -eq 0 ]; then
    echo "ci-fixtures-artifact: all checks passed"
    exit 0
fi
echo "ci-fixtures-artifact: $fails check(s) failed"
exit 1
