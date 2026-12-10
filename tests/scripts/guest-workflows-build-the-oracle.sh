#!/usr/bin/env bash
# A workflow that starts a guest builds the reference tools first (#607).
#
# `scripts/vm-setup.sh` needs `.oracle/bcachefs-<pin>.tar` and never
# compiles it: `scripts/oracle/build.sh` does, on the host, and
# `scripts/guest-smoke.sh` is the script that runs it before its own boot.
# A workflow that starts a guest without one of those two stops in setup
# with "vm-setup: /repo/.oracle/bcachefs-1.39.7.tar is not there" -- run
# 48440661776 did exactly that in key-fields-focused.yml.
#
# The command that starts the guest is read from the workflow, and the
# oracle build must be a step before it in the same job: a build in another
# job is another runner's disk.
#
#   bash tests/scripts/guest-workflows-build-the-oracle.sh
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
cd "$REPO"

fails=0
ok() { echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }

command -v python3 >/dev/null || {
    fail "python3 is missing: this test reads the workflows with it"
    exit 1
}

out="$(python3 - <<'PY'
import glob, pathlib, sys, yaml

# A step that runs the guest, or the suite inside it.
guest = ('guest-test', 'vm.sh run', 'vm.sh exec', 'stage-siblings.sh')
# A step that makes the tar vm-setup.sh installs.
built = ('scripts/oracle/build.sh', 'scripts/guest-smoke.sh')

problems = []
for path in sorted(glob.glob('.github/workflows/*.yml')):
    doc = yaml.safe_load(pathlib.Path(path).read_text())
    if not isinstance(doc, dict):
        problems.append(f'{path}: not a YAML mapping')
        continue
    for name, job in (doc.get('jobs') or {}).items():
        steps = job.get('steps') or []
        runs = [str(step.get('run', '')) for step in steps]
        first_guest = next((i for i, run in enumerate(runs)
                            if any(word in run for word in guest)), None)
        if first_guest is None:
            continue
        if any(word in runs[i] for i in range(first_guest) for word in built):
            continue
        problems.append(
            f'{path} job {name}: a guest starts without scripts/oracle/build.sh')
print('\n'.join(problems))
sys.exit(0)
PY
)"

if [ -n "$out" ]; then
    while IFS= read -r line; do
        fail "$line"
    done <<<"$out"
fi

if [ "$fails" -gt 0 ]; then
    echo "guest-workflows-build-the-oracle: $fails check(s) failed" >&2
    exit 1
fi
echo "PASS  every workflow that starts a guest builds the reference tools first"
echo "guest-workflows-build-the-oracle: all checks passed"
