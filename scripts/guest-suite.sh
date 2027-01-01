#!/usr/bin/env bash
#
# guest-suite.sh [cargo test args...] -- THE WHOLE SUITE, INSIDE THE VM.
#
# The fs-linux-test-harness [test] guest_command: `chore test:vm` boots the
# VM and runs this from /repo, where the harness mounts this repository.
# On a Mac this is how the Linux tests run, against the same sources and
# the same pinned toolchain.
#
# rust-fs-core's guest-rust-run, run in place from the staged sibling,
# links the siblings, puts the toolchain and the build on the guest's own
# disk and installs the pinned toolchain; then the unit tier's tests run in
# the test profile, as do the combined fixture-oracle modules (including
# the C ABI) and the isolated whole-image fuzz gate. The fixtures are on
# the share (.vm-share/fixtures).
set -euo pipefail

[ "${FLTH_GUEST:-}" = 1 ] ||
    { echo "guest-suite.sh runs INSIDE the harness VM ('chore test:vm')." >&2; exit 1; }
export FLTH_GUEST=1
# ONE FOCUSED TIER, as a shared guest-test run: the workflow runs it with
# `vm.sh guest-test key-fields-focused`, so the harness owns the tree copy
# and rust-fs-core's guest-rust-run accepts the caller.
if [ "${1:-}" = key-fields-focused ]; then
    shift
    exec bash "$(dirname "$0")/guest-key-fields-focused.sh" "$@"
fi
# Named write_oracle tests (#704), from write-oracle-focused.yml.
if [ "${1:-}" = write-oracle-focused ]; then
    shift
    exec bash "$(dirname "$0")/guest-write-oracle-focused.sh" "$@"
fi
# One named check_oracle test (#700), from check-oracle-focused.yml.
if [ "${1:-}" = check-oracle-focused ]; then
    shift
    exec bash "$(dirname "$0")/guest-check-oracle-focused.sh" "$@"
fi
# ONE STREAM FOR THE SUITE. The harness runs this over `ssh -T`, which carries
# stdout and stderr as separate channels; when both reach the host's one tier
# log, cargo's `Running tests/main.rs` on stderr can arrive after the 10
# scratch_dir outcomes on stdout that belong to it (attempt 5, 2026-12-30:
# `tests/fuzz_decoders.rs ran 8 tests but 18 outcomes were found`). Merging
# them here, inside the guest, keeps each target header ahead of its outcomes.
exec 2>&1
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_BUILD_JOBS=2

cd /repo
# FS_CORE_CALLER names this repository: run directly rather than through
# core's core.sh, the script would otherwise take core for the caller.
#
# Every step runs, and the suite fails at the end if any did: a red oracle
# test must not hide what the reference tools, which only exist in here,
# say about the same change.
FS_CORE_CALLER=/repo exec bash /share/siblings/rust-fs-core/scripts/guest-rust-run.sh \
    fs-bcachefs /share rust-fs-core -- bash -c '
        set -uo pipefail
        # The images go in the [cache] directory, which has no size limit: see
        # fs-linux-test-harness.toml. test-scratch-run.sh roots its runs here.
        scratch="$CARGO_TARGET_DIR/test-scratch"
        mkdir -p /cache/test-scratch "$scratch"
        mountpoint -q "$scratch" || mount --bind /cache/test-scratch "$scratch" || {
            echo "guest-suite: cannot mount the scratch disk at $scratch" >&2
            exit 1
        }
        failed=0
        # Each cargo test runs in its own scratch root, removed on any exit.
        run=/repo/scripts/test-scratch-run.sh
        # Keep Cargo options before -- and forward libtest options after
        # the module filter.
        cargo_args=() test_args=()
        while (( $# )) && [[ $1 != -- ]]; do
            cargo_args+=("$1")
            shift
        done
        if (( $# )); then
            shift
            test_args=("$@")
        fi
        run_main() {
            local filter="$1"
            shift
            bash "$run" cargo test --no-fail-fast --locked "$@" \
                --test main "${cargo_args[@]}" -- "$filter" "${test_args[@]}"
        }

        # One controlled reference case first, independently of the broad matrix.
        bash "$run" cargo test --no-fail-fast --locked --features write,ffi --test main -- check_oracle_reconcile_dirent:: --nocapture || failed=1
        EXPECT_OVERFLOW_CHECKS=1 bash "$run" cargo test --no-fail-fast --locked --lib --test fuzz_decoders "${cargo_args[@]}" -- "${test_args[@]}" || failed=1
        run_main scratch_dir:: || failed=1
        run_main fixture_oracles:: --features write,ffi || failed=1
        bash "$run" cargo test --no-fail-fast --locked --features write --test oracle_fuzz_whole_image "${cargo_args[@]}" -- "${test_args[@]}" || failed=1
        # The checker against the reference checker, which only exists in
        # here; the writer makes some of its damaged images.
        for module in check_oracle check_oracle_snapshot_claims check_oracle_subvol_root check_oracle_extent_checksum \
            check_oracle_key_types check_oracle_never_started check_oracle_started_superblock
        do
            run_main "$module::" --features write,ffi || failed=1
        done
        # The write path, judged by the reference tools that only exist in
        # here; one test at a time, since they share one mount point.
        RUST_TEST_THREADS=1 bash "$run" cargo test --no-fail-fast --locked --features cli,write,ffi --test write_oracle "${cargo_args[@]}" -- "${test_args[@]}" || failed=1
        # The read tools against the reference tools on an image nothing has started.
        run_main read_oracle_never_started:: --features cli,write,ffi || failed=1
        exit "$failed"
    ' guest-suite "$@"
