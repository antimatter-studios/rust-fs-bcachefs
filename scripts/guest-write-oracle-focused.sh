#!/usr/bin/env bash
# NAMED write_oracle TESTS, AGAINST THE REFERENCE MOUNT AND CHECKER, INSIDE
# THE GUEST (#704, WRITES-IMPORTS-SRC-01, SRC-04 and SRC-05).
#
# tests/write_oracle.rs needs the reference checker and the reference
# implementation's mount, which only the harness guest has, and no CI job
# runs the whole guest suite. This runs the tests named by its arguments, one
# or more names separated by spaces (default: #441's 64 MiB file written in
# 1 MiB positioned calls), in one guest boot, with their output kept, so a
# run records each verdict with its URL and SHA. It does not replace any full
# gate.
set -euo pipefail
[ "${FLTH_GUEST:-}" = 1 ] || {
    echo "write-oracle-focused needs the provisioned harness guest" >&2
    exit 1
}
# The names may arrive as one argument or several (vm.sh's ssh re-splits).
read -ra tests <<<"${*:-positioned_writes_of_a_64_mib_file_match_the_reference}"
[ "${#tests[@]}" -gt 0 ] || {
    echo "write-oracle-focused: no test named" >&2
    exit 1
}
for test_name in "${tests[@]}"; do
    [[ "$test_name" =~ ^[a-z0-9_]+$ ]] || {
        echo "write-oracle-focused: not a test name: $test_name" >&2
        exit 1
    }
done
cd /repo
log=tmp/logs/write-oracle-focused.log
copy_log() { mkdir -p /share/logs && cp -f "$log" /share/logs/ 2>/dev/null || true; }
trap copy_log EXIT
# One rustc and one test at a time, as key-fields-focused measured for this guest.
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 WRITE_ORACLE_TESTS="${tests[*]}"
FS_CORE_CALLER=/repo bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -euo pipefail
        read -ra tests <<<"$WRITE_ORACLE_TESTS"
        nice -n 10 cargo test --locked --features cli,write,ffi --test write_oracle --no-run --quiet
        mkdir -p tmp/logs
        set +e
        scripts/test-scratch-run.sh cargo test --locked --features cli,write,ffi --test write_oracle -- \
            "${tests[@]}" --exact --test-threads=1 --nocapture \
            2>&1 | tee tmp/logs/write-oracle-focused.log
        status=${PIPESTATUS[0]}
        set -e
        # Exactly the named tests ran: a renamed test must not pass as zero tests.
        result=$(grep -Eo "test result: (ok|FAILED)\. [0-9]+ passed; [0-9]+ failed" \
            tmp/logs/write-oracle-focused.log | tail -n 1 || true)
        passed=$(sed -E "s/.* ([0-9]+) passed.*/\1/" <<<"$result")
        failed=$(sed -E "s/.* ([0-9]+) failed.*/\1/" <<<"$result")
        [ -n "$result" ] && [ $((passed + failed)) -eq "${#tests[@]}" ] || {
            echo "write-oracle-focused: ${#tests[@]} named, but ran: ${result:-none}" >&2
            exit 1
        }
        exit "$status"
    '
