#!/usr/bin/env bash
# every-test-tier-is-listed.sh -- every CI job that runs a libtest tier keeps
# that tier's per-test outcome list beside its log (#752, #707 CI-11).
#
# The floors count tests; `scripts/test-outcomes.py list` names them, so two
# runs can be compared test by test (`compare`). A job that runs a tier and
# keeps only its log leaves that comparison to whoever downloads the log
# later, and only while the log still parses. So for each job, in every
# workflow:
#
# - the tiers it runs are read from chores.yml, not restated here: a task's
#   libtest tiers are the `tier.sh --refuse-ignored <task> <tier>` lines in
#   its commands (cargo test is what has ignored tests to refuse). The shell
#   and API tiers (scripts, cli, semver) print no per-test lines to list.
# - a step after the tier runs `test-outcomes.py list` for each of those
#   tiers, written tmp/logs/<tier>-outcomes.tsv, in a step that runs after a
#   failing tier too (`!cancelled()` or `always()`), when the names of what
#   failed matter most;
# - an upload step of that job keeps tmp/logs/*-outcomes.tsv.
#
# Then the same checks are run against copies of ci.yml with one tier, the
# run-after-failure condition and the upload removed, and each must be
# refused: a guard that cannot fail is no guard.
#
#   bash tests/scripts/every-test-tier-is-listed.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fails=0
ok()   { echo "ok $*"; }
fail() { echo "not ok $*" >&2; fails=$(( fails + 1 )); }

command -v python3 >/dev/null 2>&1 || { echo "not ok python3 is required" >&2; exit 1; }
python3 -c 'import yaml' 2>/dev/null ||
    { echo "not ok the python3 yaml module is required (pip install pyyaml)" >&2; exit 1; }

work="$(mktemp -d "${TMPDIR:-/tmp}/every-test-tier-is-listed.XXXXXX")"
trap 'rm -rf "$work"' EXIT

cat > "$work/check.py" <<'PY'
"""check.py CHORES WORKFLOW...: name each job that runs a libtest tier and does
not keep that tier's outcome list. Exit 0 when none; 1 naming each."""
import re
import sys

import yaml

chores = yaml.safe_load(open(sys.argv[1]))
TIER = re.compile(r"tier\.sh\s+--refuse-ignored\s+(\S+)\s+(\S+)")

def commands(task):
    spec = (chores.get("tasks") or chores).get(task) or {}
    out = []
    for key in ("before", "cmds", "after"):
        for c in spec.get(key) or []:
            out.append(c if isinstance(c, str) else yaml.safe_dump(c))
    return out

def tiers(task):
    found = []
    for c in commands(task):
        for name, tier in TIER.findall(c):
            if name == task and tier not in found:
                found.append(tier)
    return found

def listed(script):
    """The tiers a step's script lists: `for tier in a b c` around a
    `test-outcomes.py list "tmp/logs/$tier.log"`, or a literal log path."""
    if "test-outcomes.py list" not in script:
        return set()
    names = set(re.findall(r"test-outcomes\.py list\s+\"?tmp/logs/([\w.-]+)\.log", script))
    for loop in re.findall(r"for\s+tier\s+in\s+([^;\n]+?)\s*;\s*do", script):
        names.update(loop.split())
    return names

bad = []
checked = 0
for path in sys.argv[2:]:
    wf = yaml.safe_load(open(path)) or {}
    for job_id, job in (wf.get("jobs") or {}).items():
        steps = (job or {}).get("steps") or []
        for i, step in enumerate(steps):
            run = step.get("run") or ""
            for task in re.findall(r"(?m)^\s*chore\s+([\w:-]+)\s*$", run):
                need = tiers(task)
                if not need:
                    continue
                checked += 1
                where = "%s: job %s, `chore %s`" % (path.split("/")[-1], job_id, task)
                later = steps[i + 1:]
                have = set()
                for s in later:
                    names = listed(s.get("run") or "")
                    if not names:
                        continue
                    cond = str(s.get("if", ""))
                    if "!cancelled()" not in cond.replace(" ", "") and "always()" not in cond:
                        bad.append("%s: the step listing %s does not run after a failing tier"
                                   % (where, " ".join(sorted(names))))
                    have |= names
                for tier in need:
                    if tier not in have:
                        bad.append("%s: tier %s has no outcome list (tmp/logs/%s-outcomes.tsv)"
                                   % (where, tier, tier))
                kept = any("tmp/logs/*-outcomes.tsv" in str((s.get("with") or {}).get("path", ""))
                           for s in later if "upload-artifact" in str(s.get("uses", "")))
                if not kept:
                    bad.append("%s: no upload step keeps tmp/logs/*-outcomes.tsv" % where)

for b in bad:
    print(b)
if checked == 0:
    print("no job runs a libtest tier: chores.yml or the workflows were not read")
    sys.exit(1)
print("checked %d tier runs" % checked)
sys.exit(1 if bad else 0)
PY

CHORES="$REPO/chores.yml"
WORKFLOWS=("$REPO"/.github/workflows/*.yml)

# The real tree.
if out="$(python3 -I "$work/check.py" "$CHORES" "${WORKFLOWS[@]}" 2>&1)"; then
    ok "every job that runs a libtest tier keeps its outcome list (${out##*$'\n'})"
else
    fail "a job runs a libtest tier without keeping its outcome list:"
    printf '%s\n' "$out" | sed 's/^/    /' >&2
fi

# The controls: each mutation of ci.yml must be refused.
mutate() { # NAME PYTHON-EXPR-OVER-TEXT
    python3 -I - "$REPO/.github/workflows/ci.yml" "$work/$1.yml" "$2" <<'PY'
import sys
text = open(sys.argv[1]).read()
new = eval(sys.argv[3], {"text": text})
if new == text:
    sys.exit("the mutation changed nothing")
open(sys.argv[2], "w").write(new)
PY
}
control() { # NAME EXPECTED-SUBSTRING PYTHON-EXPR
    if ! mutate "$1" "$3"; then
        fail "control $1: could not be built from ci.yml"
        return
    fi
    if out="$(python3 -I "$work/check.py" "$CHORES" "$work/$1.yml" 2>&1)"; then
        fail "control $1: accepted"
    elif printf '%s\n' "$out" | grep -q -- "$2"; then
        ok "control $1: refused"
    else
        fail "control $1: refused for another reason: $out"
    fi
}
control drop-unit-cli-bin "tier unit-cli-bin has no outcome list" \
    'text.replace("for tier in unit unit-cli-export unit-cli-bin unit-key-type-parser;", "for tier in unit unit-cli-export unit-key-type-parser;", 1)'
control drop-oracle "tier oracle has no outcome list" \
    'text.replace("for tier in oracle;", "for tier in;", 1)'
control list-only-on-success "does not run after a failing tier" \
    'text.replace("      - name: List every test'"'"'s outcome\n        if: ${{ !cancelled() }}\n", "      - name: List every test'"'"'s outcome\n", 1)'
control upload-logs-only "no upload step keeps tmp/logs/\\*-outcomes.tsv" \
    'text.replace("            tmp/logs/*.log\n            tmp/logs/*-outcomes.tsv\n", "            tmp/logs/*.log\n", 1)'

[ "$fails" -eq 0 ] && echo "every-test-tier-is-listed: all checks passed"
exit $(( fails > 0 ))
