#!/usr/bin/env bash
# `docker commit` pauses the container by default, and pausing needs the
# container's cgroup. Containers on the VPS runners have none, so a pausing
# commit fails there after every check before it has passed (run 47326872816:
# "cannot pause without using Cgroups: this container does not have a
# cgroup"). Every `docker commit` in the scripts and workflows says
# --pause=false; the containers they commit are idle or stopped, so the
# snapshot needs no pause.
#
#   bash tests/scripts/docker-commit-does-not-pause.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO" || exit 1

fails=0
ok() { echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

# Continuation lines are joined first, so a flag on the next line counts.
# Comment lines are skipped.
commits="$(for f in scripts/*.sh scripts/*.py .github/workflows/*.yml chores.yml; do
    [ -f "$f" ] || continue
    awk -v f="$f" '
        { if (sub(/\\$/, "")) { buf = buf $0; next } line = buf $0; buf = "" }
        line ~ /^[[:space:]]*#/ { next }
        line ~ /docker[[:space:]]+(container[[:space:]]+)?commit([[:space:]]|$)/ { print f ": " line }
    ' "$f"
done)"
if [ -z "$commits" ]; then
    fail "no docker commit found; this test checks scripts/pinned-default74-reference.sh and scripts/kernel-oracle.sh"
fi
while IFS= read -r c; do
    [ -n "$c" ] || continue
    if printf '%s\n' "$c" | grep -qE 'commit[^|;&]*(--pause=false|--pause[[:space:]]+false|-p=false)'; then
        ok "does not pause: $c"
    else
        fail "docker commit without --pause=false, which fails on a runner whose containers have no cgroup:
  $c"
    fi
done <<<"$commits"

[ "$fails" = 0 ] || { echo "docker-commit-does-not-pause: $fails failure(s)" >&2; exit 1; }
echo "docker-commit-does-not-pause: every docker commit says --pause=false"
