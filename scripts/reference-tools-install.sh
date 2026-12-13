#!/usr/bin/env bash
# Install the pinned reference tools inside a Debian 13 container. It is read
# on stdin by `docker exec -i -e REF_VERSION=X CONTAINER bash -eu`, so it needs
# nothing from the repository.
#
# apt.bcachefs.org keeps only its newest version in the package index: on
# 2026-12-12 the index went from 1:1.39.7 to 1:1.40.0 and `apt-get install
# bcachefs-tools=1:1.39.7` failed for every pull request, although the 1.39.7
# file is still in the pool. So the pinned file is fetched from the pool and its
# sha256 is checked before apt installs it (apt resolves its dependencies from
# Debian). A version with no recorded sha256 is refused, never taken unchecked.
#
# With REF_KERNEL_DKMS=1 the reference kernel module's DKMS package, from the same
# pool, is installed in the same apt call (the kernel oracle's container, which
# installs the kernel headers first so DKMS builds the module). It is the dkms
# package of the same version, checked the same way.
export DEBIAN_FRONTEND=noninteractive
: "${REF_VERSION:?REF_VERSION is not set}"

case "$REF_VERSION" in
    1.39.7)
        sha256=0672c888755d1ee1a6665fc6d2874516db3cb94375faf75cc2cf086732d01894
        dkms_sha256=b37ab80745c29b211f31f9f9e0b2b182e8ac5aa363b5ea0f2127de0d1a802d2f
        ;;
    *)
        echo "reference-tools-install: no recorded sha256 for bcachefs-tools $REF_VERSION" >&2
        exit 1
        ;;
esac

apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null
deb="/tmp/bcachefs-tools_${REF_VERSION}_amd64.deb"
curl -fsSL --retry 3 -o "$deb" \
    "https://apt.bcachefs.org/trixie/pool/main/b/bcachefs-tools/bcachefs-tools_${REF_VERSION}_amd64.deb"
echo "$sha256  $deb" | sha256sum -c - >&2
debs=("$deb")
if [ "${REF_KERNEL_DKMS:-}" = 1 ]; then
    dkms_deb="/tmp/bcachefs-kernel-dkms_${REF_VERSION}_amd64.deb"
    curl -fsSL --retry 3 -o "$dkms_deb" \
        "https://apt.bcachefs.org/trixie/pool/main/b/bcachefs-tools/bcachefs-kernel-dkms_${REF_VERSION}_amd64.deb"
    echo "$dkms_sha256  $dkms_deb" | sha256sum -c - >&2
    debs+=("$dkms_deb")
fi
apt-get install -y -qq --no-install-recommends "${debs[@]}" >/dev/null
bcachefs version
