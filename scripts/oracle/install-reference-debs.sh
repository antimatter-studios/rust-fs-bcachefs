#!/usr/bin/env bash
# Install pinned reference packages from apt.bcachefs.org, inside a Debian 13
# container (never on a workstation: docs/clean-room.md, S10).
#
#   bash install-reference-debs.sh VERSION PACKAGE...
#
# The repository's index lists only its newest release: when 1.40.0 came out
# on 2026-12-12 the index stopped naming 1:1.39.7, and every
# `apt-get install bcachefs-tools=1:1.39.7` failed with status 100 (#825).
# The pool still holds the pinned files, so they are fetched from it by name,
# checked against the SHA-256 the repository's own signed index recorded for
# them while it still listed them (by-hash copies of
# dists/bcachefs-tools-release/main/binary-{amd64,arm64}/Packages, read
# 2026-12-12), and installed with apt, which takes their dependencies from
# Debian. A version or architecture with no recorded digest is refused: add
# its lines below from that index, never from the file itself.
set -euo pipefail

if [ "$#" -lt 2 ]; then
    echo "usage: $0 VERSION PACKAGE..." >&2
    exit 2
fi
version="$1"
shift

POOL=https://apt.bcachefs.org/trixie/pool/main/b/bcachefs-tools

# VERSION ARCH PACKAGE SHA-256, from the repository's Packages index.
DIGESTS='
1.39.7 amd64 bcachefs-kernel-dkms b37ab80745c29b211f31f9f9e0b2b182e8ac5aa363b5ea0f2127de0d1a802d2f
1.39.7 amd64 bcachefs-tools 0672c888755d1ee1a6665fc6d2874516db3cb94375faf75cc2cf086732d01894
1.39.7 arm64 bcachefs-kernel-dkms 2d40dfa4372e789f9441f9108a8d07feb471560aae5730ae8d1e7a68fb72d7de
1.39.7 arm64 bcachefs-tools 966899a127096ef33fd428df1b13c33d693f83c01d6b53d51e98c0b8cd3fb04f
'

export DEBIAN_FRONTEND=noninteractive
if ! command -v curl >/dev/null || [ ! -e /etc/ssl/certs/ca-certificates.crt ]; then
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null
fi

arch="$(dpkg --print-architecture)"
dir="$(mktemp -d)"
debs=()
for pkg in "$@"; do
    want="$(awk -v v="$version" -v a="$arch" -v p="$pkg" '$1 == v && $2 == a && $3 == p {print $4}' <<<"$DIGESTS")"
    if [ -z "$want" ]; then
        echo "install-reference-debs: no recorded SHA-256 for $pkg $version on $arch; add it to $0 from the repository's Packages index" >&2
        exit 1
    fi
    deb="$dir/${pkg}_${version}_${arch}.deb"
    curl -fsSL --retry 5 --retry-all-errors --retry-delay 2 -o "$deb" "$POOL/${pkg}_${version}_${arch}.deb"
    got="$(sha256sum "$deb" | cut -d' ' -f1)"
    if [ "$got" != "$want" ]; then
        echo "install-reference-debs: ${pkg}_${version}_${arch}.deb has SHA-256 $got, not the recorded $want" >&2
        exit 1
    fi
    debs+=("$deb")
done

# apt takes a local .deb by its absolute path.
apt-get update -qq
apt-get install -y -qq --no-install-recommends "${debs[@]}"
