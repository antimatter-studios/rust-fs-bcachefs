#!/usr/bin/env python3
"""Every test a cargo test log ran, by name, with its outcome.

    test-outcomes.py list LOG [OUT]      write `name<TAB>outcome`, sorted
    test-outcomes.py compare BASE NEW    list added, removed and changed tests

A count says how many tests passed, not which. Two runs with the same count
can still differ: one test lost and another gained, or a pass that became an
ignore. This list names every one, so two runs can be compared test by test.

A name is the test's target as cargo's `Running` line gives it, without the
build hash, then `::`, then libtest's test name:

    tests/kernel_readback.rs::reads_back             ok
    unittests src/lib.rs::tests::reads_a_leaf            ok
    Doc-tests crate::src/lib.rs - open (line 12)      ok

The target is part of the name because two test files may hold tests of the
same name. The outcome is libtest's word: `ok`, `FAILED` or `ignored`.

`list` fails, writing nothing, when the log does not account for itself: a
target whose `running N tests` disagrees with the outcomes found under it,
a test that has two outcomes, or a log with no tests at all. A list that
quietly missed a line would hide exactly the change it exists to show.

`compare` exits 0 only when both lists hold the same names with the same
outcomes, and prints each difference otherwise.
"""
import re
import sys

ANSI = re.compile(r"\x1b\[[0-9;]*m")
RUNNING = re.compile(r"^\s+Running (.+?)(?: \([^()]*\))?$")
DOCTESTS = re.compile(r"^\s+(Doc-tests \S+)$")
COUNT = re.compile(r"^running (\d+) tests?$")
# A caught panic's stderr note can be written before libtest's newline on
# another test's verdict line: `... oknote: run with ...` (merge-queue run
# 52441519360: "ran 192 tests but 191 outcomes were found"). Only a `note:`
# suffix is tolerated after the verdict; a line whose verdict is missing or
# has any other trailing text still fails the per-target count check.
NOTE = r"note: .*"
OUTCOME = re.compile(r"^test (.+) \.\.\. (ok|FAILED|ignored)(?:, .*)?(?:" + NOTE + r")?$")
# A test that prints without capture splits its line: `test NAME ... <its
# output>`, then its output, then the verdict alone on a later line. When the
# output itself starts on the next line, the first line ends at the dots:
# `test journal::tests::x ...` — without the space, and that is one test the
# count then misses (bcachefs run 49255070937: "ran 181 tests but 180 outcomes
# were found").
STARTED = re.compile(r"^test (.+?) \.\.\.(?: |$)")
VERDICT = re.compile(r"^(ok|FAILED|ignored)(?:, .*)?(?:" + NOTE + r")?$")
# Two tests can be split at once: each prints `test NAME ...` as it starts, and
# their bare verdicts come later in the order they finish. Every started test
# waits in a queue, and a bare verdict goes to the oldest. That order is a
# guess when the verdicts differ, so libtest's
# closing `failures:` list, which names each failed test, decides which of the
# split tests failed; a list that disagrees with the bare verdicts is refused.
FAILURES = "failures:"
FAILED_NAME = re.compile(r"^    (\S.*)$")


def settle(path, target, run, outcomes):
    """Give the run's split tests the outcomes its failures list names."""
    bare = [name for name in run["bare"] if outcomes[f"{target}::{name}"] in ("ok", "FAILED")]
    said_failed = sum(1 for name in bare if outcomes[f"{target}::{name}"] == "FAILED")
    named = [name for name in bare if name in run["failed"]]
    if said_failed == 0 and not named:
        return
    if len(named) != said_failed:
        raise SystemExit(
            f"test-outcomes: {path}: {target} gave {said_failed} bare FAILED verdicts "
            f"but its failures list names {len(named)} of its split tests")
    for name in bare:
        outcomes[f"{target}::{name}"] = "FAILED" if name in run["failed"] else "ok"


def parse(path):
    outcomes = {}
    target = None
    # A target may run several times: the consolidated suite runs one module
    # per cargo invocation, and each run prints its own `Running` and count.
    # Keep each run's count, outcomes, split tests and failures on their own.
    runs = []
    run = None
    pending = []
    in_failures = False
    with open(path, encoding="utf-8", errors="replace") as log:
        for raw in log:
            line = ANSI.sub("", raw.rstrip("\n"))
            if in_failures:
                m = FAILED_NAME.match(line)
                if m and run is not None:
                    run["failed"].add(m.group(1))
                    continue
                in_failures = False
            m = RUNNING.match(line) or DOCTESTS.match(line)
            if m:
                target = m.group(1)
                run = {"target": target, "want": None, "seen": 0, "bare": [], "failed": set()}
                runs.append(run)
                pending = []
                continue
            m = COUNT.match(line)
            if m and run is not None and run["want"] is None:
                run["want"] = int(m.group(1))
                continue
            if line == FAILURES:
                in_failures = True
                continue
            m = OUTCOME.match(line)
            if m:
                test, verdict = m.group(1), m.group(2)
                if test in pending:
                    pending.remove(test)
            elif pending and VERDICT.match(line):
                test, verdict = pending.pop(0), VERDICT.match(line).group(1)
                run["bare"].append(test)
            else:
                m = STARTED.match(line)
                if m:
                    pending.append(m.group(1))
                continue
            if target is None:
                raise SystemExit(f"test-outcomes: {path}: a test outcome before any target: {line}")
            name = f"{target}::{test}"
            if name in outcomes:
                raise SystemExit(f"test-outcomes: {path}: two outcomes for {name}")
            outcomes[name] = verdict
            run["seen"] += 1
    for run in runs:
        target, want, seen = run["target"], run["want"], run["seen"]
        if want is None:
            raise SystemExit(f"test-outcomes: {path}: {target} has no `running N tests` line")
        if seen != want:
            raise SystemExit(
                f"test-outcomes: {path}: {target} ran {want} tests but {seen} outcomes were found")
        settle(path, target, run, outcomes)
    if not outcomes:
        raise SystemExit(f"test-outcomes: {path}: no test outcomes found")
    return outcomes


def read_list(path):
    rows = {}
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            name, sep, outcome = line.rstrip("\n").rpartition("\t")
            if not sep or not name:
                raise SystemExit(f"test-outcomes: {path}:{n}: not `name<TAB>outcome`")
            rows[name] = outcome
    return rows


def main(argv):
    if len(argv) in (2, 3) and argv[0] == "list":
        outcomes = parse(argv[1])
        text = "".join(f"{name}\t{outcomes[name]}\n" for name in sorted(outcomes))
        if len(argv) == 3:
            with open(argv[2], "w", encoding="utf-8") as out:
                out.write(text)
        else:
            sys.stdout.write(text)
        return 0
    if len(argv) == 3 and argv[0] == "compare":
        base, new = read_list(argv[1]), read_list(argv[2])
        added = sorted(set(new) - set(base))
        removed = sorted(set(base) - set(new))
        changed = sorted(n for n in set(base) & set(new) if base[n] != new[n])
        for name in added:
            print(f"added\t{name}\t{new[name]}")
        for name in removed:
            print(f"removed\t{name}\t{base[name]}")
        for name in changed:
            print(f"changed\t{name}\t{base[name]} -> {new[name]}")
        print(f"test-outcomes: {len(base)} before, {len(new)} after: "
              f"{len(added)} added, {len(removed)} removed, {len(changed)} changed")
        return 1 if added or removed or changed else 0
    print(__doc__.split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
