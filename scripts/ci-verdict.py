#!/usr/bin/env python3
"""Judge mode-specific CI results independently of static ci-gate exemptions."""

import json
import os
import sys

QUICK = {"changes", "unit", "lint", "semver"}
FULL = {
    "fixtures",
    "oracle",
    "test-arm64",
    "guest-smoke",
    "cli",
    "coverage",
}
FOCUSED = {"guest-write-study", "crc128-native"}
BASE = QUICK | FULL | FOCUSED

# Every job but the reusable-workflow caller has a `<job>-gate` job that picks
# its runner. A gate runs exactly when its job does, so it is judged the same
# way; `ci-ok-gate` picks ci-ok's runner and runs every time.
GATED = BASE - {"crc128-native"}


def with_gates(names):
    gates = {f"{name}-gate" for name in names if name in GATED}
    return set(names) | gates | {"ci-ok-gate"}


ALL = with_gates(BASE)


def verdict(needs, event, reproducer, code, title="", draft="", labelled=""):
    if set(needs) != ALL:
        return ["dependency set differs from the declared CI contract"]
    if event == "pull_request" and draft == "true" and labelled != "true":
        return [
            "the pipeline did not run (a draft without the run-pipeline:true label); "
            "add the label to run it, or mark the pull request ready for review"
        ]
    if event == "pull_request" and draft not in {"", "false", "true"}:
        return ["the pull request's draft flag must be true or false"]
    if event == "workflow_dispatch" and reproducer != "full":
        selected = {
            "write-study-lifecycle": "guest-write-study",
            "crc128-native": "crc128-native",
        }.get(reproducer)
        if selected is None or code != "":
            return ["invalid isolated evidence selection or unexpected change output"]
        required = with_gates({selected})
    else:
        if code not in {"true", "false"}:
            return ["change classification must explicitly be true or false"]
        if event == "workflow_dispatch" and code != "true":
            return ["full dispatch must run every full tier"]
        if event == "pull_request" and title.lower().startswith("red:") and code != "true":
            return ["a red: pull request must run every full tier"]
        required = with_gates(QUICK | (FULL if code == "true" else set()))
    errors = []
    for name in sorted(ALL):
        expected = "success" if name in required else "skipped"
        actual = needs[name].get("result")
        if actual != expected:
            errors.append(f"{name}: {actual!r}, required {expected}")
    return errors


def check_contract():
    # Independent expected-result tables: every altered result must fail,
    # including skips of quick jobs on documentation-only changes.
    cases = [
        ("pull_request", "", "false", QUICK),
        ("pull_request", "", "true", QUICK | FULL),
        ("merge_group", "", "true", QUICK | FULL),
        ("workflow_call", "", "true", QUICK | FULL),
        ("push", "", "true", QUICK | FULL),
        ("workflow_dispatch", "full", "true", QUICK | FULL),
        ("workflow_dispatch", "write-study-lifecycle", "", {"guest-write-study"}),
        ("workflow_dispatch", "crc128-native", "", {"crc128-native"}),
    ]
    checked = 0
    for event, reproducer, code, required in cases:
        required = with_gates(required)
        needs = {
            name: {"result": "success" if name in required else "skipped"}
            for name in ALL
        }
        if verdict(needs, event, reproducer, code):
            raise AssertionError((event, reproducer, "valid path refused"))
        for name in ALL:
            for result in ("success", "failure", "cancelled", "skipped", "", "unknown"):
                if result == needs[name]["result"]:
                    continue
                changed = {**needs, name: {"result": result}}
                if not verdict(changed, event, reproducer, code):
                    raise AssertionError(
                        (event, reproducer, name, result, "false green")
                    )
                checked += 1
            missing = {key: value for key, value in needs.items() if key != name}
            if not verdict(missing, event, reproducer, code):
                raise AssertionError((name, "missing dependency accepted"))
        if not verdict(
            {**needs, "unjudged": {"result": "failure"}}, event, reproducer, code
        ):
            raise AssertionError("unjudged dependency accepted")
    for event, reproducer, code in [
        ("pull_request", "", ""),
        ("pull_request", "", "unknown"),
        ("workflow_dispatch", "full", "false"),
        ("workflow_dispatch", "unknown", ""),
        ("workflow_dispatch", "crc128-native", "true"),
    ]:
        if not verdict(needs, event, reproducer, code):
            raise AssertionError((event, reproducer, code, "invalid mode accepted"))
    skipped = {name: {"result": "skipped"} for name in ALL}
    if not verdict(skipped, "pull_request", "", "", draft="true"):
        raise AssertionError("a draft pull request was accepted")
    full = {
        name: {"result": "success" if name in with_gates(QUICK | FULL) else "skipped"}
        for name in ALL
    }
    for labelled in ("", "false", "unknown"):
        if not verdict(
            full, "pull_request", "", "true", draft="true", labelled=labelled
        ):
            raise AssertionError((labelled, "an unlabelled draft was accepted"))
    if verdict(full, "pull_request", "", "true", draft="true", labelled="true"):
        raise AssertionError("a labelled draft whose jobs passed was refused")
    for code in ("", "true"):
        if not verdict(
            skipped, "pull_request", "", code, draft="true", labelled="true"
        ):
            raise AssertionError((code, "a labelled draft that ran nothing was accepted"))
    if not verdict({name: {"result": "success" if name in with_gates(QUICK | FULL) else "skipped"} for name in ALL}, "pull_request", "", "true", draft="unknown"):
        raise AssertionError("an unknown draft flag was accepted")
    if verdict({name: {"result": "success" if name in with_gates(QUICK | FULL) else "skipped"} for name in ALL}, "pull_request", "", "true", draft="false"):
        raise AssertionError("a ready pull request was refused")
    print(f"ci-verdict: 8 valid paths and {checked} altered-result controls passed")


def main():
    if sys.argv[1:] == ["--check-contract"]:
        check_contract()
        return 0
    if sys.argv[1:]:
        raise ValueError("usage: ci-verdict.py [--check-contract]")
    needs = json.loads(os.environ["NEEDS"])
    for name, body in sorted(needs.items()):
        print(f"{name}: {body.get('result')}")
    errors = verdict(
        needs,
        os.environ["EVENT"],
        os.environ["REPRODUCER"],
        os.environ["CODE"],
        os.environ["TITLE"],
        os.environ.get("DRAFT", ""),
        os.environ.get("LABELLED", ""),
    )
    for error in errors:
        print(f"::error::{error}")
    if not errors:
        print(
            "all applicable CI jobs succeeded; only explicitly inactive jobs were skipped"
        )
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
