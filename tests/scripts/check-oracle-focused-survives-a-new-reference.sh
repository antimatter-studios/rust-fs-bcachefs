#!/usr/bin/env bash
# A focused dispatch runs its named test after upstream publishes a new
# reference version (#918).
#
# The key of the kept fixtures holds the newest reference version (#874), so a
# new one leaves every tree without a kept build until a landing keeps one.
# This runs the steps of check-oracle-focused.yml in order, with the real
# scripts/kept-fixtures.sh, fixture-key.sh and oracle/ scripts. Only what
# leaves the machine is a stub: gh, upstream's index (curl), docker, chore and
# the harness guest.
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
name="$(basename "$0" .sh)"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
fails=0
ok() { echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; fails=$((fails + 1)); }
sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

unset REFERENCE_VERSION LINUX_HARNESS_SHA FLTH_ORACLE_DIR FRESH
GIT_DIR="$(git -C "$REPO" rev-parse --absolute-git-dir)"
export GIT_DIR
OLD=1.40.2+git20261201.aaaaaaa
NEW=1.40.2+git20261222.bbbbbbb
TEST=a_named_check_oracle_test

# --- the stubs ---------------------------------------------------------------
mkdir -p "$sandbox/bin"
# Upstream's index. With UPSTREAM_MOVES it publishes again after every reading.
cat >"$sandbox/bin/curl" <<'STUB'
#!/usr/bin/env bash
case "$*" in
    *snapshot*)
        version="$UPSTREAM"
        if [ "${UPSTREAM_MOVES:-}" = 1 ]; then
            echo x >>"$CASE/readings"
            version="$UPSTREAM.$(grep -c x "$CASE/readings")"
        fi ;;
    *release*) version=1.40.2 ;;
    *) echo "unexpected curl: $*" >&2; exit 2 ;;
esac
printf 'Package: bcachefs-tools\nVersion: %s\n' "$version"
STUB
# One kept release, KEPT_TAG. GH_DOWN is an API that does not answer.
cat >"$sandbox/bin/gh" <<'STUB'
#!/usr/bin/env bash
[ "${GH_DOWN:-}" != 1 ] || { echo 'HTTP 502' >&2; exit 1; }
case "$1 $2" in
    "api repos/owner/repo/releases/tags/$KEPT_TAG") echo "sha256:$KEPT_DIGEST" ;;
    'api repos/owner/repo/releases/tags/'*) echo 'HTTP 404' >&2; exit 1 ;;
    'release download')
        while [ "$1" != --dir ]; do shift; done
        cp "$KEPT_TARBALL" "$2/fixtures.tar.gz" ;;
    *) echo "unexpected gh: $*" >&2; exit 2 ;;
esac
STUB
cat >"$sandbox/bin/docker" <<'STUB'
#!/usr/bin/env bash
case "$*" in *systemd-ask-password*) exit 1 ;; esac
[ "$1" != export ] || echo rootfs
STUB
# `chore fixtures` builds the reference tools, then the images with them.
cat >"$sandbox/bin/chore" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
    siblings) ;;
    fixtures)
        bash scripts/oracle/build.sh
        mkdir -p .vm-share/fixtures
        for image in default aged; do
            echo "$image made by $(cat .oracle/reference-version)" >".vm-share/fixtures/$image.img"
        done
        echo built >"$CASE/built" ;;
    *) echo "unexpected chore: $*" >&2; exit 2 ;;
