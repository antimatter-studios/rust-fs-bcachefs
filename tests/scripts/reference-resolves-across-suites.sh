#!/usr/bin/env bash
# The reference is the newest version across the release and the snapshot suite
# (#874, #897), and what is installed is what the index naming it recorded.
#
# No network: a stand-in curl serves a repository from a directory, and a
# stand-in apt-get records what it was asked to install.
#
#   bash tests/scripts/reference-resolves-across-suites.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
ok() { :; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/reference-suites.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/repo/pool"
unset REFERENCE_VERSION
export REFERENCE_REPO_BASE=https://reference.invalid SERVED="$tmp/repo" INSTALLED="$tmp/installed"

cat >"$tmp/bin/curl" <<'STUB'
#!/usr/bin/env bash
dest=
while [ "$#" -gt 0 ]; do
    case "$1" in
        -o) dest="$2"; shift ;;
        https://*) url="$1" ;;
    esac
    shift
done
file="$SERVED/${url#https://reference.invalid/}"
[ -f "$file" ] || { [ -z "$dest" ] || echo 404; exit 22; }
if [ -n "$dest" ]; then cp "$file" "$dest"; echo 200; else cat "$file"; fi
STUB
cat >"$tmp/bin/dpkg" <<'STUB'
#!/usr/bin/env bash
echo amd64
STUB
cat >"$tmp/bin/apt-get" <<'STUB'
#!/usr/bin/env bash
for arg in "$@"; do
    case "$arg" in *.deb) echo "${arg##*/}" >>"$INSTALLED" ;; esac
done
STUB
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"

sha() { python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"; }
# publish SUITE VERSION: the tools and the keyring they need, one record each.
# The last record of an index ends without a blank line, as a file may.
publish() {
    local index="$SERVED/dists/bcachefs-tools-$1/main/binary-amd64/Packages" pkg
    mkdir -p "${index%/*}"
    for pkg in bcachefs-archive-keyring bcachefs-tools; do
        echo "$pkg $2" >"$SERVED/pool/${pkg}_$2.deb"
        [ ! -s "$index" ] || echo >>"$index"
        {
            echo "Package: $pkg"
            echo "Version: 1:$2"
            [ "$pkg" != bcachefs-tools ] || echo "Depends: libc6 (>= 2.39), bcachefs-archive-keyring (= 1:$2)"
            echo "Filename: pool/${pkg}_$2.deb"
            echo "SHA256: $(sha "$SERVED/pool/${pkg}_$2.deb")"
        } >>"$index"
    done
}
resolve() { bash "$REPO/scripts/oracle/reference-version.sh" amd64 2>"$tmp/err"; }
install() { rm -f "$INSTALLED"; bash "$REPO/scripts/oracle/install-reference-debs.sh" "$1" bcachefs-tools >"$tmp/out" 2>&1; }
expect() { # WHAT WANT
    local got
    got="$(resolve)"
    if [ "$got" = "$2" ]; then ok "$1: $2"; else fail "$1: resolved '$got', not $2: $(cat "$tmp/err")"; fi
}

publish release 1.40.1
publish release 1.40.2
if resolve >/dev/null; then fail "an unreadable snapshot suite was passed over"; else ok "an unreadable suite stops the run"; fi
if install latest; then fail "the installer passed over an unreadable suite"; else ok "the installer stops too"; fi

snap=1.40.2+git20261222064108.bb3d65943e74
publish snapshot "$snap"
publish snapshot 1.40.2+git20261219172325.08d32dff87f0
expect "a snapshot after the newest release" "$snap"
if install "$(resolve)" && [ "$(sort "$INSTALLED")" = "bcachefs-archive-keyring_$snap.deb
bcachefs-tools_$snap.deb" ]; then
    ok "the snapshot and its own keyring are installed"
else
    fail "the snapshot was not installed with its keyring: $(cat "$tmp/out" "$INSTALLED" 2>/dev/null)"
fi
grep -q "bcachefs-tools_$snap.deb verified, SHA-256 $(sha "$SERVED/pool/bcachefs-tools_$snap.deb")" "$tmp/out" ||
    fail "the install does not record the digest it checked: $(cat "$tmp/out")"
# podman's image build starts RUN with an fd 3 of its own that cannot be written
# (run 51066398405), and fd 3 is where the installer looks for its caller's log.
run_line="$(awk '/^RUN /{p=1} p' "$REPO/scripts/oracle/Dockerfile.bcachefs" | grep -o 'bash /tmp/install-reference-debs.sh .*[^\\ ]')"
run_line="${run_line/\/tmp\/install-reference-debs.sh/\"$REPO/scripts/oracle/install-reference-debs.sh\"}"
rm -f "$INSTALLED"
if REF_VERSION="$snap" bash -c "$run_line" 3</dev/null >"$tmp/out" 2>&1 && [ -e "$INSTALLED" ]; then
    ok "the image's install does not depend on an inherited fd 3"
else
    fail "the image's install fails when RUN starts with a read-only fd 3: $run_line: $(cat "$tmp/out")"
fi
if install 1.40.1; then ok "a version only the release suite lists installs"; else fail "1.40.1 did not install: $(cat "$tmp/out")"; fi

echo tampered >"$SERVED/pool/bcachefs-tools_$snap.deb"
if install latest || [ -e "$INSTALLED" ]; then fail "other bytes than the index records reached apt"; else ok "other bytes than the index records are refused"; fi

publish release 1.40.10
expect "a release after the newest snapshot" 1.40.10

[ "$(REFERENCE_VERSION=$snap resolve)" = "$snap" ] && ok "the version a build resolved is passed on" ||
    fail "REFERENCE_VERSION was not the answer"
if REFERENCE_VERSION='1.40 x' resolve >/dev/null; then fail "a malformed version was accepted"; else ok "a malformed version is refused"; fi

# The installer runs alone in a container and holds its own copy of the list.
lists="$(grep -h '^SUITES=' "$REPO/scripts/oracle/reference-version.sh" "$REPO/scripts/oracle/install-reference-debs.sh")"
[ "$(wc -l <<<"$lists" | tr -d ' ')" = 2 ] && [ "$(sort -u <<<"$lists" | wc -l | tr -d ' ')" = 1 ] &&
    ok "both scripts read the same suites" || fail "the scripts name different suites: $lists"

# An image tag cannot hold a snapshot's `+`.
# shellcheck disable=SC2034 # read by the line under test
PIN="$snap"
eval "$(grep '^IMAGE=' "$REPO/scripts/oracle/build.sh")"
[[ "${IMAGE:-}" =~ ^bcachefs-oracle:[A-Za-z0-9_][A-Za-z0-9_.-]*$ ]] && ok "the image tag is a valid one" ||
    fail "not an image tag: ${IMAGE:-none}"

if [ "$fails" -gt 0 ]; then
    echo "reference-resolves-across-suites: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  the reference is the newest across both suites, and its bytes are checked"
