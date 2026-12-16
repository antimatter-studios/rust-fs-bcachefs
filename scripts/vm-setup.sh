#!/usr/bin/env bash
#
# vm-setup.sh -- the fs-linux-test-harness [setup] script. Runs as root
# INSIDE the VM, re-applied by the harness whenever this file changes.
#
# THE ORACLE IS THE REFERENCE USERSPACE TOOL, AT ARM'S LENGTH. It is
# GPL-licensed. It is built here, inside the disposable guest, from the
# upstream release tarball, and it never leaves the guest: nothing in this
# repository links it, copies it or reads its source (docs/clean-room.md).
# Its source tree is deleted as soon as the binary is installed.
# Fixture scripts reach it only through the `bcachefs-ref` wrapper this
# script installs, by role: "the reference formatter", "the reference
# lister".
#
# WHY A CHROOT. The guest is Debian 12, whose userspace-RCU library is too
# old for current releases of the tool (the tool's own install notes say
# so), and the distribution has no current package of it. A Debian 13
# chroot made with debootstrap has every build dependency at a version
# that works; the Rust compiler comes from rustup, because the tool's minimum
# moves with each release (scripts/oracle/Dockerfile.bcachefs, #874).
#
# WHY NO KERNEL MODULE. The formatter populates an image from a directory
# tree itself (`format --source`), and every reading of an image is done by
# the tool's userspace copy of the filesystem. The AGED fixtures need a
# running filesystem to write them, and that is the same userspace copy
# mounted through FUSE (the tool's documented, experimental `fusemount`,
# built with BCACHEFS_FUSE=1): no guest kernel this harness boots carries
# bcachefs, which is maintained out of mainline. Every aged image must
# then pass the reference checker, so a fault of the FUSE path cannot
# reach a fixture unnoticed.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

# THE REPOSITORY'S OWN PATH IN THE GUEST, where the harness mounts this
# checkout. The pin is read from it, so there is one declaration of it.
REPO=/repo
# The reference tools follow upstream's newest release, never a pin (#874).
# The host resolved it when it built the oracle tar (scripts/oracle/build.sh)
# and recorded it beside the tar; read that, so the guest unpacks the very
# build the host made. Without it, resolve it the same way.
if [ -n "${FLTH_ORACLE_TAR:-}" ] && [ -f "$(dirname "$FLTH_ORACLE_TAR")/reference-version" ]; then
    REF_VERSION="$(cat "$(dirname "$FLTH_ORACLE_TAR")/reference-version")"
elif [ -f "$REPO/.oracle/reference-version" ]; then
    REF_VERSION="$(cat "$REPO/.oracle/reference-version")"
else
    REF_VERSION="$(bash "$REPO/scripts/oracle/reference-version.sh")"
fi
echo "vm-setup: reference bcachefs-tools $REF_VERSION"
# What the build marker records: the version and the build options.
REF_BUILD="$REF_VERSION fuse"
ROOT=/srv/ref-trixie

apt-get update -qq
# build-essential: the in-guest suite (`chore test:vm`, scripts/guest-suite.sh)
# compiles this crate in the guest itself, and its build scripts need a C
# linker. NOTHING HERE BUILDS THE REFERENCE TOOLS: they arrive as the chroot
# tar below, compiled once in a container (scripts/oracle/Dockerfile.bcachefs).
apt-get install -y -qq jq xxd coreutils fuse3 build-essential >/dev/null

if [ "$(cat "$ROOT/.ref-version" 2>/dev/null || true)" != "$REF_BUILD" ]; then
    oracle_tar="${FLTH_ORACLE_TAR:-/repo/.oracle/bcachefs-$REF_VERSION.tar}"
    [ -f "$oracle_tar" ] || {
        echo "vm-setup: $oracle_tar is not there. Build it once with" >&2
        echo "          scripts/oracle/build.sh, or pass FLTH_ORACLE_TAR." >&2
        exit 1
    }
    rm -rf "$ROOT"
    mkdir -p "$ROOT"
    tar -xf "$oracle_tar" -C "$ROOT"
    echo "$REF_BUILD" > "$ROOT/.ref-version"
fi

# The one way anything in the guest reaches the reference tool. The share
# is bind-mounted at the same path inside the chroot, so an image path
# means the same thing on both sides.
cat > /usr/local/bin/bcachefs-ref <<WRAP
#!/usr/bin/env bash
set -euo pipefail
ROOT=$ROOT
for d in proc sys dev; do
    mountpoint -q "\$ROOT/\$d" || mount --rbind "/\$d" "\$ROOT/\$d"
done
mkdir -p "\$ROOT/share"
mountpoint -q "\$ROOT/share" || mount --bind /share "\$ROOT/share"
exec chroot "\$ROOT" /usr/local/sbin/bcachefs "\$@"
WRAP
chmod 0755 /usr/local/bin/bcachefs-ref
bcachefs-ref version
