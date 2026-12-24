#!/usr/bin/env bash
# crates-io-version.sh CRATE VERSION OUT -- ask crates.io about one version,
# for release.yml. Prints 200 when it is published, with crates.io's record of
# it in OUT, and 404 when it is not.
#
# Only those two are answers. Anything else, or none at all, is tried
# CRATES_IO_ATTEMPTS times (5), CRATES_IO_PAUSE seconds longer apart each time
# (3), and then the script fails and names what crates.io or curl said: a
# release must not read an outage as "not published".
set -euo pipefail

[ "$#" -eq 3 ] || { echo "usage: crates-io-version.sh CRATE VERSION OUT" >&2; exit 2; }
crate="$1" version="$2" out="$3"
attempts="${CRATES_IO_ATTEMPTS:-5}"
pause="${CRATES_IO_PAUSE:-3}"
attempt=1
while :; do
    status=0
    # -S writes curl's reason to stderr, which goes to the log as it happens.
    code="$(curl -sS --max-time 30 -o "$out" -w '%{http_code}' -H 'User-Agent: release-workflow' \
        "https://crates.io/api/v1/crates/$crate/$version")" || status=$?
    [ "$status" -ne 0 ] || case "$code" in 200 | 404) echo "$code"; exit 0 ;; esac
    if [ "$attempt" -ge "$attempts" ]; then
        echo "::error::crates.io did not say whether $crate $version is published in $attempts attempts (last: HTTP $code, curl status $status)" >&2
        exit 1
    fi
    sleep $((attempt * pause))
    attempt=$((attempt + 1))
done
