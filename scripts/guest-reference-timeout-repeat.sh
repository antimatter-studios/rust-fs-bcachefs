#!/usr/bin/env bash
# ONE GUEST TEST, RUN REPEATEDLY, COUNTS ONLY (#702 SRC-10/11/12).
#
# Runs `main::<module>::<test>` N times in the harness guest and keeps only,
# per run: its number, elapsed seconds, pass or fail, and the reference
# timeouts it retried. No test output, verdict text, image or seed is kept
# (docs/oracle-reference-failures.md, "What stays private"). It does not
# replace any gate.
set -euo pipefail
[ "${FLTH_GUEST:-}" = 1 ] || { echo "reference-timeout-repeat needs the harness guest" >&2; exit 1; }
test_path="${1:?module::test}"
runs="${2:-10}"
# module::test runs that one test (--exact); a bare module runs every test in it.
[[ "$test_path" =~ ^[a-z0-9_]+(::[a-z0-9_]+)?$ ]] || { echo "not a test path: $test_path" >&2; exit 1; }
[[ "$runs" =~ ^[1-9][0-9]?$ ]] || { echo "runs must be 1-99: $runs" >&2; exit 1; }
cd /repo
log=tmp/logs/reference-timeout-repeat.log
copy_log() { mkdir -p /share/logs && cp -f "$log" /share/logs/ 2>/dev/null || true; }
trap copy_log EXIT
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 REPEAT_TEST="$test_path" REPEAT_RUNS="$runs"
FS_CORE_CALLER=/repo bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -euo pipefail
        nice -n 10 cargo test --locked --features write --test main --no-run --quiet
        mkdir -p tmp/logs
        log=tmp/logs/reference-timeout-repeat.log
        echo "test=$REPEAT_TEST runs=$REPEAT_RUNS commit=$(git rev-parse HEAD 2>/dev/null || echo unknown)" >"$log"
        failed=0 retried_total=0
        for i in $(seq 1 "$REPEAT_RUNS"); do
            out=$(mktemp)
            start=$EPOCHREALTIME
            set +e
            case "$REPEAT_TEST" in
                *::*) filter=("$REPEAT_TEST" --exact) ;;
                *) filter=("$REPEAT_TEST::") ;;
            esac
            scripts/test-scratch-run.sh cargo test --locked --features write --test main -- \
                "${filter[@]}" --test-threads=1 >"$out" 2>&1
            status=$?
            set -e
            elapsed=$(awk -v a="$start" -v b="$EPOCHREALTIME" "BEGIN{print b-a}")
            # Counts of the test result line only. A module must run at least
            # one test and ignore none; a single test must run exactly once.
            counts=$(grep -Eo "test result: [A-Za-z]+\. [0-9]+ passed; [0-9]+ failed; [0-9]+ ignored" "$out" | tail -1 || true)
            passed=$(sed -E "s/.* ([0-9]+) passed.*/\1/" <<<"$counts"); nfail=$(sed -E "s/.* ([0-9]+) failed.*/\1/" <<<"$counts")
            ignored=$(sed -E "s/.* ([0-9]+) ignored.*/\1/" <<<"$counts")
            case "$REPEAT_TEST" in *::*) want_one=1 ;; *) want_one=0 ;; esac
            if [ -z "$counts" ] || [ "$ignored" != 0 ] || [ $((passed + nfail)) -lt 1 ] ||
                { [ "$want_one" = 1 ] && [ $((passed + nfail)) != 1 ]; }; then
                echo "run $i: unexpected test count (${counts:-no result line})" >>"$log"; rm -f "$out"; exit 1
            fi
            retried=$(grep -c "^reference timeouts retried in this test binary:" "$out" || true)
            result=pass; [ "$status" = 0 ] || { result=fail; failed=$((failed + 1)); }
            retried_total=$((retried_total + retried))
            printf "run %d: %.1f s, %s, %d passed, %d failed, reference timeouts retried: %d\n" "$i" "$elapsed" "$result" "$passed" "$nfail" "$retried" >>"$log"
            rm -f "$out"
        done
        echo "summary: runs=$REPEAT_RUNS failed=$failed reference_timeouts_retried=$retried_total; no case details retained" >>"$log"
        cat "$log"
        [ "$failed" = 0 ]
    '
