#!/usr/bin/env bash
# Disk images belong on disk. A test reads an image a region at a time, patches
# a sparse copy in place (common::ImageFile), and compares and hashes through
# the bounded helpers in tests/common/mod.rs. It never holds a whole image, or a
# copy of one, in memory: libtest multiplies that by every test running at once,
# and a runner pod was killed at its 4 GiB cap for it.
#
# Three things are refused in the tests, the examples, the fuzz sources and
# src's own *_tests.rs:
#   - fs::read of an image;
#   - an in-memory device: a type implementing BlockRead or BlockDevice over
#     bytes it holds (a Vec, a slice, a map of blocks);
#   - a whole-image Vec volume: an Arc<Vec<u8>> image, or the salvage
#     conformance kit's Vec form (`impl Driver for`), whose images are Vecs.
# What remains on the lists below holds no image, and says why.
#
#   bash tests/scripts/no-whole-image-reads.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$REPO" <<'PY'
from collections import Counter, defaultdict
from pathlib import Path
import re
import sys

repo = Path(sys.argv[1])

# fs::read calls whose argument looks like an image but whose file is not one.
# Counts make new copies of an existing read fail too.
allowed_reads = {
    "tests/fuzz_decoders.rs": {
        "&path": (1, "each bounded corpus input is passed to the decoder as complete bytes"),
    },
    "tests/oracle_conformance.rs": {
        'fixture("kernel-reuse.img")': (1, "the conformance kit's Vec form until rust-fs-core 0.5.2's run_sources"),
    },
    "tests/oracle_fuzz_whole_image.rs": {
        "&path": (1, "a committed reproducer is nine bytes: a fixture number and a seed"),
    },
    "tests/scratch_dir.rs": {
        'first.join("first.img")': (1, "the owned test file contains five bytes"),
        "&image": (1, "the owned test file contains a short literal"),
    },
}

# Devices that hold bytes in memory and are no image.
allowed_devices = {
    ("fuzz/shared/whole_image.rs", "Overlay"):
        "holds only the pages a case writes; its base is the fixture file",
    ("src/check/never_started_tests.rs", "Ranges"):
        "holds a superblock's few KiB, or a packed fixture's nonzero runs capped at 1 MiB",
    ("src/check/backpointer_generation_tests.rs", "Packed"):
        "holds a packed fixture's nonzero blocks, capped at 1 MiB",
    ("tests/oracle_conformance.rs", "Mem"):
        "the conformance kit's Vec form needs it until rust-fs-core 0.5.2's run_sources",
}

# Whole-image Vec volumes, by file and pattern.
allowed_volumes = {
    ("tests/oracle_conformance.rs", "impl Driver for"):
        "the conformance kit's Vec form until rust-fs-core 0.5.2's run_sources",
}

image_terms = re.compile(r"\b(?:fixture|img|image|disk|source|formatted|unedited|path)\b|\.img\b")
device_impl = re.compile(r"\bimpl\b(?:\s*<[^>]*>)?\s+(?:[\w:]+::)?Block(?:Read|Device)\s+for\s+(\w+)")
holds_bytes = re.compile(r"Vec<u8>|\[u8\]|\bBTreeMap\s*<|\bHashMap\s*<")
volume_patterns = {
    "Arc<Vec<u8>>": re.compile(r"Arc\s*<\s*Vec\s*<\s*u8\s*>\s*>"),
    "impl Driver for": re.compile(r"\bimpl\b(?:\s*<[^>]*>)?\s+(?:[\w:]+::)?Driver\s+for\b"),
}


def closing(source, start, opening, closer):
    depth = 0
    for i in range(start, len(source)):
        if source[i] == opening:
            depth += 1
        elif source[i] == closer:
            depth -= 1
            if depth == 0:
                return i + 1
    raise ValueError(f"unclosed {opening}")


def reads(source):
    found = []
    for match in re.finditer(r"(?:std::)?fs::read\s*\(", source):
        start = match.end() - 1
        expression = re.sub(r"\s+", " ", source[start + 1 : closing(source, start, "(", ")") - 1]).strip()
        if image_terms.search(expression):
            found.append(expression)
    return found


def struct_body(source, name):
    match = re.search(rf"\bstruct\s+{name}\b", source)
    if not match:
        return None
    rest = match.end()
    while rest < len(source) and source[rest] not in "({;":
        rest += 1
    if rest == len(source) or source[rest] == ";":
        return ""
    return source[rest : closing(source, rest, source[rest], ")" if source[rest] == "(" else "}")]


def memory_devices(source):
    found = []
    for name in sorted(set(device_impl.findall(source))):
        body = struct_body(source, name)
        if body is not None and holds_bytes.search(body):
            found.append(name)
    return found


def volumes(source):
    return [name for name, pattern in volume_patterns.items() if pattern.search(source)]


def scanned():
    for top in ["tests", "examples", "fuzz/src", "fuzz/shared", "fuzz/fuzz_targets"]:
        yield from sorted((repo / top).rglob("*.rs"))
    yield from sorted((repo / "src").rglob("*_tests.rs"))


failures = []
observed = defaultdict(Counter)
for path in scanned():
    rel = path.relative_to(repo).as_posix()
    source = path.read_text()
    for expression in reads(source):
        observed[rel][expression] += 1
        limit, reason = allowed_reads.get(rel, {}).get(expression, (0, "no reason recorded"))
        if observed[rel][expression] > limit:
            failures.append(f"{rel}: fs::read({expression}) reads an image whole; read a region, or patch a sparse copy")
    for name in memory_devices(source):
        if (rel, name) not in allowed_devices:
            failures.append(f"{rel}: {name} is a device over bytes in memory; open the image file instead")
    for name in volumes(source):
        if (rel, name) not in allowed_volumes:
            failures.append(f"{rel}: {name} holds a whole image in memory; use a file-backed source")

if failures:
    print("FAIL  disk images belong on disk:", file=sys.stderr)
    print("\n".join(failures), file=sys.stderr)
    raise SystemExit(1)

# Prove each detector catches what it is for rather than passing vacuously.
if reads("let before = std::fs::read(&image).unwrap();") != ["&image"]:
    raise SystemExit("FAIL  the guard did not detect its whole-image read probe")
probe_device = """
struct Image(Vec<u8>);
impl fs_core::BlockRead for Image { }
struct Blocks { map: std::collections::BTreeMap<u64, Vec<u8>> }
impl BlockDevice for Blocks { }
struct Wrapped { inner: FileDevice, reads: Mutex<Vec<u64>> }
impl BlockRead for Wrapped { }
"""
if memory_devices(probe_device) != ["Blocks", "Image"]:
    raise SystemExit("FAIL  the guard did not detect its in-memory device probes")
probe_volume = "let base: Arc<Vec<u8>> = Arc::new(bytes);\nimpl Driver for Mine {}"
if volumes(probe_volume) != ["Arc<Vec<u8>>", "impl Driver for"]:
    raise SystemExit("FAIL  the guard did not detect its whole-image volume probes")
for (rel, name), reason in {**allowed_devices, **allowed_volumes}.items():
    source = (repo / rel).read_text() if (repo / rel).exists() else ""
    if name not in memory_devices(source) + volumes(source):
        raise SystemExit(f"FAIL  {rel}: {name} is allowed but no longer there; remove it from the list")
print("no-whole-image-reads: all checks passed")
PY
