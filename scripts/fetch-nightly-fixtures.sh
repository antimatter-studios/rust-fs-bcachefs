#!/usr/bin/env bash
# Fetch digest-checked fixtures for the fuzz and differential workflows.
# Extract into .vm-share and print provenance for the differential report.
# KEPT selects the frozen differential release; FIXTURE_RUN/FIXTURE_DIGEST
# pin one artifact. With neither, prefer a landed artifact to this tree's
# kept release.
set -euo pipefail
mkdir -p .vm-share
if [ "${KEPT:-false}" = true ]; then
  bash scripts/kept-fixtures.sh fetch "$KEPT_TAG" "$KEPT_TARBALL" "$RUNNER_TEMP/fixtures"
  from="release $KEPT_TAG, fixtures.tar.gz sha256:$KEPT_TARBALL"
elif ! selected="$(bash scripts/select-fixture-run.sh "$GITHUB_REPOSITORY" "${FIXTURE_RUN:-}" "${FIXTURE_DIGEST:-}")"; then
  # A named run (a dispatch or a replay) is that run or nothing.
  [ -z "${FIXTURE_RUN:-}" ] || exit 1
  # No green main run's fixtures artifact is unexpired: they live 7
  # days, and main can go longer without a green full run. So take
  # what the fixtures job takes for this tree: its kept build, a
  # release that does not expire. fixtures-fresh.yml keeps one for
  # main's key each night; without one, this fails, naming the key.
  source_env="$(bash scripts/kept-fixtures.sh select)"
  tag="$(sed -n 's/^tag=//p' <<<"$source_env")"
  sha256="$(sed -n 's/^sha256=//p' <<<"$source_env")"
  if ! grep -qx 'kept=true' <<<"$source_env"; then
    echo "no unexpired fixtures artifact and no kept build for this tree; fixtures-fresh.yml keeps one" >&2
    exit 1
  fi
  bash scripts/kept-fixtures.sh fetch "$tag" "$sha256" "$RUNNER_TEMP/fixtures"
  from="release $tag (this tree's kept build; no unexpired main fixtures artifact), fixtures.tar.gz sha256:$sha256"
else
  read -r run artifact_id digest <<<"$selected"
  # The artifact the selector named, by id, and only if its bytes
  # are the digest it was selected by.
  "${GH:-gh}" api "repos/$GITHUB_REPOSITORY/actions/artifacts/$artifact_id/zip" > "$RUNNER_TEMP/fixtures.zip"
  if ! printf '%s  %s\n' "${digest#sha256:}" "$RUNNER_TEMP/fixtures.zip" | sha256sum --check --status; then
    echo "run $run artifact $artifact_id archive differs from $digest; no fallback" >&2
    exit 1
  fi
  unzip -q "$RUNNER_TEMP/fixtures.zip" -d "$RUNNER_TEMP/fixtures"
  tarball="$(sha256sum "$RUNNER_TEMP/fixtures/fixtures.tar.gz" | cut -d' ' -f1)"
  from="CI run $run, artifact $artifact_id ($digest), fixtures.tar.gz sha256:$tarball"
fi
tar -xzf "$RUNNER_TEMP/fixtures/fixtures.tar.gz" -C .vm-share
printf '%s\n' "$from"
echo "fixtures from $from: $(find .vm-share/fixtures -name '*.img' | wc -l) images" >&2
