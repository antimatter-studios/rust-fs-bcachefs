#!/usr/bin/env bash
#
# work-volume.sh -- WHAT THIS JOB HOLDS ON THE RUNNER'S WORK VOLUME (#751).
#
# The self-hosted runner pods give each job a `work` emptyDir, and the kubelet
# evicts the pod when the job writes more than its limit there ("usage of
# EmptyDir volume work exceeds the limit"). This prints, at the end of a job,
# the allocated size of each part a build can grow:
#
#   target                 the whole build directory
#   target/<profile>/deps  each profile's test programs and libraries
#   target/llvm-cov-target the coverage job's second, instrumented build
#   .vm-share              the unpacked fixtures (allocated, then apparent:
#                          the archive keeps holes, so the two differ)
#   tmp                    tier logs and scratch
#   RUNNER_TEMP            downloaded artifacts, such as fixtures.tar.gz
#   work volume            the directory that holds every checkout of the job,
#                          which is what the kubelet measures
#
# Each path gets its own `du`: GNU du counts a directory once per call, so
# `du -sh target target/*/deps` never printed the deps line.
#
# It warns past 80% of WORK_VOLUME_LIMIT_KIB and reports an error past it,
# and always exits 0: it is a measurement, and the kubelet already stops a
# job that is over. The default limit is the pods' 20 GiB.
#
#   scripts/work-volume.sh            # from the repository root
set -u

limit_kib="${WORK_VOLUME_LIMIT_KIB:-$(( 20 * 1024 * 1024 ))}"

human() { # KiB -> 1.2G style
    awk -v k="$1" 'BEGIN {
        split("K M G T", u, " "); i = 1
        while (k >= 1024 && i < 4) { k /= 1024; i++ }
        printf (k >= 10 || i == 1) ? "%.0f%s" : "%.1f%s", k, u[i]
    }'
}

sizes=()
measure() { # LABEL PATH [du options] -> prints one row
    local label="$1" path="$2"; shift 2
    [ -e "$path" ] || return 0
    local kib
    kib="$(du -sk "$@" -- "$path" 2>/dev/null | awk 'END { print $1 + 0 }')"
    printf '%-28s %8s  %s\n' "$label" "$(human "$kib")" "$path"
    sizes+=("$kib $label")
}

echo "work volume: what this job holds at its end (limit $(human "$limit_kib"))"
measure target target
for d in target/*/deps target/*/*/deps; do
    case "$d" in target/llvm-cov-target/*) continue ;; esac
    [ -d "$d" ] && measure "test programs (${d#target/})" "$d"
done
measure target/llvm-cov-target target/llvm-cov-target
for d in target/llvm-cov-target/*/deps; do
    [ -d "$d" ] && measure "coverage programs (${d#target/llvm-cov-target/})" "$d"
done
measure .vm-share .vm-share
measure ".vm-share apparent" .vm-share --apparent-size
measure tmp tmp
[ -n "${RUNNER_TEMP:-}" ] && measure RUNNER_TEMP "$RUNNER_TEMP"
# RUNNER_WORKSPACE is _work/<repo>; its parent holds this checkout, the
# siblings `chore siblings` clones beside it, the runner's temp and tools.
if [ -n "${RUNNER_WORKSPACE:-}" ]; then
    measure "work volume" "$(dirname "$RUNNER_WORKSPACE")"
fi

for row in "${sizes[@]}"; do
    kib="${row%% *}" label="${row#* }"
    [ "$label" = ".vm-share apparent" ] && continue
    if [ "$kib" -gt "$limit_kib" ]; then
        echo "::error::work volume: $label holds $(human "$kib"), over the $(human "$limit_kib") limit the pod is evicted at"
    elif [ "$kib" -gt $(( limit_kib * 8 / 10 )) ]; then
        echo "::warning::work volume: $label holds $(human "$kib"), past 80% of the $(human "$limit_kib") limit"
    fi
done

if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    {
        echo "### Work volume at the end of the job"
        echo
        echo "| Part | Allocated |"
        echo "|---|---|"
        for row in "${sizes[@]}"; do echo "| ${row#* } | $(human "${row%% *}") |"; done
    } >> "$GITHUB_STEP_SUMMARY"
fi
exit 0
