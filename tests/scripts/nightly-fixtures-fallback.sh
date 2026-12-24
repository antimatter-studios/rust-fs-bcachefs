#!/usr/bin/env bash
# Execute both fetch steps with an offline GitHub catalog and real digest checks.
# The differential workflow runs it before its cases, so every run's log names
# the fallback the nightly takes when no fixtures artifact is unexpired (#741).
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
repo="$PWD"
git_dir="$(git rev-parse --absolute-git-dir)"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
mkdir -p "$sandbox/source/fixtures" "$sandbox/bin"
printf 'fixture contents\n' > "$sandbox/source/fixtures/test.img"
tar -czf "$sandbox/fixtures.tar.gz" -C "$sandbox/source" fixtures
digest="$(shasum -a 256 "$sandbox/fixtures.tar.gz" | cut -d' ' -f1)"
# One version for every key below, and no question to upstream.
export REFERENCE_VERSION=1.40.2
key="$(bash scripts/fixture-key.sh)"
export FIXTURE_TEST_TAG="fixtures-${key:0:16}"
export FIXTURE_TEST_DIGEST="$digest" FIXTURE_TEST_TARBALL="$sandbox/fixtures.tar.gz"
export GH="$sandbox/bin/gh" PATH="$sandbox/bin:$PATH"

cat > "$GH" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1 $2" in
  'run list')
    case " $* " in
      *' --event push '*) echo '123 landed-commit' ;;
      *' --event merge_group '*) echo '124' ;;
      *) exit 2 ;;
    esac ;;
  'api repos/owner/repo/actions/runs/123/artifacts'|'api repos/owner/repo/actions/runs/124/artifacts'|\
  'api repos/owner/repo/actions/artifacts?name=fixtures&per_page=50') ;; # All artifacts expired.
  "api repos/owner/repo/releases/tags/$FIXTURE_TEST_TAG")
    echo "sha256:$FIXTURE_TEST_DIGEST" ;;
  'release download')
    [ "$3" = "$FIXTURE_TEST_TAG" ]
    [ "$8" = --dir ]
    cp "$FIXTURE_TEST_TARBALL" "$9/fixtures.tar.gz" ;;
  *) echo "unexpected gh arguments: $*" >&2; exit 2 ;;
esac
STUB
chmod +x "$GH"

for workflow in fuzz differential; do
    python3 - "$workflow" > "$sandbox/$workflow.sh" <<'PY'
import sys
import yaml

workflow = sys.argv[1]
with open(f".github/workflows/{workflow}.yml") as file:
    steps = yaml.safe_load(file)["jobs"][workflow]["steps"]
[fetch] = [step["run"] for step in steps if step.get("name", "").startswith("Fetch the fixtures")]
print(fetch)
PY
done

run_fetch() {
    local workflow="$1" case_name="$2" work="$sandbox/$2"
    shift 2
    mkdir -p "$work/temp"
    ln -s "$repo/scripts" "$work/scripts"
    (
        cd "$work"
        env GIT_DIR="$git_dir" GIT_WORK_TREE="$repo" GITHUB_REPOSITORY=owner/repo RUNNER_TEMP="$work/temp" GITHUB_ENV="$work/env" \
            KEPT=false FIXTURE_RUN= FIXTURE_DIGEST= FRESH=false KEPT_FIXTURES_TRIES=1 "$@" \
            bash -e "$sandbox/$workflow.sh"
    ) > "$work/log" 2>&1
}

for workflow in fuzz differential; do
    if ! run_fetch "$workflow" "$workflow-expired"; then
        cat "$sandbox/$workflow-expired/log" >&2
        echo "FAIL  $workflow cannot fetch kept fixtures after artifact expiry" >&2
        exit 1
    fi
    cmp "$sandbox/source/fixtures/test.img" "$sandbox/$workflow-expired/.vm-share/fixtures/test.img"
    grep -Fq "release $FIXTURE_TEST_TAG" "$sandbox/$workflow-expired/log"
done
grep -Fq "DIFFERENTIAL_FIXTURES_FROM=release $FIXTURE_TEST_TAG" "$sandbox/differential-expired/env"
# The Dec 4 night (#741): the selector exhausted every green main run, so the
# fetch must say it fell back, and the run's log shows both lines.
exhausted='holds an unexpired fixtures artifact'
fallback="release $FIXTURE_TEST_TAG (this tree's kept build; no unexpired main fixtures artifact)"
for line in "$exhausted" "$fallback"; do
    if ! grep -Fq "$line" "$sandbox/differential-expired/log"; then
        cat "$sandbox/differential-expired/log" >&2
        echo "FAIL  the differential fetch log does not name the fallback: $line" >&2
        exit 1
    fi
done
grep -F -e "$exhausted" -e "fixtures from $fallback" "$sandbox/differential-expired/log" | sed 's/^/fallback shown: /'

if run_fetch differential pinned-expired FIXTURE_RUN=123 FIXTURE_DIGEST="sha256:$digest"; then
    echo "FAIL  an expired pinned run fell back to the kept release" >&2
    exit 1
fi
grep -Fq 'run 123 has no unexpired fixtures artifact' "$sandbox/pinned-expired/log"
[ ! -e "$sandbox/pinned-expired/temp/fixtures/fixtures.tar.gz" ]

if run_fetch fuzz bad-digest FIXTURE_TEST_DIGEST=incorrect; then
    echo "FAIL  fuzz accepted a kept release with the wrong digest" >&2
    exit 1
fi
grep -Fq 'not sha256:incorrect' "$sandbox/bad-digest/log"
[ ! -e "$sandbox/bad-digest/.vm-share/fixtures/test.img" ]

echo "PASS  nightly fixture fallback, pinned expiry, and kept digest checks"
