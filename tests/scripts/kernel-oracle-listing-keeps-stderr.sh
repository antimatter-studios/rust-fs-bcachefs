#!/usr/bin/env bash
# A reference lister's progress line must never land in a fixture listing
# (#721). The listings a fresh build writes are compared record by record
# against the kept build's, so one line of a tool's stderr in a listing
# reads as a change in the reference: fresh fixtures runs 46247510925,
# 46401687283 and 46994123706 all failed on `done (# seconds)` in a
# `kernel.*.txt` file, on a build that had produced nothing to disagree
# about.
#
# `scripts/kernel-oracle.sh` writes a tool's stdout alone into the listing
# (`build_step`'s `>"$output"`), so the comparison sees only keys. The
# guest lister's half of the same rule is held by
# tests/scripts/kernel-oracle-reference-tools-are-bounded.sh; this guards
# the host-side reference tools.
#
# The checker is run over the script, and again over a copy whose listing
# redirect is rewritten to merge the streams: a checker that cannot refuse
# that copy holds nothing.
#
#   bash tests/scripts/kernel-oracle-listing-keeps-stderr.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO" || exit 1

fails=0
ok() { echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

# merged_streams SCRIPT prints every line that writes a command's output to
# a file and also sends that command's stderr somewhere, comments aside.
merged_streams() {
    # shellcheck disable=SC2016 # the redirect is the text searched for.
    grep -nF '>"$output"' "$1" | grep -vE '^[0-9]+: *#' | grep -E '2>' || true
}

# judgement SCRIPT exits 0 for a script that keeps the streams apart, and
# names what it found otherwise. Nothing is checked if no listing redirect
# is left, so a redirect moved elsewhere fails here instead of passing.
judge() {
    local script="$1" redirects merged
    # shellcheck disable=SC2016 # the redirect is the text searched for.
    redirects="$(grep -nF '>"$output"' "$script" | grep -vE '^[0-9]+: *#' || true)"
    if [ -z "$redirects" ]; then
        echo "no listing redirect into \"\$output\" in ${script##*/}"
        return 1
    fi
    merged="$(merged_streams "$script")"
    if [ -n "$merged" ]; then
        echo "a reference tool's stderr reaches the listing in ${script##*/}:"
        printf '%s\n' "$merged"
        return 1
    fi
    return 0
}

if judgement="$(judge scripts/kernel-oracle.sh)"; then
    ok "a reference tool's stdout is written to the listing alone"
else
    fail "scripts/kernel-oracle.sh merges the streams a listing is built from:
$judgement"
fi

# The copy below is what the guard claims to catch. If the rewrite no
# longer applies, the script's redirect moved and this test says so.
tmp="$(mktemp -d "${TMPDIR:-/tmp}/ko-listing.XXXXXX")"
trap 'rm -r -- "$tmp"' EXIT
cp scripts/kernel-oracle.sh "$tmp/kernel-oracle.sh"
# shellcheck disable=SC2016 # the rewrite is text, not an expansion.
sed 's#>"\$output" ||#>\"$output\" 2>\&1 ||#' \
    scripts/kernel-oracle.sh >"$tmp/merged.sh"
if [ ! -s "$tmp/merged.sh" ] || cmp -s scripts/kernel-oracle.sh "$tmp/merged.sh"; then
    fail "the listing redirect was not found to rewrite: scripts/kernel-oracle.sh no longer writes one as \"\$output\""
elif judgement="$(judge "$tmp/merged.sh")"; then
    fail "the guard accepts a copy that sends the reference tool's stderr into the listing:
$judgement"
else
    ok "the guard refuses a copy that merges the streams"
fi

# A listing that carries no redirect at all is not judged at all.
printf 'echo "nothing is written here"\n' >"$tmp/empty.sh"
if judgement="$(judge "$tmp/empty.sh")"; then
    fail "the guard passes a script with no listing redirect to check"
else
    ok "the guard refuses a script with no listing redirect"
fi

if [ "$fails" -gt 0 ]; then
    echo "kernel-oracle-listing-keeps-stderr: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  a reference tool's stderr cannot land in a fixture listing"
