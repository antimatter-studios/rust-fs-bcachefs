#!/usr/bin/env bash
# fs.bcachefs mkdir --parents, truncate, write --at and xattr on a copy of
# the write-study base, read back through the read verbs (upstream #906).
source "$(dirname "$0")/lib.sh"
need_image write-study/base
img="$SANDBOX/cap.img"
cp "$FIXTURES/write-study/base.img" "$img"

fs.bcachefs "$img" mkdir --parents /cap/a/b >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "mkdir --parents makes a missing chain ($(cat "$SANDBOX/e"))" test "$status" -eq 0
check "mkdir --parents reports the chain" jq -e '.path == "/cap/a/b" and .created == ["/cap", "/cap/a", "/cap/a/b"]' "$SANDBOX/o" >/dev/null
check "the end of the chain is a directory" test "$(fs.bcachefs "$img" stat /cap/a/b | jq -r .type)" = dir
cp "$img" "$SANDBOX/before.img"
fs.bcachefs "$img" mkdir -p /cap/a >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "mkdir -p over an existing chain exits 0" test "$status" -eq 0
check "mkdir -p over an existing chain makes nothing" jq -e '.created == []' "$SANDBOX/o" >/dev/null
check "mkdir -p over an existing chain writes nothing" cmp -s "$img" "$SANDBOX/before.img"

cp "$FIXTURES/write-study/base.img" "$img"
printf 'hello' >"$SANDBOX/h"
fs.bcachefs "$img" put /capfile --from "$SANDBOX/h" >/dev/null
printf 'XY' >"$SANDBOX/xy"
fs.bcachefs "$img" write --at 2 /capfile <"$SANDBOX/xy" >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "write --at exits 0 ($(cat "$SANDBOX/e"))" test "$status" -eq 0
check "write --at reports position, bytes and size" jq -e '.path == "/capfile" and .at == 2 and .bytes == 2 and .size == 5' "$SANDBOX/o" >/dev/null
check "write --at wrote in place" test "$(fs.bcachefs "$img" read /capfile)" = "heXYo"
fs.bcachefs "$img" truncate /capfile 3 >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "truncate exits 0 ($(cat "$SANDBOX/e"))" test "$status" -eq 0
check "truncate reports the new size" jq -e '.path == "/capfile" and .size == 3' "$SANDBOX/o" >/dev/null
check "truncate cut the file short" test "$(fs.bcachefs "$img" read /capfile)" = "heX"

fs.bcachefs "$img" setfattr user.cap v /capfile >/dev/null
fs.bcachefs "$img" xattr /capfile >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "xattr lists the attribute ($(cat "$SANDBOX/e"))" jq -e 'length == 1 and .[0].name == "user.cap" and .[0].size == 1' "$SANDBOX/o" >/dev/null
check "xattr lists size, tab and name with --text" test "$(fs.bcachefs "$img" xattr --text /capfile)" = "$(printf '1\tuser.cap')"
check "xattr reads the named value raw" test "$(fs.bcachefs "$img" xattr /capfile user.cap)" = v
fs.bcachefs "$img" xattr /capfile user.cap -o "$SANDBOX/value" >"$SANDBOX/o" 2>"$SANDBOX/e"
status=$?
check "xattr -o exits 0 ($(cat "$SANDBOX/e"))" test "$status" -eq 0
check "xattr -o wrote the raw value" test "$(cat "$SANDBOX/value")" = v

cp "$img" "$SANDBOX/before.img"
refused() {
    local code="$1" why="$2"
    shift 2
    fs.bcachefs "$img" "$@" >"$SANDBOX/o" 2>"$SANDBOX/e"
    status=$?
    check "$why exits $code" test "$status" -eq "$code"
    check "$why prints nothing on stdout" test ! -s "$SANDBOX/o"
    check "$why prints a shared JSON error" jq -e --argjson c "$code" '.code == $c and (.error | type) == "string"' "$SANDBOX/e" >/dev/null
    check "$why leaves the image byte-identical" cmp -s "$img" "$SANDBOX/before.img"
}
refused 4 "truncate of a missing path" truncate /missing 0
refused 4 "mkdir -p under a file" mkdir -p /capfile/x
refused 1 "write --at of a directory" write --at 0 /d <"$SANDBOX/xy"
refused 1 "xattr of a missing path" xattr /missing
finish
