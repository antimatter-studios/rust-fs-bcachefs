#!/usr/bin/env bash
# Print the newest bcachefs-tools version the reference repository publishes.
#
#   bash scripts/oracle/reference-version.sh [ARCH]
#
# THE REFERENCE FOLLOWS UPSTREAM; IT IS NEVER PINNED. Upstream removes old
# releases from its pool (#874: 1.39.7 vanished and every fixture, differential
# and kernel-oracle run failed on a 404), so a hard-coded version is a build
# that breaks for no change of ours. Every run resolves the newest version from
# the repository's indexes instead, and prints it.
#
# BOTH SUITES ARE READ, releases and snapshots, and the newest version across
# them wins. A snapshot is named RELEASE+gitDATE.COMMIT, so it sorts after the
# release it follows and before the next one. Release 1.40.2 aborts on every
# lz4 or gzip write (#897), and the snapshots after it do not.
#
# REFERENCE_VERSION, when set, is the answer. It is not a pin: the fixtures job
# resolves the version once and passes it on, so that the key, the guest and
# the kernel oracle of one build name one reference even if upstream publishes
# during it, and what reads a finished build uses the version recorded with it.
# scripts/fixture-key.sh hashes the version, so a new one gets new fixtures.
set -euo pipefail

REPO_BASE="${REFERENCE_REPO_BASE:-https://apt.bcachefs.org/trixie}"
# The same list as scripts/oracle/install-reference-debs.sh, which runs alone in
# a container; tests/scripts/reference-resolves-across-suites.sh compares them.
SUITES="bcachefs-tools-release bcachefs-tools-snapshot"

version="${REFERENCE_VERSION:-}"
if [ -z "$version" ]; then
    arch="${1:-$(dpkg --print-architecture 2>/dev/null || uname -m)}"
    case "$arch" in
        x86_64) arch=amd64 ;;
        aarch64) arch=arm64 ;;
    esac
    versions=
    for suite in $SUITES; do
        url="$REPO_BASE/dists/$suite/main/binary-$arch/Packages"
        # An unreadable suite stops the run: the other one alone could answer
        # with an older reference and nobody would know.
        index="$(curl -fsSL --retry 5 --retry-delay 2 "$url")" || {
            echo "reference-version: cannot read $url" >&2
            exit 1
        }
        versions+="$(printf '%s\n' "$index" |
            awk '/^Package:/ { p = $2 } /^Version:/ && p == "bcachefs-tools" { v = $2; sub(/^[0-9]+:/, "", v); print v }')"$'\n'
    done
    version="$(printf '%s' "$versions" | sed '/^$/d' | sort -V | tail -n 1)"
    if [ -z "$version" ]; then
        echo "reference-version: no suite of $REPO_BASE lists bcachefs-tools for $arch" >&2
        exit 1
    fi
fi
[[ "$version" =~ ^[0-9][0-9A-Za-z.+~-]*$ ]] || {
    echo "reference-version: not a version: $version" >&2
    exit 1
}
printf '%s\n' "$version"
