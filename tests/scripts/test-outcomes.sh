#!/usr/bin/env bash
# test-outcomes.sh -- scripts/test-outcomes.py names every test a cargo log ran,
# with its outcome, and refuses a log that does not account for every test it
# says it ran. Checked against a synthetic log, so it needs no build.
#
#   bash tests/scripts/test-outcomes.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TOOL="$REPO/scripts/test-outcomes.py"
fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

work="$(mktemp -d "${TMPDIR:-/tmp}/test-outcomes.XXXXXX")"
trap 'rm -rf "$work"' EXIT

esc=$'\x1b'
cat > "$work/a.log" <<LOG
${esc}[1m${esc}[92m     Running${esc}[0m unittests src/lib.rs (target/debug/deps/rust_fs-6f5551945c596528)

running 2 tests
test tree::tests::reads ... ok
test shared_name ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

${esc}[1m${esc}[92m     Running${esc}[0m tests/readback.rs (target/debug/deps/readback-0123456789abcdef)

running 3 tests
test shared_name ... ok
test slow_one ... ignored, needs the VM
test broken ... FAILED

test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s

   Doc-tests rust_fs

running 1 test
test src/lib.rs - open (line 12) ... ok
LOG

want=$(printf '%s\n' \
    $'Doc-tests rust_fs::src/lib.rs - open (line 12)\tok' \
    $'tests/readback.rs::broken\tFAILED' \
    $'tests/readback.rs::shared_name\tok' \
    $'tests/readback.rs::slow_one\tignored' \
    $'unittests src/lib.rs::shared_name\tok' \
    $'unittests src/lib.rs::tree::tests::reads\tok')
if got=$(python3 -I "$TOOL" list "$work/a.log") && [ "$got" = "$want" ]; then
    ok "list names every test by its target, with its outcome"
else
    fail "list names every test by its target, with its outcome"
fi

# A test that prints without capture splits its line: the verdict comes
# alone, after the test's own output (bcachefs CI run 47519789502).
cat > "$work/split.log" <<'LOG'
     Running tests/check_oracle.rs (target/debug/deps/check_oracle-0123456789abcdef)

running 2 tests
test prints_while_it_runs ... reference refusal: invalid bkey
ours: invalid
ok
test quiet ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
LOG
want=$(printf '%s\n' \
    $'tests/check_oracle.rs::prints_while_it_runs\tok' \
    $'tests/check_oracle.rs::quiet\tok')
if got=$(python3 -I "$TOOL" list "$work/split.log") && [ "$got" = "$want" ]; then
    ok "a verdict printed after the test's own output still counts"
else
    fail "a verdict printed after the test's own output still counts"
fi

# THE OUTPUT MAY START ON THE NEXT LINE: libtest prints `test NAME ...` and ends
# the line at the dots, with the test's own output below it and the verdict
# alone after that. Without the line ending at the dots the test never becomes
# pending, and the count loses it (bcachefs run 49255070937: "ran 181 tests but
# 180 outcomes were found", the test being
# journal::encrypted_tests::an_encrypted_entry_without_a_key_is_refused).
cat > "$work/split-next-line.log" <<'LOG'
     Running unittests src/lib.rs (target/debug/deps/rust_fs-6f5551945c596528)

running 2 tests
test journal::encrypted_tests::refused_before_it_runs ...
reference refusal: invalid key
ours: invalid
ok
test journal::tests::quiet ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
LOG
want=$(printf '%s\n' \
    $'unittests src/lib.rs::journal::encrypted_tests::refused_before_it_runs\tok' \
    $'unittests src/lib.rs::journal::tests::quiet\tok')
if got=$(python3 -I "$TOOL" list "$work/split-next-line.log") && [ "$got" = "$want" ]; then
    ok "a test whose output starts on the next line still counts"
else
    fail "a test whose output starts on the next line still counts"
fi

# A CAUGHT PANIC'S STDERR NOTE CAN LAND ON ANOTHER TEST'S VERDICT LINE: the
# note is written before libtest's newline, so the verdict has `note:` appended
# with no space (bcachefs merge-queue run 52441519360: "ran 192 tests but 191
# outcomes were found", one line ending `... oknote: run with `RUST_BACKTRACE=1`
# environment variable to display a backtrace`).
cat > "$work/interleaved-note.log" <<'LOG'
     Running unittests src/lib.rs (target/debug/deps/rust_fs-6f5551945c596528)

running 2 tests
test btree::tests::missing_later_bset_headers_cannot_satisfy_the_parents_written_sectors ... oknote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
test quiet ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
LOG
want=$(printf '%s\n' \
    $'unittests src/lib.rs::btree::tests::missing_later_bset_headers_cannot_satisfy_the_parents_written_sectors\tok' \
    $'unittests src/lib.rs::quiet\tok')
if got=$(python3 -I "$TOOL" list "$work/interleaved-note.log") && [ "$got" = "$want" ]; then
    ok "a verdict followed by an interleaved panic note still counts"
else
    fail "a verdict followed by an interleaved panic note still counts (got: ${got:-nothing})"
fi

# TWO TESTS CAN BE SPLIT AT ONCE: each prints `test NAME ...` when it starts,
# both run in parallel, and their verdicts come later, alone, in the order they
# finish (bcachefs merge-queue run 49267836615: "tests/fuzz_decoders.rs ran 8
# tests but 6 outcomes were found"). Holding one pending name loses the first.
cat > "$work/split-two.log" <<'LOG'
     Running tests/fuzz_decoders.rs (target/debug/deps/fuzz_decoders-0123456789abcdef)

running 3 tests
test every_inode_seed_round_trips ...
test every_key_seed_decodes ...
replaying superblock/crc64
ok
ok
test quiet ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
LOG
want=$(printf '%s\n' \
    $'tests/fuzz_decoders.rs::every_inode_seed_round_trips\tok' \
    $'tests/fuzz_decoders.rs::every_key_seed_decodes\tok' \
    $'tests/fuzz_decoders.rs::quiet\tok')
if got=$(python3 -I "$TOOL" list "$work/split-two.log") && [ "$got" = "$want" ]; then
    ok "two tests split at once both count"
else
    fail "two tests split at once both count (got: ${got:-nothing})"
fi

# A bare verdict names no test, so when two split tests disagree the order they
# finish in cannot say which failed. libtest's closing `failures:` list does:
# the test it names is the FAILED one, whichever verdict came first.
cat > "$work/split-two-failed.log" <<'LOG'
     Running tests/fuzz_decoders.rs (target/debug/deps/fuzz_decoders-0123456789abcdef)

running 2 tests
test first_to_start ...
test second_to_start ...
ok
FAILED

failures:

---- first_to_start stdout ----
thread 'first_to_start' panicked at tests/fuzz_decoders.rs:1:1:
boom

failures:
    first_to_start

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
LOG
want=$(printf '%s\n' \
    $'tests/fuzz_decoders.rs::first_to_start\tFAILED' \
    $'tests/fuzz_decoders.rs::second_to_start\tok')
if got=$(python3 -I "$TOOL" list "$work/split-two-failed.log") && [ "$got" = "$want" ]; then
    ok "two split tests that disagree are told apart by libtest's failures list"
else
    fail "two split tests that disagree are told apart by libtest's failures list (got: ${got:-nothing})"
fi

# And the failures list must agree with the bare verdicts: one FAILED verdict
# and two failing names is a log that does not account for itself.
sed 's/^    first_to_start$/    first_to_start\n    second_to_start/' \
    "$work/split-two-failed.log" > "$work/split-two-disagree.log"
if python3 -I "$TOOL" list "$work/split-two-disagree.log" >/dev/null 2>&1; then
    fail "a failures list that disagrees with the bare verdicts is refused"
else
    ok "a failures list that disagrees with the bare verdicts is refused"
fi

python3 -I "$TOOL" list "$work/a.log" "$work/a.tsv"
if python3 -I "$TOOL" compare "$work/a.tsv" "$work/a.tsv" >/dev/null; then
    ok "a list matches itself"
else
    fail "a list matches itself"
fi

sed 's/^test slow_one .*/test slow_one ... ok/' "$work/a.log" > "$work/changed.log"
python3 -I "$TOOL" list "$work/changed.log" "$work/changed.tsv"
if out=$(python3 -I "$TOOL" compare "$work/a.tsv" "$work/changed.tsv"); then
    fail "an outcome that changed is a difference"
elif grep -qxF $'changed\ttests/readback.rs::slow_one\tignored -> ok' <<< "$out"; then
    ok "an outcome that changed is a difference, and names the test"
else
    fail "an outcome that changed names the test"
fi

sed 's/^test broken .*/test renamed ... FAILED/' "$work/a.log" > "$work/renamed.log"
python3 -I "$TOOL" list "$work/renamed.log" "$work/renamed.tsv"
out=$(python3 -I "$TOOL" compare "$work/a.tsv" "$work/renamed.tsv")
status=$?
if [ "$status" -ne 0 ] && grep -qxF $'added\ttests/readback.rs::renamed\tFAILED' <<< "$out" &&
   grep -qxF $'removed\ttests/readback.rs::broken\tFAILED' <<< "$out"; then
    ok "a renamed test is one removed and one added"
else
    fail "a renamed test is one removed and one added"
fi

grep -v '^test slow_one ' "$work/a.log" > "$work/short.log"
if python3 -I "$TOOL" list "$work/short.log" "$work/short.tsv" 2>/dev/null; then
    fail "a target with fewer outcomes than it ran is refused"
elif [ -e "$work/short.tsv" ]; then
    fail "a refused log writes no list"
else
    ok "a target with fewer outcomes than it ran is refused, and writes no list"
fi

: > "$work/empty.log"
if python3 -I "$TOOL" list "$work/empty.log" >/dev/null 2>&1; then
    fail "a log with no tests is refused"
else
    ok "a log with no tests is refused"
fi

[ "$fails" -eq 0 ]
