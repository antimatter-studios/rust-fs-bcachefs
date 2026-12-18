#!/usr/bin/env bash
# Print the newest bcachefs-tools release the reference repository publishes.
#
#   bash scripts/oracle/reference-version.sh [ARCH]
#
# THE REFERENCE FOLLOWS UPSTREAM; IT IS NEVER PINNED. Upstream removes old
# releases from its pool (#874: 1.39.7 vanished and every fixture, differential
# and kernel-oracle run failed on a 404), so a hard-coded version is a build
# that breaks for no change of ours. Every run resolves the newest version from
# the signed release index instead, prints it, and the fixture key includes it
# (scripts/fixture-key.sh), so a new upstream release rebuilds the fixtures
# rather than mixing with fixtures an older reference made.
set -euo pipefail

INDEX_BASE="${REFERENCE_INDEX_BASE:-https://apt.bcachefs.org/trixie/dists/bcachefs-tools-release/main}"
arch="${1:-$(dpkg --print-architecture 2>/dev/null || uname -m)}"
case "$arch" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
esac

index="$(curl -fsSL --retry 5 --retry-delay 2 "$INDEX_BASE/binary-$arch/Packages")" || {
    echo "reference-version: cannot read $INDEX_BASE/binary-$arch/Packages" >&2
    exit 1
}
version="$(printf '%s\n' "$index" |
    awk '/^Package:/ { p = $2 } /^Version:/ && p == "bcachefs-tools" { v = $2; sub(/^[0-9]+:/, "", v); print v }' |
    sort -V | tail -n 1)"
if [ -z "$version" ]; then
    echo "reference-version: $INDEX_BASE/binary-$arch/Packages lists no bcachefs-tools" >&2
    exit 1
fi
printf '%s\n' "$version"
