#!/usr/bin/env bash
#
# unpack-fixtures.sh [DEST] -- unpack the fixtures artifact only when its bytes
# match the digest the fixtures job recorded with it (#898).
#
# A merge-queue run downloaded a truncated fixtures.tar.gz and coverage failed
# as `tar: Unexpected EOF in archive`, naming neither the artifact nor the
# transfer. The fixtures job records fixtures.tar.gz.sha256 beside the tarball;
# every job that unpacks the fixtures checks it first, and a short or missing
# digest is a failed transfer, never an archive to hand to tar.
#
# Usage: unpack-fixtures.sh [DEST]   DEST defaults to .vm-share
set -uo pipefail

die() { echo "unpack-fixtures: $*" >&2; exit 1; }

dest="${1:-.vm-share}"
temp="${RUNNER_TEMP:-}"
[ -n "$temp" ] || die "the fixtures transfer cannot be checked: RUNNER_TEMP is not set."
tarball="$temp/fixtures.tar.gz"
digest="$tarball.sha256"

[ -f "$tarball" ] || die "the fixtures artifact did not arrive: $tarball is missing."
[ -f "$digest" ] || die "the fixtures artifact arrived without the digest the fixtures job recorded; the transfer is incomplete."
want="$(awk 'NR == 1 { print $1 }' "$digest")"
case "$want" in
    *[!0-9a-f]* | "") die "the recorded fixtures digest is not a sha256: '${want}'." ;;
esac
[ "${#want}" -eq 64 ] || die "the recorded fixtures digest is not a sha256: '${want}'."

if command -v sha256sum >/dev/null 2>&1; then
    got="$(sha256sum "$tarball" | cut -d' ' -f1)"
else
    got="$(shasum -a 256 "$tarball" | cut -d' ' -f1)"
fi
[ "$got" = "$want" ] || die "the fixtures artifact did not arrive intact: the fixtures job recorded sha256:$want and the transfer delivered sha256:$got; nothing was unpacked."

mkdir -p -- "$dest" || die "cannot create $dest."
tar -xzf "$tarball" -C "$dest" || die "the fixtures artifact matches its digest but tar could not unpack it."
