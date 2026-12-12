#!/usr/bin/env bash
# Both lockfiles take the same rust-fs-core, from the registry (#706, API-01).
#
# The crate's Cargo.lock and the fuzz workspace's fuzz/Cargo.lock each lock
# rust-fs-core on their own. The fuzz workflow resolves fuzz/Cargo.lock under
# --locked, which only proves it satisfies the manifests, not that it matches
# what the crate itself is built and tested with: it stayed on 0.5.0 while
# Cargo.lock moved to 0.5.2. So the fuzzers ran against a core release no
# other tier used. Each lockfile names exactly one rust-fs-core, from
# crates.io, and the two are the same version.
#
#   bash tests/scripts/lockfiles-agree-on-core.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

fail() { echo "FAIL  $*" >&2; exit 1; }

# Prints "<version> <source>" for each rust-fs-core package in a lockfile.
core_of() {
    awk '
        /^\[\[package\]\]/ { name = ""; version = ""; source = "" }
        /^name = /    { name = $3; gsub(/"/, "", name) }
        /^version = / { version = $3; gsub(/"/, "", version) }
        /^source = /  { source = $3; gsub(/"/, "", source)
                        if (name == "rust-fs-core") print version, source }
        /^$/ && name == "rust-fs-core" && source == "" { print version, "path"; name = "" }
    ' "$1"
}

for lock in Cargo.lock fuzz/Cargo.lock; do
    [ -f "$REPO/$lock" ] || fail "$lock is missing"
done
main="$(core_of "$REPO/Cargo.lock")"
fuzz="$(core_of "$REPO/fuzz/Cargo.lock")"
for pair in "Cargo.lock:$main" "fuzz/Cargo.lock:$fuzz"; do
    lock="${pair%%:*}" entry="${pair#*:}"
    [ -n "$entry" ] || fail "$lock locks no rust-fs-core"
    [ "$(printf '%s\n' "$entry" | wc -l)" -eq 1 ] ||
        fail "$lock locks more than one rust-fs-core: $(printf '%s' "$entry" | tr '\n' ';')"
    case "${entry#* }" in
        registry+https://github.com/rust-lang/crates.io-index) ;;
        *) fail "$lock takes rust-fs-core from ${entry#* }, not crates.io" ;;
    esac
done
[ "${main%% *}" = "${fuzz%% *}" ] ||
    fail "Cargo.lock locks rust-fs-core ${main%% *} but fuzz/Cargo.lock locks ${fuzz%% *}"
echo "PASS  both lockfiles take rust-fs-core ${main%% *} from crates.io"
