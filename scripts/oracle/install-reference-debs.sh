#!/usr/bin/env bash
# Install the reference packages from apt.bcachefs.org, inside a Debian 13
# container (never on a workstation: docs/clean-room.md, S10).
#
#   bash install-reference-debs.sh VERSION PACKAGE...
#
# VERSION is `latest` (the newest version either suite's index lists) or an exact
# version an index still lists, which is what callers pass, resolved by
# scripts/oracle/reference-version.sh. The release and the snapshot suite share
# one pool, and both indexes are read. Each package is downloaded from the path
# its index names and checked against the SHA-256 that index records for it, so
# there is no hand-kept digest table to go stale when upstream moves on (#874).
set -euo pipefail

if [ "$#" -lt 2 ]; then
    echo "usage: $0 VERSION PACKAGE..." >&2
    exit 2
fi
version="$1"
shift

REPO_BASE="${REFERENCE_REPO_BASE:-https://apt.bcachefs.org/trixie}"
# The same list as scripts/oracle/reference-version.sh. This script runs alone
# in a container, so it holds its own copy.
SUITES="bcachefs-tools-release bcachefs-tools-snapshot"

export DEBIAN_FRONTEND=noninteractive
if ! command -v curl >/dev/null || [ ! -e /etc/ssl/certs/ca-certificates.crt ]; then
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null
fi

# The kernel oracle forwards only these diagnostics, keeping apt and compiler
# output in the disposable container.
if ! { : >&3; } 2>/dev/null; then
    exec 3>&2
fi

download() {
    local url="$1" dest="$2" status=0
    http_status="$(curl -fsSL --retry 5 --retry-delay 2 --write-out '%{http_code}' \
        -o "$dest" "$url")" || status=$?
    if [ "$status" -ne 0 ]; then
        printf 'install-reference-debs: download of %s failed (HTTP %s, curl exit %s)\n' \
            "$url" "${http_status:-000}" "$status" >&3
    fi
    return "$status"
}

arch="$(dpkg --print-architecture)"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
index="$dir/Packages"
: >"$index"
for suite in $SUITES; do
    status=0
    download "$REPO_BASE/dists/$suite/main/binary-$arch/Packages" "$dir/$suite" || status=$?
    [ "$status" -eq 0 ] || exit "$status"
    # A blank line ends a record, so one index's last never runs into the next.
    { cat "$dir/$suite"; echo; } >>"$index"
done
if [ "$version" = latest ]; then
    version="$(awk '/^Package:/ { p = $2 } /^Version:/ && p == "bcachefs-tools" { v = $2; sub(/^[0-9]+:/, "", v); print v }' "$index" | sort -V | tail -n 1)"
fi
printf 'install-reference-debs: reference bcachefs-tools %s (%s)\n' "$version" "$arch" >&3

# A package can depend on another package of the same release at exactly its
# version, which Debian does not carry: from 1.40.2 the tools need
# `bcachefs-archive-keyring (= 1:1.40.2)`, and apt refused the install with
# "none of the choices are installable" (#874). Every such dependency is taken
# from this index too, downloaded and verified like the packages named.
pkgs=("$@")
for pkg in "$@"; do
    while read -r dep; do
        [ -n "$dep" ] || continue
        case " ${pkgs[*]} " in *" $dep "*) ;; *) pkgs+=("$dep") ;; esac
    done < <(awk -v p="$pkg" -v v="$version" '
        /^Package:/ { pkg = $2; ver = ""; deps = "" }
        /^Version:/ { ver = $2; sub(/^[0-9]+:/, "", ver) }
        /^Depends:/ { deps = substr($0, 10) }
        /^$/ {
            if (pkg == p && ver == v) {
                n = split(deps, alts, /[,|]/)
                for (i = 1; i <= n; i++) {
                    d = alts[i]
                    if (match(d, /^ *[a-z0-9.+-]+ \(= ([0-9]+:)?/)) {
                        name = d; sub(/^ */, "", name); sub(/ .*/, "", name)
                        want = d; sub(/^[^=]*= /, "", want); sub(/\).*/, "", want); sub(/^[0-9]+:/, "", want)
                        if (want == v) print name
                    }
                }
                exit
            }
        }' "$index")
done
set -- "${pkgs[@]}"

debs=()
for pkg in "$@"; do
    # The record for PACKAGE at VERSION: its pool path and SHA-256.
    read -r path want < <(awk -v p="$pkg" -v v="$version" '
        /^Package:/ { pkg = $2; ver = ""; file = ""; sum = "" }
        /^Version:/ { ver = $2; sub(/^[0-9]+:/, "", ver) }
        /^Filename:/ { file = $2 }
        /^SHA256:/ { sum = $2 }
        /^$/ { if (pkg == p && ver == v && file != "") { print file, sum; exit } }
        END { if (pkg == p && ver == v && file != "") print file, sum }' "$index" | head -n 1) || true
    if [ -z "${path:-}" ] || [ -z "${want:-}" ]; then
        printf 'install-reference-debs: no suite of %s (%s) lists %s %s for %s\n' \
            "$REPO_BASE" "$SUITES" "$pkg" "$version" "$arch" >&3
        exit 1
    fi
    deb="$dir/${path##*/}"
    status=0
    download "$REPO_BASE/$path" "$deb" || status=$?
    [ "$status" -eq 0 ] || exit "$status"
    got="$(sha256sum "$deb" | cut -d' ' -f1)"
    if [ "$got" != "$want" ]; then
        printf 'install-reference-debs: %s has SHA-256 %s, the index records %s\n' "${deb##*/}" "$got" "$want" >&3
        exit 1
    fi
    printf 'install-reference-debs: %s verified, SHA-256 %s\n' "${deb##*/}" "$got" >&3
    debs+=("$deb")
    unset path want
done

# apt takes a local .deb by its absolute path.
apt-get update -qq
apt-get install -y -qq --no-install-recommends "${debs[@]}"
