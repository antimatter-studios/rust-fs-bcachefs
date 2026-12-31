# shellcheck shell=bash
# tests/cli/lib.sh -- what every tests/cli/test-*.sh sources.
#
# The house style: `ok`/`fail`, a `fails` counter, `set -uo pipefail` (not
# -e, so later checks still run after one fails), a sandbox under the
# repository's tmp/, and `finish` last, which prints the count
# test-floor.sh reads and the trailing `<name>: all checks passed` line
# scripts/test-cli.sh requires.
#
# The tools are whatever PATH finds: scripts/test-cli.sh has already made
# sure they are ours before any file runs.
set -uo pipefail

NAME="$(basename "$0" .sh)"
REPO="$(cd "$(dirname "$0")/../.." && pwd -P)"
# On Windows (Git Bash) the tools are Windows programs: they are handed, and
# report back, Windows paths. The mixed form, D:/a/..., is one bash reads as
# well, so every path built from REPO, SANDBOX or FIXTURES is the same text on
# both sides.
if command -v cygpath >/dev/null 2>&1; then REPO="$(cygpath -m "$REPO")"; fi
CRATE="$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$REPO/Cargo.toml" | head -n 1)"
FIXTURES="$REPO/.vm-share/fixtures"

passed=0
fails=0
ok() { passed=$((passed + 1)); }
fail() {
    echo "FAIL  $NAME: $*" >&2
    fails=$((fails + 1))
}

# check DESCRIPTION COMMAND...: ok if COMMAND succeeds, else fail naming it.
check() {
    local what="$1"
    shift
    if "$@"; then ok; else fail "$what"; fi
}

# need_fixture NAME: the image NAME.img and its manifest exist, or the whole
# file fails naming the task that builds them. Nothing skips.
need_fixture() {
    if [ ! -f "$FIXTURES/$1.img" ] || [ ! -f "$FIXTURES/$1.json" ]; then
        echo "FAIL  $NAME: $FIXTURES/$1.img or its manifest $1.json is missing -- build the fixtures with \`chore fixtures\`" >&2
        echo "test result: FAILED. $passed passed; 1 failed"
        exit 1
    fi
}

# need_image NAME: the image NAME.img exists, or the whole file fails naming
# the task that builds it. For images such as write-study/base that the
# reference's reports describe but no manifest does. Nothing skips.
need_image() {
    if [ ! -f "$FIXTURES/$1.img" ]; then
        echo "FAIL  $NAME: $FIXTURES/$1.img is missing -- build the fixtures with \`chore fixtures\`" >&2
        echo "test result: FAILED. $passed passed; 1 failed"
        exit 1
    fi
}

# sha256 [FILE]: the SHA-256 of FILE, or of standard input, as hex. GNU coreutils
# names it sha256sum; macOS and Perl name it shasum.
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        if [ "$#" -gt 0 ]; then sha256sum "$@" | cut -d' ' -f1; else sha256sum | cut -d' ' -f1; fi
    else
        if [ "$#" -gt 0 ]; then shasum -a 256 "$@" | cut -d' ' -f1; else shasum -a 256 | cut -d' ' -f1; fi
    fi
}

mkdir -p "$REPO/tmp"
SANDBOX="$(mktemp -d "$REPO/tmp/cli-$NAME.XXXXXX")"
if command -v cygpath >/dev/null 2>&1; then
    SANDBOX="$(cygpath -m "$SANDBOX")"
    # jq.exe ends every line it prints with CRLF, and a listing built from it
    # then never equals one built in bash. pipefail keeps jq -e's status.
    jq() { command jq "$@" | tr -d '\r'; }
fi
trap 'rm -rf "$SANDBOX"' EXIT HUP INT TERM

finish() {
    if [ "$fails" -gt 0 ]; then
        echo "test result: FAILED. $passed passed; $fails failed"
        exit 1
    fi
    echo "test result: ok. $passed passed; 0 failed"
    echo "$NAME: all checks passed"
    exit 0
}
