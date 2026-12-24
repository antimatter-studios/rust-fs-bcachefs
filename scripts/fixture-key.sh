#!/usr/bin/env bash
# fixture-key.sh [TREE]              print the key of TREE's fixtures (default HEAD)
# fixture-key.sh --manifest [TREE]   print what that key is a hash of
# fixture-key.sh --harness-sha       resolve the configured harness tag for HEAD
# fixture-key.sh --reference-version resolve the reference version the key holds
# fixture-key.sh --files             print the files the key reads, one a line
# fixture-key.sh --changed-from BASE print changed=true or changed=false, for HEAD
#
# THE KEY NAMES WHAT A FIXTURES BUILD IS MADE FROM. Two trees with one key make
# their fixtures the same way, so a build made for one is kept for the other
# (scripts/kept-fixtures.sh). A change to anything below gets a new key, so no
# kept build answers it and the run builds fresh:
#
# - the fixture scripts: every script `chore fixtures` runs;
# - the reference tools: the version resolved for the build, and the scripts that
#   resolve and install it; the harness's config and its pinned ref;
# - this crate's writer: `chore fixtures` builds the tools and the reference
#   kernel module judges a file they write (scripts/kernel-oracle.sh, #141), so
#   every source file the write verb reaches, and what it is compiled with;
# - the `fixtures` task and the ci.yml job that run all of it;
# - GENERATION, which asks for a new build when nothing else changed.
#
# A checker, reader-only or test change is not here: it reads the same images.
# tests/scripts/fixture-key-covers-its-inputs.sh fails if a script the fixture
# build reaches, or a source file the writer reaches, is missing below.
#
# Read repository inputs by blob. Resolve the moving harness tag and the newest
# reference version unless CI supplies what it is building with, in
# LINUX_HARNESS_SHA and REFERENCE_VERSION, or what was recorded with an artifact.
set -euo pipefail

# Raise this to ask for a new build when no input changed: a fresh build differs
# from the kept one (.github/workflows/fixtures-fresh.yml) and that is accepted.
GENERATION=1

FILES=(
    # The fixture scripts.
    scripts/build-fixtures.sh
    scripts/guest-build-fixtures.sh
    scripts/guest-watchdog.sh
    scripts/guest-write-study.sh
    scripts/guest-age.py
    scripts/fixture-tree.py
    scripts/ficlone.c
    scripts/prealloc.c
    scripts/kernel-oracle.sh
    scripts/kernel-oracle-boot.sh
    scripts/kernel-oracle-init.sh
    scripts/kernel-oracle-hang.py
    scripts/cli-install.sh
    # The reference pin.
    scripts/vm-setup.sh
    fs-linux-test-harness.toml
    # The oracle tar the fixtures build installs: the container, its pin, and
    # the command that builds it on the host before the guest boots; and how
    # the reference module's container installs the pinned packages.
    scripts/oracle/build.sh
    scripts/oracle/Dockerfile.bcachefs
    scripts/oracle/reference-version.sh
    scripts/oracle/install-reference-debs.sh
    # This crate's writer, and what it is compiled with.
    Cargo.toml
    Cargo.lock
    rust-toolchain.toml
    src/lib.rs
    src/bkey.rs
    src/btree.rs
    src/compress.rs
    src/crypt.rs
    src/csum.rs
    src/error.rs
    src/extent.rs
    src/fs.rs
    src/inode.rs
    src/journal.rs
    src/siphash.rs
    src/superblock.rs
    src/util.rs
    src/write.rs
    src/write_alloc.rs
    src/write_journal.rs
    src/write_nodes.rs
    src/xattr.rs
    src/cli/main.rs
    src/cli/device.rs
    src/cli/fs.rs
    src/cli/fs_write.rs
    src/cli/import.rs
)

die() {
    echo "fixture-key: $*" >&2
    exit 1
}

# The lines of a two-space-indented block of a YAML file: its `  NAME:` line and
# what is indented under it, up to the next line indented two spaces.
#
# awk reads to the end rather than `exit` at the block's end: an early exit can
# close the pipe while `git show` is still writing, git dies of SIGPIPE, and under
# `set -o pipefail` the caller fails silently (unit, on some hosted runners).
block() {
    git show "$2:$1" | awk -v start="  $3:" '
        done { next }
        $0 == start { inside = 1; print; next }
        inside && (/^  [^ ]/ || /^[^ ]/) { inside = 0; done = 1; next }
        inside { print }'
}

