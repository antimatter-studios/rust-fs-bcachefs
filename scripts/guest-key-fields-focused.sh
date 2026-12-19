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
copy_log() {
    if mkdir -p /share/logs; then
        cp -f tmp/logs/key-fields-focused.log /share/logs/ 2>/dev/null || true
    fi
}
trap copy_log EXIT
# One rustc and one test at a time. The guest uses the harness's low profile,
# and its disk writes reach the host through QEMU's page cache, inside
# the job's 4 GiB: with two tests copying fixture images at once, run
# 46535475136 lost its runner 13 minutes in, with no log.
export CARGO_BUILD_JOBS=1
# The root cgroup has no memory.peak. Give each phase a fresh accounting
# scope so the kernel records its peak, including page cache charged to it,
# without requiring reset support. The harness reports the guest-wide peak.
mem() { grep -E "^(AnonPages|Cached|Shmem):" /proc/meminfo; }
measure_phase() {
    # shellcheck disable=SC2016 # The scope's shell expands these expressions.
    systemd-run --quiet --scope --property=MemoryAccounting=yes -- bash -c '
        set -euo pipefail
        phase="$1"
        shift
        status=0
        "$@" || status=$?
        cgroup="$(sed -n "s/^0:://p" /proc/self/cgroup)"
        if [[ -n "$cgroup" && "$cgroup" != / ]] &&
            read -r peak < "/sys/fs/cgroup$cgroup/memory.peak" &&
            [[ "$peak" =~ ^[0-9]+$ ]]; then
            echo "kf-memory: $phase peak=$peak bytes" >&2
        else
            echo "kf-memory: cannot read the $phase scope peak ($cgroup)" >&2
            if (( status == 0 )); then status=1; fi
        fi
        mem >&2
        exit "$status"
    ' kf-memory "$@"
}
export -f mem measure_phase
echo "kf-memory: baseline" >&2
mem >&2
FS_CORE_CALLER=/repo bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -euo pipefail
        measure_phase compile nice -n 10 cargo test --locked --features write,ffi \
            --test main --test write_oracle --no-run --quiet
        measure_phase tests bash /share/siblings/rust-fs-core/scripts/tier.sh --refuse-ignored \
            test:key-fields-focused key-fields-focused 160 16000 -- bash -c '\''
                set -euo pipefail
                cargo test --locked --features write,ffi --test main -- fixture_oracles::oracle_check_key_fields::
                for case_name in \
                    a_reference_key_refusal_keeps_its_reason_with_its_own_header \
                    a_sized_bucket_gens_key_is_refused_by_the_reference \
                    an_xattr_key_in_the_dirents_btree_is_refused_by_the_reference
                do
                    scripts/test-scratch-run.sh cargo test --locked --features write,ffi --test write_oracle \
                        "$case_name" -- --exact --test-threads=1
                done
                # #703 FIX-01: the logged-op truncation pair, judged in the guest
                # by the reference and by this checker (no CI job runs it).
                for case_name in \
                    check_oracle_key_types::a_short_logged_op_truncate_value_is_rejected_by_both_checkers \
                    check_oracle_key_types::an_exact_fit_logged_op_truncate_value_is_not_refused_for_its_size_by_either_checker
                do
                    scripts/test-scratch-run.sh cargo test --locked --features write,ffi --test main \
                        "$case_name" -- --exact --test-threads=1
                done
            '\''
        python3 -c '\''
import pathlib, re
text = pathlib.Path("tmp/logs/key-fields-focused.log").read_text()
counts = re.findall(r"test result: ok\. (\d+) passed; 0 failed; 0 ignored;", text)
# The module includes the inline-data size regression from #842.
assert counts == ["32", "1", "1", "1", "1", "1"], counts
print("key-fields-focused: 37 passed, 0 failed, 0 ignored")
'\''
        mkdir -p /share/logs && cp -f tmp/logs/key-fields-focused.log /share/logs/ || true
    '
