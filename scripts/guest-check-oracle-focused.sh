#!/usr/bin/env bash
# ONE check_oracle TEST, AGAINST THE REFERENCE CHECKER, INSIDE THE GUEST (#700).
#
# tests/check_oracle.rs needs /usr/local/bin/bcachefs-ref, which only the
# harness guest has, and no CI job runs the whole guest suite. This runs the
# test named by its first argument (default: #743's need_discard case), with its
# output kept, so a run records both checkers' verdicts with its URL and SHA.
# It does not replace any full gate.
set -euo pipefail
[ "${FLTH_GUEST:-}" = 1 ] || {
    echo "check-oracle-focused needs the provisioned harness guest" >&2
    exit 1
}
test_name="${1:-both_checkers_agree_on_a_need_discard_key_gone_or_changed_type}"
[[ "$test_name" =~ ^[a-z0-9_]+$ ]] || {
    echo "check-oracle-focused: not a test name: $test_name" >&2
    exit 1
}
cd /repo
log=tmp/logs/check-oracle-focused.log
copy_log() { mkdir -p /share/logs && cp -f "$log" /share/logs/ 2>/dev/null || true; }
trap copy_log EXIT
# One rustc and one test at a time, as key-fields-focused measured for this guest.
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 CHECK_ORACLE_TEST="$test_name"
FS_CORE_CALLER=/repo bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -euo pipefail
        nice -n 10 cargo test --locked --features write,ffi --test main --no-run --quiet
        mkdir -p tmp/logs
        set +e
        scripts/test-scratch-run.sh cargo test --locked --features write,ffi --test main -- \
            "check_oracle::$CHECK_ORACLE_TEST" --exact --test-threads=1 --nocapture \
            2>&1 | tee tmp/logs/check-oracle-focused.log
        status=${PIPESTATUS[0]}
        set -e
        # Exactly one test ran: a renamed test must not pass as zero tests.
        grep -Eq "test result: (ok\. 1 passed; 0 failed|FAILED\. 0 passed; 1 failed)" \
            tmp/logs/check-oracle-focused.log || {
            echo "check-oracle-focused: $CHECK_ORACLE_TEST did not run exactly once" >&2
            exit 1
        }
        exit "$status"
    '
