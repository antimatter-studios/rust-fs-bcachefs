#!/usr/bin/env bash
# CI ends the fixture guest session before launching the separate kernel VM.
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/fixture-lifecycle.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/scripts" "$tmp/fs-linux-test-harness/scripts" "$tmp/share/fixtures"
cp "$repo/scripts/build-fixtures.sh" "$tmp/repo/scripts/"
printf x > "$tmp/share/fixtures/sample.img"
export FIXTURE_TEST_ROOT="$tmp"
cat > "$tmp/fs-linux-test-harness/scripts/vm.sh" <<'STUB'
#!/usr/bin/env bash
case "$1" in
  share) printf '%s\n' "$FIXTURE_TEST_ROOT/share" ;;
  run) echo run >> "$FIXTURE_TEST_ROOT/events" ;;
  down) echo down >> "$FIXTURE_TEST_ROOT/events" ;;
  *) exit 1 ;;
esac
STUB
chmod +x "$tmp/fs-linux-test-harness/scripts/vm.sh"
cat > "$tmp/fs-linux-test-harness/scripts/vm-session.sh" <<'STUB'
echo begin >> "$FIXTURE_TEST_ROOT/events"
trap 'echo end >> "$FIXTURE_TEST_ROOT/events"' EXIT
STUB
printf 'echo cli >> "$FIXTURE_TEST_ROOT/events"\n' > "$tmp/repo/scripts/cli-install.sh"
printf 'echo oracle >> "$FIXTURE_TEST_ROOT/events"\n' > "$tmp/repo/scripts/kernel-oracle.sh"
BCACHEFS_STOP_FIXTURE_GUEST=1 bash "$tmp/repo/scripts/build-fixtures.sh" >/dev/null
printf 'begin\nrun\nend\ndown\ncli\noracle\n' > "$tmp/expected"
cmp "$tmp/expected" "$tmp/events"
: > "$tmp/events"
bash "$tmp/repo/scripts/build-fixtures.sh" >/dev/null
printf 'begin\nrun\nend\ncli\noracle\n' > "$tmp/expected"
cmp "$tmp/expected" "$tmp/events"
# A failed CLI install removes the CLI-backed checks from this build, but
# independent reference work still runs and records its result.
: > "$tmp/events"
printf 'exit 17\n' >> "$tmp/repo/scripts/cli-install.sh"
bash "$tmp/repo/scripts/build-fixtures.sh" >"$tmp/stdout" 2>"$tmp/stderr"
cmp "$tmp/expected" "$tmp/events"
grep -q 'scripts/cli-install.sh (chore cli:install) failed with status 17' "$tmp/stderr" || {
    echo 'FAIL fixture build lost the CLI installer command or status' >&2
    cat "$tmp/stderr" >&2
    exit 1
}
grep -q '1 images in ' "$tmp/stdout"
echo 'PASS fixture guest session ends before the kernel oracle'
