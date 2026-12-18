#!/usr/bin/env bash
# build.sh — compile the reference tool once, in a container, and export the
# chroot the guest runs it from.
#
#   scripts/oracle/build.sh            # build if the tar is not there
#   scripts/oracle/build.sh --force    # rebuild
#
# THE SAME COMMAND IN CI AND ON A WORKSTATION. This is the only place the
# reference tools are compiled; the guest only unpacks the tar it writes
# (scripts/vm-setup.sh). `docker` is all it needs, and both have it.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
# The newest upstream release, never a pin (#874). The guest reads back the
# version recorded beside the tar, so host and guest never disagree.
PIN="$(bash "$REPO/scripts/oracle/reference-version.sh")"
OUT="${FLTH_ORACLE_DIR:-$REPO/.oracle}"
TAR="$OUT/bcachefs-$PIN.tar"
mkdir -p "$OUT"
printf '%s\n' "$PIN" >"$OUT/reference-version"
echo "oracle: reference bcachefs-tools $PIN"

if [ -f "$TAR" ] && [ "${1:-}" != --force ]; then
    echo "oracle: $TAR is already built (--force rebuilds it)"
    exit 0
fi

mkdir -p "$OUT"
docker build --build-arg "REF_VERSION=$PIN" \
    -t "bcachefs-oracle:$PIN" \
    -f "$REPO/scripts/oracle/Dockerfile.bcachefs" "$REPO"

# THE IMAGE MUST RUN WHAT IT SHIPS, and a wrong library is found here rather
# than on the first guest that boots it. A RUN in the Dockerfile cannot do
# this: the runners' default seccomp profile refuses io_getevents, which
# bcachefs-tools calls at startup, and `docker build` has no flag to lift it.
# The differential and kernel runs already start their containers with
# `--security-opt seccomp=unconfined` for exactly this.
docker run --rm --security-opt seccomp=unconfined \
    "bcachefs-oracle:$PIN" bcachefs version

# Exported, not saved: the guest unpacks the rootfs and chroots into it, and a
# saved image would need a runtime to unpack it again.
name="bcachefs-oracle-export-$$"
docker create --name "$name" "bcachefs-oracle:$PIN" >/dev/null
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
docker export "$name" > "$TAR.partial"
mv -f "$TAR.partial" "$TAR"
docker rm -f "$name" >/dev/null
trap - EXIT
echo "oracle: $TAR ($(du -h "$TAR" | cut -f1))"
