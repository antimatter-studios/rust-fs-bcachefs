#!/usr/bin/env bash
#
# cache-size-is-not-relied-on.sh -- NOTHING RELIES ON /cache STOPPING AT ITS SIZE.
#
# Since harness v0.7.0 the guest is shared and /cache is a plain directory on
# the guest's own disk (harness #157), so the `size` in fs-linux-test-harness.toml's
# [cache] section is not enforced: a write past it succeeds (#637). This holds:
#
#   - the [cache] comment says the size is not enforced and nothing may rely on it;
#   - no tracked script, test, workflow or chore reads that size, or expects a
#     write under /cache to fail with ENOSPC or at a fixed size.
#
# The check is proven to refuse before it is trusted: a copy of the repository
# with a reliance planted in it must be refused, once per kind of reliance.
#
#   bash tests/scripts/cache-size-is-not-relied-on.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

work="$(mktemp -d "${TMPDIR:-/tmp}/cache-size-check.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# check ROOT FILE... -> prints each reliance as `file:line: text`, exits 1 if any.
# FILE paths are relative to ROOT.
check() {
    local root="$1"
    shift
    local found=0 f
    # The comment must say the size is not enforced.
    if ! awk '/^\[cache\]/{s=1;next} /^\[/{s=0} s' "$root/fs-linux-test-harness.toml" \
            | grep -qi 'not enforced'; then
        echo "fs-linux-test-harness.toml: [cache] does not say its size is not enforced"
        found=1
    fi
    for f in "$@"; do
        case "$f" in
            fs-linux-test-harness.toml|CHANGELOG.md|changelog.d/*) continue ;;
            tests/scripts/cache-size-is-not-relied-on.sh) continue ;;
        esac
        [[ -f "$root/$f" ]] || continue
        # Reading the configured size, from TOML or by key name.
        if grep -nHE "\[['\"]cache['\"]\]\s*\[['\"]size['\"]\]|\bcache\.size\b" "$root/$f"; then
            found=1
        fi
        # A line about /cache that expects it to fill: ENOSPC, "No space", or a size.
        if grep -nHE '/cache\b' "$root/$f" \
                | grep -E 'ENOSPC|[Nn]o space left|\b2G\b|\b2048M\b|\b2 ?GiB\b'; then
            found=1
        fi
    done
    return "$found"
}

mapfile -t files < <(git -C "$REPO" ls-files -- scripts tests .github chores.yml \
    'fs-linux-test-harness.toml' '*.sh' '*.py' '*.rs')

# 1. The repository as it stands relies on nothing.
if out="$(cd "$REPO" && check "$REPO" "${files[@]}")"; then
    ok "nothing relies on /cache stopping at its configured size (${#files[@]} files)"
else
    fail "something relies on /cache stopping at its configured size:"
    printf '%s\n' "$out" >&2
fi

# 2. The check refuses each kind of reliance, planted in a copy.
plant() { # NAME FILE TEXT
    local name="$1" file="$2" text="$3" root="$work/$1"
    mkdir -p "$root/$(dirname "$file")"
    cp "$REPO/fs-linux-test-harness.toml" "$root/"
    printf '%s\n' "$text" > "$root/$file"
    if check "$root" "$file" >/dev/null; then
        fail "the check let through: $name"
    else
        ok "the check refuses: $name"
    fi
}
plant "an ENOSPC expectation under /cache" scripts/x.sh \
    'dd if=/dev/zero of=/cache/big bs=1M count=3000 && exit 1 # expect ENOSPC'
plant "a fixed size for /cache" tests/x.rs \
    'const LIMIT: u64 = 2048; // /cache is 2G, the write past it fails'
plant "reading the configured size" scripts/x.py \
    'limit = toml["cache"]["size"]'

# 3. The check refuses a [cache] comment that no longer says the size is not enforced.
root="$work/comment"
mkdir -p "$root"
sed 's/not enforced/enforced/' "$REPO/fs-linux-test-harness.toml" > "$root/fs-linux-test-harness.toml"
if check "$root" >/dev/null; then
    fail "the check let through a [cache] comment that does not say the size is not enforced"
else
    ok "the check refuses a [cache] comment that does not say the size is not enforced"
fi

exit $(( fails > 0 ))
