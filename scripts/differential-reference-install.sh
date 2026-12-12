#!/usr/bin/env bash
# Install the reference tools in the differential run's container.
#
#   bash scripts/differential-reference-install.sh CONTAINER VERSION LOG
#
# The install fetches from the Debian and reference package mirrors, and one
# failed attempt used to fail the whole nightly run (#717). So it is tried
# DIFFERENTIAL_INSTALL_ATTEMPTS times (3), DIFFERENTIAL_INSTALL_PAUSE seconds
# apart (30). Every attempt's output goes to LOG; when the last one fails, the
# end of LOG is printed, because the log stays on the runner.
#
# The package comes from the reference repository's pool by its file name, not
# through its index: the index lists only the newest release, and dropped the
# pinned one the day a newer one came out (#741). The download is installed
# only when its SHA-256 matches scripts/oracle/bcachefs-tools-debs.sha256; a
# version with no recorded digest is refused before anything is tried.
set -uo pipefail

if [ "$#" -ne 3 ]; then
    echo "usage: $0 CONTAINER VERSION LOG" >&2
    exit 2
fi
ctr="$1"
version="$2"
log="$3"
attempts="${DIFFERENTIAL_INSTALL_ATTEMPTS:-3}"
pause="${DIFFERENTIAL_INSTALL_PAUSE:-30}"
deb="bcachefs-tools_${version}_amd64.deb"
digests="$(dirname "$0")/oracle/bcachefs-tools-debs.sha256"
sha="$(awk -v f="$deb" '$2 == f { print $1 }' "$digests" 2>/dev/null)"
if [ -z "$sha" ]; then
    echo "differential: no recorded digest for $deb in $digests; record it before installing $version" >&2
    exit 2
fi

: >"$log"
attempt=1
while :; do
    echo "== attempt $attempt of $attempts" >>"$log"
    docker exec -e REF_DEB="$deb" -e REF_SHA256="$sha" "$ctr" bash -euc '
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null
        curl -fsSL -o "/tmp/$REF_DEB" "https://apt.bcachefs.org/trixie/pool/main/b/bcachefs-tools/$REF_DEB"
        echo "$REF_SHA256  /tmp/$REF_DEB" | sha256sum -c -
        apt-get install -y -qq --no-install-recommends "/tmp/$REF_DEB" >/dev/null
        bcachefs version
    ' >>"$log" 2>&1
    status=$?
    [ "$status" -eq 0 ] && exit 0
    [ "$attempt" -lt "$attempts" ] || break
    echo "differential: the reference tools did not install (attempt $attempt of $attempts, status $status); trying again in $pause s" >&2
    sleep "$pause"
    attempt=$((attempt + 1))
done

echo "differential: the reference tools did not install in $attempts attempts (status $status); the end of $log:" >&2
tail -n 30 "$log" >&2
exit 1
