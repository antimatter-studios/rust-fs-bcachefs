#!/usr/bin/env bash
# scripts/check-semver.sh asks crates.io whether this crate is published, and
# the answer picks the baseline (#707, CI-04). This runs it in a sandbox
# repository against stand-ins for curl, cargo and rust-fs-core's
# semver-check.sh, so it needs no network and no build.
#
# It must: try a lookup that got no answer, or a 5xx, again; when no try is
# answered, fail and name crates.io, the crate and what curl or the server
# said; and never pick a baseline, or call the crate unpublished, on anything
# but a 200 or a 404.
#
#   bash tests/scripts/check-semver-names-a-failed-lookup.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

fails=0
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/check-semver.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/project/scripts" "$tmp/rust-fs-core/scripts"

# Fails its first $FAILS calls as $HOW says, then answers $ANSWER. Like curl,
# it writes 000 when there was no answer, and explains only without -s or
# with -S.
cat >"$tmp/bin/curl" <<'STAND_IN'
#!/usr/bin/env bash
echo call >>"$CALLS"
if [ "$(wc -l <"$CALLS")" -gt "$FAILS" ]; then printf '%s' "$ANSWER"; exit 0; fi
[ "$HOW" = refused ] || { printf '%s' "$HOW"; exit 0; }
printf 000
silent=0 show=0
for arg in "$@"; do
    case "$arg" in
        --silent) silent=1 ;;
        --show-error) show=1 ;;
        --*) ;;
        -*) [[ "$arg" != *s* ]] || silent=1; [[ "$arg" != *S* ]] || show=1 ;;
    esac
done
[ "$silent" = 1 ] && [ "$show" = 0 ] || echo "curl: (7) Failed to connect to crates.io" >&2
exit 7
STAND_IN
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/cargo-semver-checks"
printf '#!/usr/bin/env bash\necho "baseline: main"\n' >"$tmp/bin/cargo"
printf '#!/usr/bin/env bash\necho "baseline: release"\n' >"$tmp/rust-fs-core/scripts/semver-check.sh"
chmod +x "$tmp/bin/"*

cp "$REPO/scripts/check-semver.sh" "$tmp/project/scripts/"
printf '[package]\nname = "sandbox-crate"\n' >"$tmp/project/Cargo.toml"
(
    cd "$tmp/project" &&
        git init -q &&
        git add -A &&
        git -c user.name=guard -c user.email=guard@example.invalid \
            -c commit.gpgsign=false commit -qm "the tree" &&
        git update-ref refs/remotes/origin/main HEAD
) || { echo "FAIL  the sandbox repository was not made" >&2; exit 1; }

# FAILS HOW ANSWER; leaves status, calls, out and err.
lookup() {
    : >"$tmp/calls"
    PATH="$tmp/bin:$PATH" TMPDIR="$tmp" CALLS="$tmp/calls" FAILS="$1" HOW="$2" ANSWER="$3" \
        CHECK_SEMVER_PAUSE=0 bash "$tmp/project/scripts/check-semver.sh" >"$tmp/out" 2>"$tmp/err"
    status=$?
    calls="$(wc -l <"$tmp/calls" | tr -d ' ')"
}

# The controls: each real answer picks its own baseline, on one call.
lookup 0 refused 404
[ "$status" -eq 0 ] && [ "$calls" -eq 1 ] && grep -q 'baseline: main' "$tmp/out" ||
    fail "a 404: status $status after $calls call(s): $(cat "$tmp/out" "$tmp/err")"
lookup 0 refused 200
[ "$status" -eq 0 ] && [ "$calls" -eq 1 ] && grep -q 'baseline: release' "$tmp/out" ||
    fail "a 200: status $status after $calls call(s): $(cat "$tmp/out" "$tmp/err")"

for how in refused 503; do
    lookup 2 "$how" 404
    [ "$status" -eq 0 ] && [ "$calls" -eq 3 ] && grep -q 'baseline: main' "$tmp/out" ||
        fail "two lookups ending in $how, then a 404: status $status after $calls call(s)"

    lookup 99 "$how" 404
    [ "$status" -ne 0 ] || fail "a lookup that always ends in $how passed"
    [ "$calls" -gt 1 ] || fail "a lookup that always ends in $how was tried $calls time(s)"
    ! grep -q 'baseline:' "$tmp/out" || fail "a lookup that always ends in $how picked a baseline"
    said='Failed to connect'
    [ "$how" = refused ] || said="$how"
    grep -q 'crates.io' "$tmp/err" && grep -q 'sandbox-crate' "$tmp/err" && grep -q "$said" "$tmp/err" ||
        fail "a lookup that always ends in $how does not say so: '$(cat "$tmp/err")'"
done

[ "$fails" -eq 0 ] || exit 1
echo "PASS  a crates.io lookup is tried again, and one that never answers is named"
