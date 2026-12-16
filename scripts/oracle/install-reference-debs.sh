#!/usr/bin/env bash
# Install pinned reference packages from apt.bcachefs.org, inside a Debian 13
# container (never on a workstation: docs/clean-room.md, S10).
#
#   bash install-reference-debs.sh VERSION PACKAGE...
#
# The repository's signed Packages index recorded the digests below for the
# original binaries. If the pool removes them, rebuild from the immutable
# release commit.
set -euo pipefail

if [ "$#" -lt 2 ]; then
    echo "usage: $0 VERSION PACKAGE..." >&2
    exit 2
fi
version="$1"
shift

POOL=https://apt.bcachefs.org/trixie/pool/main/b/bcachefs-tools

# VERSION ARCH PACKAGE SHA-256, from the repository's Packages index.
DIGESTS='
1.39.7 amd64 bcachefs-kernel-dkms b37ab80745c29b211f31f9f9e0b2b182e8ac5aa363b5ea0f2127de0d1a802d2f
1.39.7 amd64 bcachefs-tools 0672c888755d1ee1a6665fc6d2874516db3cb94375faf75cc2cf086732d01894
1.39.7 arm64 bcachefs-kernel-dkms 2d40dfa4372e789f9441f9108a8d07feb471560aae5730ae8d1e7a68fb72d7de
1.39.7 arm64 bcachefs-tools 966899a127096ef33fd428df1b13c33d693f83c01d6b53d51e98c0b8cd3fb04f
'

export DEBIAN_FRONTEND=noninteractive
if ! command -v curl >/dev/null || [ ! -e /etc/ssl/certs/ca-certificates.crt ]; then
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null
fi

# The kernel oracle forwards only these diagnostics, keeping apt and compiler
# output in the disposable container.
if ! { : >&3; } 2>/dev/null; then
    exec 3>&2
fi

download() {
    local url="$1" dest="$2" status=0
    http_status="$(curl -fsSL --retry 5 --retry-delay 2 --write-out '%{http_code}' \
        -o "$dest" "$url")" || status=$?
    if [ "$status" -ne 0 ]; then
        printf 'install-reference-debs: download of %s failed (HTTP %s, curl exit %s)\n' \
            "$url" "${http_status:-000}" "$status" >&3
    fi
    return "$status"
}

build_from_release() {
    local source_commit source_sha release_date source_dir pkg deb
    case "$version" in
        1.39.7)
            # Upstream's annotated v1.39.7 tag peels to this commit.
            source_commit=1098e5d778ef5c0be68f4350aa1c032a88668723
            source_sha=d06fd85dd48f8b6bf0608e8d8a9b453ab3c2b099d905d04d5f2d54294d226642
            release_date="Sun, 04 Oct 2026 15:41:41 +0000"
            ;;
        *)
            printf 'install-reference-debs: no pinned release archive for %s\n' "$version" >&3
            return 1
            ;;
    esac
    download "https://codeload.github.com/koverstreet/bcachefs-tools/tar.gz/$source_commit" \
        "$dir/source.tar.gz"
    if ! printf '%s  %s\n' "$source_sha" "$dir/source.tar.gz" | sha256sum --check --status; then
        printf 'install-reference-debs: release %s archive does not match SHA-256 %s\n' \
            "$version" "$source_sha" >&3
        return 1
    fi

    printf 'install-reference-debs: building v%s from the verified release archive (%s)\n' \
        "$version" "$source_sha" >&3
    source_dir="$dir/bcachefs-tools-$source_commit"
    (
        trap 'status=$?; if [ "$status" -ne 0 ]; then
            printf "install-reference-debs: v%s source package build failed at %s (exit %s)\n" \
                "$version" "$stage" "$status" >&3
        fi' EXIT
        stage=extract
        tar -xzf "$dir/source.tar.gz" -C "$dir"
        stage=dependencies
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends build-essential dpkg-dev bindgen clang
        apt-get build-dep -y -qq --no-install-recommends "$source_dir"
        cd "$source_dir"
        stage=metadata
        if [ "$(dpkg-parsechangelog -SVersion)" != "1:$version" ]; then
            # The tag's changelog predates the release.
            {
                printf 'bcachefs-tools (1:%s) unstable; urgency=medium\n\n' "$version"
                printf '  * Rebuild the upstream release.\n\n'
                printf ' -- Reference build <reference@localhost>  %s\n\n' "$release_date"
                cat debian/changelog
            } >debian/changelog.release
            mv debian/changelog.release debian/changelog
        fi
        stage=vendor
        cargo vendor --locked vendor
        stage=package
        DEB_BUILD_OPTIONS=parallel=4 dpkg-buildpackage -us -uc -b
    ) >/tmp/bcachefs-reference-package-build.log 2>&1

    debs=()
    for pkg in "$@"; do
        deb="$dir/${pkg}_${version}_${arch}.deb"
        if [ ! -f "$deb" ] || [ "$(dpkg-deb -f "$deb" Version)" != "1:$version" ]; then
            printf 'install-reference-debs: the release build did not produce %s\n' "${deb##*/}" >&3
            return 1
        fi
        debs+=("$deb")
    done
}

arch="$(dpkg --print-architecture)"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
debs=()
digests=()
for pkg in "$@"; do
    want="$(awk -v v="$version" -v a="$arch" -v p="$pkg" '$1 == v && $2 == a && $3 == p {print $4}' <<<"$DIGESTS")"
    if [ -z "$want" ]; then
        echo "install-reference-debs: no recorded SHA-256 for $pkg $version on $arch; add it to $0 from the repository's Packages index" >&2
        exit 1
    fi
    debs+=("$dir/${pkg}_${version}_${arch}.deb")
    digests+=("$want")
done

for index in "${!debs[@]}"; do
    deb="${debs[index]}"
    want="${digests[index]}"
    status=0
    download "$POOL/${deb##*/}" "$deb" || status=$?
    case "$status:$http_status" in
        0:*) ;;
        22:404)
            build_from_release "$@"
            break
            ;;
        *) exit "$status" ;;
    esac
    got="$(sha256sum "$deb" | cut -d' ' -f1)"
    if [ "$got" != "$want" ]; then
        printf 'install-reference-debs: %s has SHA-256 %s, expected %s\n' "${deb##*/}" "$got" "$want" >&3
        exit 1
    fi
done

# apt takes a local .deb by its absolute path.
apt-get update -qq
apt-get install -y -qq --no-install-recommends "${debs[@]}"
