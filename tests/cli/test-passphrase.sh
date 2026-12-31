#!/usr/bin/env bash
# Read the sealed filesystem through the installed CLI.
source "$(dirname "$0")/lib.sh"
need_fixture encrypted
need_image encrypted-passphrase
check "every sealed file matches the reference and missing and wrong passphrases fail" \
    python3 - "$FIXTURES" "$SANDBOX" <<'PY'
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

fixtures = Path(sys.argv[1])
image = fixtures / "encrypted-passphrase.img"
passphrase = (fixtures / "encrypted-passphrase.passphrase").read_bytes()
manifest = json.loads((fixtures / "encrypted.json").read_bytes())
files = [entry for entry in manifest["entries"] if entry["type"] == "file"]
assert files, "the reference manifest names no files"
# CreateProcess adds .exe only to a name without a dot; fs.bcachefs has one.
program = shutil.which("fs.bcachefs.exe") or "fs.bcachefs"
exported = Path(sys.argv[2]) / "exported"
subprocess.run(
    [program, "--passphrase-stdin", image, "export", "--recursive",
     "--preserve=links", "/", exported],
    input=passphrase,
    capture_output=True,
    check=True,
)
for entry in files:
    got = (exported / entry["path"].lstrip("/")).read_bytes()
    assert hashlib.sha256(got).hexdigest() == entry["sha256"], entry["path"]
for flags, secret, message in [
    ([], b"", b"passphrase is required"),
    (["--passphrase-stdin"], b"wrong\n", b"incorrect passphrase"),
]:
    result = subprocess.run(
        [program, *flags, image, "read", files[0]["path"]],
        input=secret,
        capture_output=True,
    )
    assert result.returncode != 0 and not result.stdout, result
    assert message in result.stderr, result.stderr
PY
finish