esac
STUB
chmod +x "$sandbox"/bin/*

# The job's `run` steps, in order. Expressions it uses are resolved here, and
# one this does not know fails, so a new kind of step cannot pass unread.
cat >"$sandbox/job.py" <<'PY'
import os, re, subprocess, sys
import yaml

case, test = os.environ["CASE"], sys.argv[2]
with open(sys.argv[1], encoding="utf-8") as file:
    steps = yaml.safe_load(file)["jobs"]["check-oracle-focused"]["steps"]
env = dict(os.environ, RUNNER_TEMP=case + "/temp", RUNNER_OS="Linux",
           RUNNER_ENVIRONMENT="github-hosted", CHECK_ORACLE_TEST=test,
           GITHUB_REPOSITORY="owner/repo", GITHUB_RUN_ID="1",
           FULL_GUEST_SUITE="false")
outputs = {}

def value(expr):
    expr = expr.strip()
    if expr == "github.token":
        return "token"
    if expr == "runner.temp":
        return env["RUNNER_TEMP"]
    if expr.startswith("env."):
        return env.get(expr[4:], "")
    found = re.fullmatch(r"steps\.([\w-]+)\.outputs\.([\w-]+)", expr)
    if not found:
        sys.exit(f"job: an expression this guard does not know: {expr}")
    return outputs.get(found[1], {}).get(found[2], "")

def resolve(text):
    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: value(m[1]), str(text))

def wanted(condition):
    condition = str(condition).strip()
    if condition.startswith("${{") and condition.endswith("}}"):
        condition = condition[3:-2].strip()
    for prefix in ("always() && ", "!cancelled() && "):
        if condition.startswith(prefix):
            condition = condition[len(prefix):].strip()
    if condition == "runner.environment == 'self-hosted'":
        return False
    found = re.fullmatch(r"((?:steps|env)\.\S+) (==|!=) '([^']*)'", condition)
    if not found:
        sys.exit(f"job: a condition this guard does not know: {condition}")
    return (value(found[1]) == found[3]) == (found[2] == "==")

def pairs(path):
    with open(path, encoding="utf-8") as file:
        return dict(line.rstrip("\n").split("=", 1) for line in file if "=" in line)

for number, step in enumerate(steps):
    if "run" not in step or ("if" in step and not wanted(step["if"])):
        continue
    print(f"--- {step.get('name')}", flush=True)
    out, exported = f"{case}/out{number}", f"{case}/env{number}"
    open(out, "w").close()
    open(exported, "w").close()
    here = dict(env, GITHUB_OUTPUT=out, GITHUB_ENV=exported)
    here.update({k: resolve(v) for k, v in (step.get("env") or {}).items()})
    status = subprocess.run(["bash", "-e", "-c", resolve(step["run"])], env=here).returncode
    if status:
        sys.exit(f"job: step '{step.get('name')}' failed with status {status}")
    env.update(pairs(exported))
    outputs[step.get("id", "")] = pairs(out)
PY

# run_job CASE [VAR=VALUE...]: the job on an unchanged tree; CASE/log is its log.
run_job() {
    CASE="$sandbox/$1"
    local work="$CASE/rust-fs-bcachefs" harness="$CASE/fs-linux-test-harness/scripts"
    shift
    mkdir -p "$work/.github" "$CASE/temp" "$harness" "$CASE/rust-fs-core/scripts"
    cp -R "$REPO/scripts" "$work/scripts"
    cp -R "$REPO/.github/workflows" "$work/.github/workflows"
    cp "$REPO/chores.yml" "$work/chores.yml"
    printf '#!/usr/bin/env bash\n' >"$harness/ci-setup-linux.sh"
    # The guest: it unpacks the tools the host recorded, and runs one test.
    cat >"$harness/vm.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
    share) echo "$PWD/.vm-share" ;;
    guest-test)
        cat .vm-share/fixtures/default.img .vm-share/fixtures/aged.img >"$CASE/images"
        cp .oracle/reference-version "$CASE/tools"
        [ -f ".oracle/bcachefs-$(cat .oracle/reference-version).tar" ]
        echo "$2 $3" >"$CASE/tested" ;;
    *) echo "unexpected vm.sh: $*" >&2; exit 2 ;;
esac
STUB
    # shellcheck disable=SC2016
    printf '#!/usr/bin/env bash\nwhile [ "$1" != -- ]; do shift; done\nshift\nexec "$@"\n' \
        >"$CASE/rust-fs-core/scripts/stage-siblings.sh"
    chmod +x "$harness"/*.sh
    (
        cd "$work" || exit 1
        env CASE="$CASE" PATH="$sandbox/bin:$PATH" GIT_WORK_TREE="$work" KEPT_FIXTURES_TRIES=1 \
            KEPT_TAG="$KEPT_TAG" KEPT_DIGEST="$KEPT_DIGEST" KEPT_TARBALL="$KEPT_TARBALL" "$@" \
            python3 -I "$sandbox/job.py" .github/workflows/check-oracle-focused.yml "$TEST"
    ) >"$CASE/log" 2>&1
}

logged() { grep -Fq -- "$1" "$CASE/log"; }
show() { sed 's/^/      /' "$CASE/log" >&2; }

# The one kept build: this tree's, made with the OLD reference.
mkdir -p "$sandbox/kept/fixtures"
for image in default aged; do echo "$image made by $OLD" >"$sandbox/kept/fixtures/$image.img"; done
KEPT_TARBALL="$sandbox/kept.tar.gz"
tar -czf "$KEPT_TARBALL" -C "$sandbox/kept" fixtures
KEPT_DIGEST="$(sha "$KEPT_TARBALL")"
key="$(REFERENCE_VERSION="$OLD" bash "$REPO/scripts/fixture-key.sh")" || fail "the kept build has no key"
KEPT_TAG="fixtures-${key:0:16}"

# --- the cases ---------------------------------------------------------------
if run_job kept UPSTREAM="$OLD" && [ "$(cat "$CASE/tested")" = "check-oracle-focused $TEST" ]; then
    ok "a kept build answers the tree, and the named test ran"
else
    fail "the named test did not run over the kept build"; show
fi
[ ! -e "$CASE/built" ] || fail "fixtures were built although a kept build answers the tree"
if logged "$KEPT_TAG" && logged "$KEPT_DIGEST" && logged "$OLD"; then
    ok "the log names the kept build, its digest and the reference"
else
    fail "the log does not name the kept build, its digest and the reference"
fi

for upstream in new moving; do
    moves=0
    [ "$upstream" = new ] || moves=1
    if run_job "$upstream" UPSTREAM="$NEW" UPSTREAM_MOVES="$moves" &&
        [ "$(cat "$CASE/tested")" = "check-oracle-focused $TEST" ]; then
        ok "$upstream reference: the named test ran"
    else
        fail "$upstream reference: a new version upstream stopped the dispatch before its test"; show
        continue
    fi
    tools="$(cat "$CASE/tools")"
    [[ "$tools" == "$NEW"* ]] || fail "$upstream reference: the guest ran $tools, not the newest"
    if [ "$(cat "$CASE/images")" = "default made by $tools"$'\n'"aged made by $tools" ]; then
        ok "$upstream reference: one version made the fixtures and judged them"
    else
        fail "$upstream reference: the fixtures and the guest's tools differ: $(tr '\n' ' ' <"$CASE/images")/ $tools"
    fi
    if logged "$tools" && logged "$(sha "$CASE/rust-fs-bcachefs/.vm-share/fixtures/default.img")" &&
        logged "$(sha "$CASE/rust-fs-bcachefs/.vm-share/fixtures/aged.img")"; then
        ok "$upstream reference: the log records the reference and each image's digest"
    else
        fail "$upstream reference: the log does not record the reference and each image's digest"
    fi
done

# What must still stop the run, with nothing built in its place.
refused() {
    local case_name="$1" why="$2"
    shift 2
    if run_job "$case_name" UPSTREAM="$OLD" "$@"; then
        fail "$case_name: the run went on"
    elif [ -e "$CASE/tested" ] || [ -e "$CASE/built" ]; then
        fail "$case_name: the run stopped only after a test or a build"
    elif logged "$why"; then
        ok "$case_name stops the run"
    else
        fail "$case_name: the log does not say '$why'"; show
    fi
}
refused wrong-digest 'not sha256:incorrect' KEPT_DIGEST=incorrect
refused unreadable-release \
    "kept-fixtures: gh api repos/owner/repo/releases/tags/$KEPT_TAG failed with status 1 after 1 attempts" \
    GH_DOWN=1

[ "$fails" = 0 ] || exit 1
echo "$name: all checks passed"
