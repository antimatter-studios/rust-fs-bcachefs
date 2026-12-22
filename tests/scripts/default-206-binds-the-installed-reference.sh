#!/usr/bin/env bash
# The default-206 proof names the reference package that is installed.
#
# A snapshot of the reference is versioned RELEASE+gitDATE.COMMIT, while its
# own `bcachefs version` prints RELEASE alone. The proof's grader accepts only
# evidence naming the exact version that was resolved, so evidence taken from
# the tool's own print refused every snapshot (run 51082469911).
#
# The live script runs in a sandbox up to its evidence, over a stand-in
# repository, package manager, emitter and judge. No network, no container.
#
#   bash tests/scripts/default-206-binds-the-installed-reference.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/default-206-reference.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
box="$tmp/repo"
mkdir -p "$tmp/bin" "$tmp/state" "$box/scripts/oracle" "$box/.vm-share/fixtures" "$box/target/release/examples"
cp "$REPO/scripts/pinned-default74-reference.sh" "$box/scripts/"
cp "$REPO/scripts/oracle/reference-version.sh" "$box/scripts/oracle/"
echo image >"$box/.vm-share/fixtures/default.img"
echo pin >"$box/.vm-share/fixtures-pin"

# The installer has its own test; here it installs what $INSTALLS names.
cat >"$box/scripts/oracle/install-reference-debs.sh" <<'STUB'
echo "asked for $1" >"$STATE/asked"
echo "Setting up bcachefs-tools (1:$INSTALLS) ..."
STUB
cat >"$box/target/release/examples/differential" <<'STUB'
#!/usr/bin/env bash
printf 'default-206\tdefault.img\t206\t0\tnode\tfound\tcheck:extent_data\n' >"$2/cases.tsv"
printf 'default-control\tdefault.img\t-\t0\tnone\tclean\t-\n' >>"$2/cases.tsv"
STUB
# The judge: both images are accepted.
cat >"$box/scripts/differential-fuzz.py" <<'STUB'
import pathlib, sys
ref = pathlib.Path(sys.argv[2]) / "ref"
ref.mkdir()
for case in ("default-control", "default-206"):
    (ref / (case + ".status")).write_text("0\n")
STUB
cat >"$tmp/bin/docker" <<'STUB'
#!/usr/bin/env bash
[ "$1" = exec ] && [ "$2" = -i ] || exit 0
shift 3
exec "$@"
STUB
cat >"$tmp/bin/timeout" <<'STUB'
#!/usr/bin/env bash
shift
exec "$@"
STUB
cat >"$tmp/bin/bcachefs" <<'STUB'
#!/usr/bin/env bash
[ "$1" = version ] && echo "$REPORTS"
STUB
# The package database prints the epoch, as Debian's does.
cat >"$tmp/bin/dpkg-query" <<'STUB'
#!/usr/bin/env bash
echo "1:$INSTALLS"
STUB
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/cargo"
chmod +x "$tmp/bin/"* "$box/target/release/examples/differential"

# prove RESOLVED INSTALLED REPORTED: run the proof up to its evidence.
prove() {
    rm -rf "$box/tmp" "$tmp/state/asked"
    PATH="$tmp/bin:$PATH" STATE="$tmp/state" PIN_DIGEST=pin REFERENCE_VERSION="$1" INSTALLS="$2" REPORTS="$3" \
        bash "$box/scripts/pinned-default74-reference.sh" >"$tmp/out" 2>&1
    [ "$(cat "$tmp/state/asked" 2>/dev/null)" = "asked for $1" ] ||
        fail "the proof did not install the resolved reference $1: $(cat "$tmp/out")"
}
# The line the grader requires, exactly once.
bound() {
    [ "$(grep -cxF "reference bcachefs-tools $1: $1" "$box/tmp/default74-reference/evidence.txt" 2>/dev/null)" = 1 ]
}
named() { grep '^reference bcachefs-tools' "$box/tmp/default74-reference/evidence.txt" 2>/dev/null || tail -n 1 "$tmp/out"; }

snap=1.40.2+git20261222064108.bb3d65943e74
prove "$snap" "$snap" 1.40.2
bound "$snap" || fail "an installed snapshot is not bound to its version: $(named)"

prove 1.40.10 1.40.10 1.40.10
bound 1.40.10 || fail "an installed release is not bound to its version: $(named)"

prove "$snap" 1.40.2+git20261219172325.08d32dff87f0 1.40.2
! bound "$snap" || fail "another snapshot of the same release was taken for $snap"

prove "$snap" "$snap" 1.39.7
! bound "$snap" || fail "a tool of another release was taken for $snap"

prove 1.40.10 1.40.10 1.40.1
! bound 1.40.10 || fail "a tool reporting 1.40.1 was taken for release 1.40.10"

if [ "$fails" -gt 0 ]; then
    echo "default-206-binds-the-installed-reference: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  the default-206 proof names the reference package that is installed"