harness_sha() {
    local tree="$1" sha="${LINUX_HARNESS_SHA:-}" url tag refs
    if [ -z "$sha" ]; then
        url="$(git show "$tree:chores.yml" | awk '$1 == "LINUX_HARNESS_URL:" { print $2 }')"
        [ -n "$url" ] || die "chores.yml does not name the harness URL"
        tag="$(git show "$tree:chores.yml" | awk '$1 == "LINUX_HARNESS_REF:" { print $2 }')"
        [ -n "$tag" ] || die "chores.yml does not name the harness tag"
        refs="$(git ls-remote --exit-code "$url" "refs/tags/$tag" "refs/tags/$tag^{}")" ||
            die "cannot resolve the harness $tag tag"
        # For an annotated tag use the peeled commit.
        sha="$(printf '%s\n' "$refs" | awk -v ref="refs/tags/$tag" '$2 == ref { tag=$1 } $2 == ref "^{}" { commit=$1 } END { print commit ? commit : tag }')"
    fi
    [[ "$sha" =~ ^[0-9a-f]{40}$ ]] || die "invalid harness commit SHA"
    printf '%s\n' "$sha"
}

# The architecture the fixtures job builds on, so every machine asks for the same
# build. scripts/oracle/reference-version.sh answers REFERENCE_VERSION when set.
reference_version() {
    bash "$here/oracle/reference-version.sh" amd64 || die "cannot resolve the reference version"
}

manifest() {
    local tree="$1" file listed text sha
    git rev-parse --verify --quiet "$tree^{tree}" >/dev/null || die "$tree is not a tree"
    # The tree's own generation, so a pull request's raise reads as a change.
    git show "$tree:scripts/fixture-key.sh" | awk -F= '!found && $1 == "GENERATION" { print "generation " $2; found = 1 }'
    listed="$(git ls-tree "$tree" -- "${FILES[@]}")"
    for file in "${FILES[@]}"; do
        printf '%s\n' "$listed" | awk -F '\t' -v f="$file" '$2 == f { found = 1 } END { exit !found }' ||
            die "$file is not in $tree: the key would miss it"
    done
    printf '%s\n' "$listed"
    text="$(git show "$tree:chores.yml" | awk '$1 == "FS_CORE_REF:" || $1 == "LINUX_HARNESS_REF:"')"
    [ "$(printf '%s\n' "$text" | grep -c .)" = 2 ] || die "chores.yml does not name both sibling pins"
    if [[ "$text" == *'LINUX_HARNESS_REF: latest'* ]]; then
        sha="$(harness_sha "$tree")" || return
        text="$(printf '%s\n' "$text" | sed "s/LINUX_HARNESS_REF: latest/LINUX_HARNESS_SHA: $sha/")"
    fi
    printf '%s\n' "$text"
    text="$(reference_version)" || return
    printf 'REFERENCE_VERSION: %s\n' "$text"
    text="$(block chores.yml "$tree" fixtures)"
    [ -n "$text" ] || die "chores.yml has no fixtures task"
    printf '%s\n' "$text"
    text="$(block .github/workflows/ci.yml "$tree" fixtures)"
    [ -n "$text" ] || die "ci.yml has no fixtures job"
    printf '%s\n' "$text"
}

sha256() {
    if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -d' ' -f1
}

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$here/.."
case "${1:-}" in
    --harness-sha) harness_sha HEAD ;;
    --reference-version) reference_version ;;
    --files) printf '%s\n' "${FILES[@]}" ;;
    --manifest) manifest "${2:-HEAD}" ;;
    --changed-from)
        # A base that lacks an input cannot have this tree's key: the input is new.
        # Compare both trees against the same snapshot of the moving tag.
        if git show HEAD:chores.yml | grep -Fx '  LINUX_HARNESS_REF: latest' >/dev/null; then
            LINUX_HARNESS_SHA="$(harness_sha HEAD)"
        fi
        REFERENCE_VERSION="$(reference_version)"
        export REFERENCE_VERSION
        head="$(manifest HEAD)"
        if base="$(manifest "${2:?--changed-from needs a base}" 2>/dev/null)" && [ "$base" = "$head" ]; then
            echo "changed=false"
        else
            echo "changed=true"
        fi
        ;;
    *)
        # Through a file: a failed manifest fails here, which a pipe would hide.
        out="$(manifest "${1:-HEAD}")"
        printf '%s\n' "$out" | sha256
        ;;
esac
