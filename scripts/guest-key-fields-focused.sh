#!/usr/bin/env bash
# PR #226's unchanged size/snapshot cases, the inherited native refusals and
# #703's logged-op truncation pair (16 bytes refused, 24 bytes accepted).
# This is focused evidence; the full zero-ignored matrix remains required.
set -euo pipefail
[ "${FLTH_GUEST:-}" = 1 ] || {
    echo "key-fields-focused needs the provisioned harness guest" >&2
    exit 1
}
cd /repo
# The log is kept whatever ends the run, an OOM kill of the build included.
copy_log() { mkdir -p /share/logs && cp -f tmp/logs/key-fields-focused.log /share/logs/ 2>/dev/null || true; }
trap copy_log EXIT
# One rustc and one test at a time. The guest is capped at 2560 MiB,
# and its disk writes reach the host through QEMU's page cache, inside
# the job's 4 GiB: with two tests copying fixture images at once, run
# 46535475136 lost its runner 13 minutes in, with no log.
export CARGO_BUILD_JOBS=1
# WHERE THE GUEST'S MEMORY GOES: memory.peak per phase, plus the anonymous,
# file-cache and shmem parts at each phase's end. A peak made of Cached is
# reclaimable; one made of AnonPages is not.
mem() { grep -E "^(AnonPages|Cached|Shmem):" /proc/meminfo; }
peak() { cat /sys/fs/cgroup/memory.peak 2>/dev/null || echo unknown; }
reset_peak() { echo 0 > /sys/fs/cgroup/memory.peak 2>/dev/null || true; }
echo "kf-memory: base peak=$(peak)" >&2
mem >&2
reset_peak
FS_CORE_CALLER=/repo bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -euo pipefail
        nice -n 10 cargo test --locked --features write \
            --test main --test write_oracle --no-run --quiet
        echo "kf-memory: compile peak:" >&2
        cat /sys/fs/cgroup/memory.peak 2>/dev/null >&2 || true
        grep -E "^(AnonPages|Cached|Shmem):" /proc/meminfo >&2
        echo 0 > /sys/fs/cgroup/memory.peak 2>/dev/null || true
        bash /share/siblings/rust-fs-core/scripts/tier.sh --refuse-ignored \
            test:key-fields-focused key-fields-focused 160 16000 -- bash -c '\''
                set -euo pipefail
                cargo test --locked --features write --test main -- fixture_oracles::oracle_check_key_fields::
                for case_name in \
                    a_reference_key_refusal_keeps_its_reason_with_its_own_header \
                    a_sized_bucket_gens_key_is_refused_by_the_reference \
                    an_xattr_key_in_the_dirents_btree_is_refused_by_the_reference
                do
                    scripts/test-scratch-run.sh cargo test --locked --features write --test write_oracle \
                        "$case_name" -- --exact --test-threads=1
                done
                # #703 FIX-01: the logged-op truncation pair, judged in the guest
                # by the reference and by this checker (no CI job runs it).
                for case_name in \
                    check_oracle_key_types::a_short_logged_op_truncate_value_is_rejected_by_both_checkers \
                    check_oracle_key_types::an_exact_fit_logged_op_truncate_value_is_not_refused_for_its_size_by_either_checker
                do
                    scripts/test-scratch-run.sh cargo test --locked --features write --test main \
                        "$case_name" -- --exact --test-threads=1
                done
            '\''
        python3 -c '\''
import pathlib, re
text = pathlib.Path("tmp/logs/key-fields-focused.log").read_text()
counts = re.findall(r"test result: ok\. (\d+) passed; 0 failed; 0 ignored;", text)
assert counts == ["31", "1", "1", "1", "1", "1"], counts
print("key-fields-focused: 36 passed, 0 failed, 0 ignored")
'\''
        mkdir -p /share/logs && cp -f tmp/logs/key-fields-focused.log /share/logs/ || true
    '
status=$?
echo "kf-memory: end peak=$(peak)" >&2
mem >&2
exit "$status"
