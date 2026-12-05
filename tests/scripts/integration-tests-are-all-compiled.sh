#!/usr/bin/env bash
# Every integration test file is compiled into some test binary (#763).
#
# Cargo.toml sets `autotests = false`, so Cargo no longer builds each
# tests/*.rs as its own binary. A file runs only if a [[test]] target names it,
# or a file reached from one declares it as a module (`mod x;` in
# tests/main.rs, `#[path = "x.rs"] mod x;` in tests/fixture_oracles.rs, `pub
# mod x;` in tests/common/mod.rs). A new tests/*.rs that nobody declares would
# compile nowhere and its tests would silently never run. This walks the module
# tree from every [[test]] path and fails naming each .rs file under tests/ that
# it does not reach, then proves it would catch one by planting a stray file in
# a copy.
#
#   bash tests/scripts/integration-tests-are-all-compiled.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

fail() { echo "FAIL  $*" >&2; exit 1; }
command -v python3 >/dev/null 2>&1 || fail "python3 is required"

check() {
    python3 -I - "$1" <<'PY'
import os, re, sys, tomllib

root = sys.argv[1]
with open(os.path.join(root, "Cargo.toml"), "rb") as f:
    manifest = tomllib.load(f)
if manifest.get("package", {}).get("autotests", True) is not False:
    sys.exit(0)  # Cargo discovers every tests/*.rs itself.

decl = re.compile(r'^\s*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;', re.M)
reached, todo = set(), [os.path.normpath(t["path"]) for t in manifest.get("test", []) if "path" in t]
while todo:
    path = todo.pop()
    if path in reached or not os.path.isfile(os.path.join(root, path)):
        continue
    reached.add(path)
    with open(os.path.join(root, path)) as f:
        src = re.sub(r"//[^\n]*", "", f.read())
    # Join a #[path] attribute and any #[cfg] lines with the mod they precede.
    src = re.sub(r'(#\[path\s*=\s*"[^"]+"\])(?:\s*#\[[^\]]*\])*\s*', r"\1 ", src)
    src = re.sub(r"#\[cfg[^\]]*\]\s*", "", src)
    base = os.path.dirname(path)
    name = os.path.basename(path)
    # A non-mod.rs file's child modules live in a directory named after it,
    # except for crate roots (the [[test]] files), whose children sit beside them.
    is_root = path in {os.path.normpath(t["path"]) for t in manifest.get("test", [])}
    child_dir = base if name == "mod.rs" or is_root else os.path.join(base, name[:-3])
    for attr, mod in decl.findall(src):
        if attr:
            todo.append(os.path.normpath(os.path.join(base, attr)))
        else:
            for cand in (os.path.join(child_dir, mod + ".rs"), os.path.join(child_dir, mod, "mod.rs")):
                if os.path.isfile(os.path.join(root, cand)):
                    todo.append(os.path.normpath(cand))
                    break

missing = []
for d, _, files in os.walk(os.path.join(root, "tests")):
    for f in files:
        rel = os.path.relpath(os.path.join(d, f), root)
        if f.endswith(".rs") and rel not in reached:
            missing.append(rel)
for rel in sorted(missing):
    print(f"FAIL  {rel} is compiled into no test binary, so its tests never run.\n"
          f"      Cargo.toml sets autotests = false. Add `mod {os.path.basename(rel)[:-3]};` to tests/main.rs\n"
          f"      (or `#[path = \"{os.path.basename(rel)}\"] mod ...;` to tests/fixture_oracles.rs), or give it\n"
          f"      its own [[test]] in Cargo.toml if it needs its own process.", file=sys.stderr)
sys.exit(1 if missing else 0)
PY
}

check "$REPO" || fail "integration test files above are not compiled"

# The check must catch a file nobody declares.
scratch="$(mktemp -d)" || fail "mktemp -d failed"
trap 'rm -rf "$scratch"' EXIT
cp "$REPO/Cargo.toml" "$scratch/" && cp -R "$REPO/tests" "$scratch/" || fail "cannot copy tests/ to $scratch"
echo '#[test] fn stray() {}' > "$scratch/tests/zz_unlisted_stray.rs"
out="$(check "$scratch" 2>&1)" && fail "a planted tests/zz_unlisted_stray.rs was not reported"
case "$out" in *"tests/zz_unlisted_stray.rs is compiled into no test binary"*) ;;
    *) fail "the planted file was refused without naming it: $out" ;; esac

echo "PASS  every tests/**/*.rs is compiled into a test binary, and an unlisted one is caught"
