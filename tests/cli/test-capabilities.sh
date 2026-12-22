#!/usr/bin/env bash
# fs.bcachefs mkdir --parents, truncate, write --at and xattr on a copy of
# the write-study base, read back through the read verbs (upstream #906).
source "$(dirname "$0")/lib.sh"
need_image write-study/base
img="$SANDBOX/cap.img"
cp "$FIXTURES/write-study/base.img" "$img"

fs.bcachefs "$img" mkdir --parents /cap/a/b >"$SANDBOX/o" 2>"$SANDBOX/e"
check "mkdir --parents makes a missing chain ($(cat "$SANDBOX/e"))" test $? -eq 0
check "mkdir --parents reports the chain" jq -e '.path == "/cap/a/b" and .created == ["/cap", "/cap/a", "/cap/a/b"]' "$SANDBOX/o" >/dev/null
check "the end of the chain is a directory" test "$(fs.bcachefs "$img" stat /cap/a/b | jq -r .type)" = dir
cp "$img" "$SANDBOX/before.img"
fs.bcachefs "$img" mkdir -p /cap/a >"$SANDBOX/o" 2>"$SANDBOX/e"
check "mkdir -p over an existing chain exits 0" test $? -eq 0
check "mkdir -p over an existing chain makes nothing" jq -e '.created == []' "$SANDBOX/o" >/dev/null
check "mkdir -p over an existing chain writes nothing" cmp -s "$img" "$SANDBOX/before.img"

cp "$FIXTURES/write-study/base.img" "$img"
printf 'hello' >"$SANDBOX/h"
fs.bcachefs "$img" put /capfile --from "$SANDBOX/h" >/dev/null
printf 'XY' >"$SANDBOX/xy"
fs.bcachefs "$img" write --at 2 /capfile <"$SANDBOX/xy" >"$SANDBOX/o" 2>"$SANDBOX/e"
check "write --at exits 0 ($(cat "$SANDBOX/e"))" test $? -eq 0
check "write --at reports position, bytes and size" jq -e '.path == "/capfile" and .at == 2 and .bytes == 2 and .size == 5' "$SANDBOX/o" >/dev/null
check "write --at wrote in place" test "$(fs.bcachefs "$img" read /capfile)" = "heXYo"
fs.bcachefs "$img" truncate /capfile 3 >"$SANDBOX/o" 2>"$SANDBOX/e"
check "truncate exits 0 ($(cat "$SANDBOX/e"))" test $? -eq 0
check "truncate reports the new size" jq -e '.path == "/capfile" and .size == 3' "$SANDBOX/o" >/dev/null
check "truncate cut the file short" test "$(fs.bcachefs "$img" read /capfile)" = "heX"

fs.bcachefs "$img" setfattr user.cap v /capfile >/dev/null
fs.bcachefs "$img" xattr /capfile >"$SANDBOX/o" 2>"$SANDBOX/e"
check "xattr lists the attribute ($(cat "$SANDBOX/e"))" jq -e 'length == 1 and .[0].name == "user.cap" and .[0].size == 1' "$SANDBOX/o" >/dev/null
check "xattr reads the named value raw" test "$(fs.bcachefs "$img" xattr /capfile user.cap)" = v

cp "$img" "$SANDBOX/before.img"
fs.bcachefs "$img" truncate /missing 0 >"$SANDBOX/o" 2>"$SANDBOX/e"
check "truncate of a missing path exits 4" test $? -eq 4
fs.bcachefs "$img" mkdir -p /capfile/x >"$SANDBOX/o" 2>"$SANDBOX/e"
check "mkdir -p under a file exits 4" test $? -eq 4
fs.bcachefs "$img" write --at 0 /d <"$SANDBOX/xy" >"$SANDBOX/o" 2>"$SANDBOX/e"
check "write --at of a directory exits 1" test $? -eq 1
fs.bcachefs "$img" xattr /missing >"$SANDBOX/o" 2>"$SANDBOX/e"
check "xattr of a missing path exits 1" test $? -eq 1
check "the refusals leave the image byte-identical" cmp -s "$img" "$SANDBOX/before.img"
finish
