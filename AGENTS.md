# Working in rust-fs-bcachefs (agent guide)

Pure-Rust, read-only bcachefs reader (`fs_bcachefs`) exposing a C ABI
(`fs_bcachefs_*`), validated against the reference bcachefs tools run inside
the fs-linux-test-harness Debian guest. This file is the fast path for an agent
picking up work here. It points at the existing docs rather than duplicating
them:

- **README** -> `## Status`, `## Test contract`, `## Building`.
- **`docs/clean-room.md`** -> the licensing rules this repository lives under,
  and every source the on-disk format was learned from.
- **`chores.yml`** -> every task named below, and what each one runs.
- **`.github-guard`** -> what must pass before `main` takes a merge.

The section between the BEGIN/END markers below is **shared, byte-identical,
with every repository in this family**. Do not edit it here: change the
canonical copy and propagate it, or rust-fs-core's `scripts/agents-core-check.sh`
(run in place from `../rust-fs-core`) will fail.
Everything after the END marker is specific to this repository.

<!-- BEGIN SHARED BLOCK: agent-core v11 sha256:11b06c3263f4733b9377a2c41afc50619d85679c0e4144cf21c4210744dc113e -->
## Claiming work

Several agents work these repositories at the same time. Before you start on
an issue, claim it, so nobody else spends a session on what you are already
doing. The lock is a **GitHub label**, because labels are shared state that
every agent can read and change without posting comments into the thread.

**Before starting.** Check, claim, then read back:

```sh
gh issue view <N> --json labels                      # holds `claimed`? pick another
gh issue edit <N> --add-label claimed --add-label claim/<session>
gh issue view <N> --json labels                      # read back and confirm
```

`<session>` is your session name — `agent-<random4>-<isodate>`, e.g.
`agent-3f7c-2026-09-22`. Create the `claim/<session>` label if it does not
exist.

**Resolving a race.** Adding a label is not compare-and-swap: two agents can
both add `claimed` and both believe they won. That is what the read-back is
for. If it shows more than one `claim/*` label, the **lexically lowest**
session keeps the issue; every other agent removes its own `claim/*` label and
picks different work. Each racer computes the same answer independently, so no
further coordination is needed.

**When you finish or stop.** Remove both labels — on merge, or the moment you
abandon the work:

```sh
gh issue edit <N> --remove-label claimed --remove-label claim/<session>
```

Delete your `claim/<session>` label from the repository at the end of your
session so they do not accumulate.

**Reclaiming a stale claim.** An agent that dies holding a claim would block an
issue forever. If `claimed` was applied more than 12 hours ago and the holder's
branch has no commits since, any agent may take it: remove the stale `claim/*`,
add your own, and say so in the issue.

**This is a convention, not a fence.** Nothing enforces it. An agent that
ignores it duplicates work; it cannot corrupt anything. Honour it anyway.

## Findings become issues before a tracking issue closes

A review, an investigation, or the work under an umbrella issue turns up
things beyond what it set out to do. File each finding as its own issue --
what was seen, where, and what would show it fixed -- and cite it in the
tracking issue **before** that issue closes. A finding left in a comment, a
pull request description or a transcript is lost when the issue that held
it closes; an open issue is where the next agent looks.

## Work in a worktree

Every working copy is a **git worktree** of an existing checkout, made with
`git worktree add`. Never `git clone` a second, unlinked copy — not for a
branch, a PR, a review, or a sibling you need at another ref:

```sh
git -C <checkout> fetch origin
git -C <checkout> worktree add <path> -b <type>/<name> origin/main   # new work
git -C <checkout> worktree add --detach <path> <tag>                 # a sibling at a pinned ref
git -C <checkout> worktree remove <path>                             # when done
```

A worktree shares the checkout's objects and remotes, and `git worktree list`
shows it to every agent on the machine, so nobody else mistakes it for
abandoned work or loses track of it. An unlinked clone copies all the history
again, is invisible to that list, and gets left behind in `/tmp` long after the
work that made it is merged. Remove your worktree when you finish.

## Skills to use

- **`dev-loop`** — the required loop for any non-trivial change: baseline the
  full suite → change → re-run (no baseline test may regress) → enhance tests →
  vet. Always run it.
- **`commit`** / **`pr`** — for grouping commits and opening pull requests.

Each repository names any further skills of its own below.

## A bug fix starts with a red

**Prove it is broken first** — a failing test — *then* fix it, *then* prove
that same test is green, *then* confirm the full baseline still passes. Never
write the fix before you have a red. A fix with no failing test to its name is
a claim, not a result. The test stays, and guards against the bug returning.

**The pattern never changes. Only where you prove it does.** Prove the red and
the green in CI, or in the test harness on a local machine when your
instructions allow it. It is the same test harness and the same tests. Running
them locally saves pipeline runs when the machine has more power than the CI
runners. Without such an instruction, use CI.

- Red and green in the harness: push the test and the fix as one commit, and
  quote the failing output in the pull request, naming the commit it ran on.
- Red and green in CI: push the test alone, let that run finish, then push the
  fix to the same branch with the test untouched, and link the run in the pull
  request.
- Either way, red and green belong to one pull request on one branch. Never
  put a fix in a second pull request, stacked or not.
- A red that fails for another reason proves nothing. Read it.

## Nothing skips

A test that cannot run **fails**, naming the task that would provide what it
needed. Never add an early return for a missing fixture, tool or VM: a skipped
test reads exactly like a passing one, and a suite that quietly declines to run
is indistinguishable from a suite that passes.

Where a tier reports skips or ignored tests, that is a gate, not a note.

## Validate against something that is not us

A driver's own readers share its interpretation of the format, so they cannot
catch a misreading: the mistake is baked into the fixture *and* the parser, and
they agree with each other while disagreeing with every real filesystem. Unit
tests over self-built fixtures prove self-consistency, not correctness.

Every structure that is parsed or written gets a cross-validation test against
an **independent oracle** — the platform's own tools, a real kernel, or a third
implementation — before it is considered done. Each repository names its
oracles below.

## Checks that guard data are never weakened

These drivers read and write real disks, and an application mounts them on
people's machines. A checker that wrongly calls a damaged volume clean, or a
test loosened until it passes, hides a defect that can destroy data nobody can
get back. So, for every agent and every contributor:

- **Never skip, disable, relax, quiet or retarget a test, gate, checker,
  floor, budget or pass/fail rule to make a run go green.** That includes
  turning a failure into a warning, narrowing what a gate accepts, dropping a
  case, lowering an executed-case floor, and raising a budget to hide a
  regression. A budget may be raised only for a run that passed everything,
  with the measurement written beside the row.
- **Never add a baseline line, expected-failure entry or ignore to make a
  disagreement disappear** unless there is an issue for it *and* evidence of
  which side is correct. "Probably harmless" is not evidence.
- **When the driver and an independent oracle disagree,** work out from the
  on-disk format and the oracle's own behaviour which side is right. If the
  driver is wrong, fix the driver: the failing test first, then the fix, the
  test untouched. If the oracle is wrong or the difference is correct, say why
  with evidence in the issue.
- **If you cannot tell which side is right, stop and report it as blocked**
  with what you tried. A blocked item is a good result; a convenient guess is
  not.
- **Changing what a gate accepts is the owner's decision,** never an
  agent's. Propose it in an issue with the numbers and leave it open.
- A change that touches a gate, a floor, a budget or a baseline says so
  plainly in its pull request, and names which of these it is.

## Output is budgeted

Test tiers run through `scripts/tier.sh`, which runs the suite **quietly**: the
whole run goes to `tmp/logs/<tier>.log`, a pass prints one verdict line naming
that log, and a failure prints the verdict, the command's status and the log's
path — `--tail N`, or `OUTPUT_BUDGET_FAIL_TAIL=N`, prints the tail for whoever
is watching. **Read the log**: a failing tier names it and does not recite it.
CI keeps the logs as an artifact, so the detail is always retrievable.

The budget caps the log, not merely what is shown, and every number in the
table was measured. A passing run that exceeds its budget by up to 10% warns.
A passing run that exceeds its budget by more than 10% **fails**.

The reader who pays most for a noisy suite is an agent that re-reads its whole
transcript on every step, and so pays for one loud run many times over. If a
tier legitimately grows, raise its row **with the measurement that justifies
it**. Do not silence output to fit, and do not route around `tier.sh`.

## Commits and branches

- Branches are `<type>/<name>`, matching the commit type: `fix/`, `feat/`,
  `ci/`, `docs/`, `chore/`, `test/`.
- A commit is a subject plus flat one-sentence bullets. Subjects are
  declarative, not imperative: "the run-end bound is checked", not "check the
  run-end bound".
- **No AI attribution and no co-author trailers**, in commits or in pull
  request descriptions.
- `main` takes **squash merges only**.
- **Bring a branch up to date before every push.** `git fetch origin`, and
  if its base has moved -- the layer below it in the stack, or `main` at the
  bottom -- rebase onto the base first, resolving any conflicts then, while
  they are small. Synced first, the run
  tests the branch close to how it will land. And a branch synced at every
  push never goes stale: each sync takes in only what landed since the last
  one, so conflicts stay few and small. Sync when you are pushing anyway; a
  push made only to bring a branch up to date buys a whole CI run and
  nothing else.
- **`main` merges through a merge queue.** A stack whose pull requests'
  own CI is green goes into the queue: `gh stack merge <stack> --yes` adds
  every layer up to the one named. Never queue a stacked pull request with
  the REST `merge-async` call: it answers "enqueued" and queues nothing. The
  queue tests each group on a temporary branch, `main` plus the queued pull
  requests in order, and squash-merges each one only when that run is green,
  so what lands is exactly the tree CI ran. That run is what "branches must be up to
  date" used to buy, at one run per group instead of one per pull request per
  merge: never update a branch only so that it can merge. Every workflow
  that gates `main` triggers on `merge_group`, or the queue never sees its
  result and nothing merges.

## One stack per repository

Every repository lands its pull requests as one stack, whether or not they
touch the same files. Conflicts are then paid for once, when a pull request
joins the stack, instead of again in the merge queue after every merge.

- **A new pull request goes on the top.** Ask
  `../rust-fs-core/scripts/stack-base.sh` (run in place; in rust-fs-core
  itself, `scripts/stack-base.sh`): it prints the head branch of the top of
  the stack, or `main` when nothing is open. Rebase onto that branch, resolve
  every conflict locally while you do, and build and lint the result before
  you push. A merge that is clean on your machine is clean in CI, so a
  conflict that reaches the queue means the base was stale or the technique
  was wrong. Then link the pull request into the stack: `gh stack link
  <stack> <pull request>`.
- **One squashed commit per layer.** Squash the branch to one commit on the
  layer below before it joins, so the layers above replay without resolving
  anything again.
- **The queue still tests every layer.** It runs the full pipeline on `main`
  plus each layer and the layers below it, and squash-merges each layer as
  its own commit, so nothing lands untested and `main` stays bisectable.
- **A red layer stops the stack.** Fix it in place, on its own branch, then
  replay every layer above it with `git rebase --update-refs` and push them
  together. Do not move a red layer to the top: the layers above were
  resolved against it. Take a layer out only when its fix cannot come soon,
  and say so on its pull request.
- **Never delete a branch a pull request is based on.** Deleting it closes
  every pull request above it, and none can be reopened while it is gone.

## Changelog entries are fragments

A pull request never edits `CHANGELOG.md`. It adds one file under
`changelog.d/`, named for its branch (`fix/run-end-bound` writes
`changelog.d/fix-run-end-bound.md`), holding one or more `### Added`,
`### Changed`, `### Fixed` (or any other) headings, each over `- ` entries.
Pull requests open at the same time then never conflict over the top of one
file. A change no consumer would notice -- tests, CI, documentation -- adds
no fragment.

A release gathers them: `../rust-fs-core/scripts/changelog-gather.sh
VERSION` writes every fragment into a dated `## [VERSION]` section of
`CHANGELOG.md` and deletes the fragments, in the release commit. An entry is
a fragment until it ships and a line of `CHANGELOG.md` after, never both.
`chore lint` runs `changelog-check.sh`: every fragment is well formed, and
`CHANGELOG.md` holds no unreleased entries of its own.

## Project rules

- **No GPL/LGPL/AGPL dependencies.** Permissive only (MIT/BSD/Apache).
  Shelling out to a copyleft CLI as a *test oracle* is fine — linking or
  copying it is not.
- **Each of these is a standalone project.** Never mention a consuming
  application in the README, the source, or CLI help.
<!-- END SHARED BLOCK: agent-core v11 -->

## Pinned siblings beside a worktree

`chore siblings` accepts a sibling at or ahead of its pin and never moves an
existing shared checkout. Ahead does not mean lockfile-compatible:
`Cargo.toml` uses `../rust-fs-core`, and an ahead checkout can require a
different `Cargo.lock`. Then `cargo build --locked`, the cargo test tiers,
CLI installation and the pre-commit `cargo clippy --locked` guard refuse it.
Do not bypass the hook or move the shared sibling to get past that refusal.

The supported layout is a worktree of this repository beside a detached
worktree of the pinned sibling, each owned by this change:

```text
~/projects/worktrees/rust-fs-bcachefs-<id>/rust-fs-bcachefs
~/projects/worktrees/rust-fs-bcachefs-<id>/rust-fs-core
```

Choose a unique ID and branch name below. Read the pin from the new
repository worktree, not from the shared checkout or a remembered release.
These commands fetch objects and the pinned tag and add worktrees; neither
shared checkout's HEAD, branch, index nor working files move:

```sh
set -e
checkout="$HOME/projects/rust-fs-bcachefs"
layout="$HOME/projects/worktrees/rust-fs-bcachefs-my-change"
git -C "$checkout" fetch origin
git -C "$checkout" worktree add "$layout/rust-fs-bcachefs" -b fix/my-change origin/main
core_ref="$(awk '$1 == "FS_CORE_REF:" { print $2 }' "$layout/rust-fs-bcachefs/chores.yml")"
git -C "$HOME/projects/rust-fs-core" fetch origin tag "$core_ref"
git -C "$HOME/projects/rust-fs-core" worktree add --detach "$layout/rust-fs-core" "$core_ref"
cd "$layout/rust-fs-bcachefs"
cargo build --locked
cargo clippy --locked --all-targets -- -D warnings
```

Build, stage and commit normally from that repository worktree. Its installed
Git hooks run against the pinned sibling through the same relative path;
`--locked` stays enabled and `--no-verify` is unnecessary. The shared
`~/projects/rust-fs-core` may remain ahead for other work.

For tasks needing the harness, add its pinned detached worktree to the same
layout before running `chore siblings` or the relevant tier:

```sh
harness_ref="$(awk '$1 == "LINUX_HARNESS_REF:" { print $2 }' "$layout/rust-fs-bcachefs/chores.yml")"
git -C "$HOME/projects/fs-linux-test-harness" fetch origin "$harness_ref"
git -C "$HOME/projects/fs-linux-test-harness" worktree add --detach "$layout/fs-linux-test-harness" "$harness_ref"
```

When the changes are committed and pushed and the worktrees are clean, remove
each change-owned worktree with `git worktree remove`, run from its original
checkout. Never remove or reset the shared sibling checkout.

## Clean room: the rule that outranks every other here

bcachefs's kernel code and its userspace tools are GPL-2.0. This crate is MIT
and must stay that way, so:

- **Never read their source.** Not on GitHub, not inside a crate, not in a
  search-result snippet. The on-disk format is learned only from prose
  documentation and from black-box observation of images the reference tools
  make (hexdumps, and the tools' own printed output). Every source used is
  recorded in `docs/clean-room.md`, with what it told us.
- **A fact you cannot learn that way is an open question**, written down in
  `docs/clean-room.md`, never a guess from the source.
- **The reference tools are an oracle at arm's length.** They are built and run
  only inside the harness VM (`scripts/vm-setup.sh`), never installed on a
  workstation by hand, never linked, never copied here. Code, comments and
  docs refer to them by role: "the reference formatter", "the reference
  lister", "the reference checker".
- **Dependencies are permissive only** (MIT, BSD, Apache-2.0, Zlib, ISC, 0BSD).
  Check the licence of every crate before adding it.

## A crash in the reference stays private

Feeding damaged images to the reference tools (differential fuzzing, #164:
`chore fuzz:differential`) sometimes crashes or hangs them, or the kernel
module. That is a finding about the reference implementation, not about this
crate, and it may be a security problem in software other people run.

- **Never publish a reproducer.** No image, patch, seed, fixture name or tool
  output of such a case goes into an issue, a pull request, a commit, a CI
  log or a CI artifact of this public repository. Report how many there were,
  and nothing else.
- **Keep the harness that way.** `scripts/differential-fuzz.py` deletes such
  a case's patch once judged, never keeps its output, and counts it only;
  `tests/scripts/differential-fuzz-classifies.sh` holds it to that. A new
  judge, the kernel module's mount included, does the same.
- **Whether and how to report it upstream, privately, is the maintainer's
  decision.** Tell the maintainer the count, and stop there.

## Keep the features page current

`docs/features.md` lists every feature with its state, the release it
shipped in, its tracking issue and the test that checks it. **A pull
request that adds, fixes, refuses or removes behaviour records its row in
the same pull request** -- as a fragment, never as an edit to the page. A
finding that leaves something unsupported gets a row too, naming its
issue.

A pull request adds one file under `features.d/`, named for its branch
like its changelog fragment (`fix/run-end-bound` writes
`features.d/fix-run-end-bound.md`), holding one or more `## Section`
headings of the page, each over rows in that section's columns, with the
PR number under **Since** (`Unreleased (#N)`). A row whose first cell, the
Feature, matches an existing row replaces it in place; a new one is
appended to the section. `remove: KEY` deletes a row and `rename: KEY`
followed by a row replaces it under a new key, both by the exact Feature
text. One fragment writes a row: to change a row another unreleased
fragment writes, edit that fragment. Pull requests open at the same time
then never conflict over neighbouring rows of one table.

A release applies them: `../rust-fs-core/scripts/features-gather.sh
VERSION` writes every fragment into the page, turns every `Unreleased`
into the version, and deletes the fragments, in the release commit.
`chore lint` runs `features-check.sh`: every fragment applies to the page,
and the page holds no `Unreleased` row of its own. The convention is
rust-fs-core's `docs/features-fragments.md`.

## Byte order

bcachefs is **little-endian on disk**. Use `from_le_bytes`; never cast a raw
struct.

## Running tests

```sh
chore siblings        # ../rust-fs-core and ../fs-linux-test-harness at their pinned refs
chore fixtures        # .vm-share images + oracle JSON, made by the reference tools in the guest
chore test:unit       # no tool, no fixture, no VM; debug profile, overflow checks on
chore test:oracle     # reads every fixture and compares with what the reference tools recorded
chore test:scripts    # the shell guards, on Linux and macOS; needs python3 with PyYAML
chore lint            # agents-core, ci-gate, family-check, fmt, clippy
chore test            # unit then oracle, exactly as CI runs them
```

`chore prove` runs every Linux CI task in order, keeps going after a failure, and ends with a verdict naming each task and its log. The runner is `scripts/prove.sh`, ported from rust-fs-core #524 because no pinned core ref ships it, and `tests/scripts/test-prove-covers-ci.sh` fails when a Linux CI command has no task in it.

A tier prints a verdict and writes everything it saw to `tmp/logs/<tier>.log`.
A fixture test with no fixture **fails**, naming `chore fixtures`; nothing skips.
When you are done, `chore vm:down`: it stops the shared guest when nobody is using it.

## Pull request checks from the diff, full merge-queue validation

Pull requests, including every layer of a native `gh stack`, are planned from
their own diff: one that changes code runs the full pipeline, and only one that
changes documentation alone (`*.md`, the licence, agent settings) runs the quick
jobs — `unit` (unit tier and shell guards), `lint` and `semver`. The merge
queue runs the full pipeline (`fixtures`, `oracle`, `test-arm64`,
`guest-smoke`, `cli`, `coverage`) on its exact merge tree, and
so do tags, `workflow_dispatch` and a release calling `ci.yml`. A push to
`main` runs the quick jobs without repeating the queue's oracle work. `ci-ok`
fails any failed, cancelled or skipped job, except a full job skipped on a
quick run; `tests/scripts/ci-depth.sh` holds that truth table.

A draft runs its pipeline only while it carries the label `run-pipeline:true`:
when the label is added, and on every push. Without it every job skips but
`ci-ok`, which fails and names the label. The focused workflows and
`differential` follow the same rule; `tests/scripts/ci-draft-switch.sh` holds
all of them to it.

A pull request whose ends cannot be diffed runs the full pipeline, so a range
git cannot read costs a run and never a test that should have run. The
fixtures' key is asked by the `fixtures` job (`scripts/kept-fixtures.sh`), not
by the change: a change to what the fixtures are made from is a code change,
so the path answer above already runs everything it needs.

CI does not run `chore test:vm` in any job. Every test it runs already runs
in the jobs above, so a whole suite compiled and run inside the guest repeated
them; a developer on a Mac runs it themselves. The `guest-smoke` job boots
the guest and checks that its reference tools, its share, a loop device and a
command's exit status answer, so the in-guest path is still noticed when it
rots.

For an oracle-only regression, record the red full run on the same branch
before pushing its fix, then cite that run's URL and SHA:

```sh
gh workflow run ci.yml -R antimatter-studios/rust-fs-bcachefs --ref <branch>
```

A quick pass on a documentation-only pull request is not oracle evidence.
Neither is a focused reproducer, which runs one job and no oracle, and only when its input is
given: `-f reproducer=write-study-lifecycle` or `-f reproducer=crc128-native`.

## Kept fixtures

A fixtures build takes 13 to 20 minutes and varies between runs (#577), so a
full run reuses a kept one when nothing it was made from has changed. It is a
release asset, which does not expire as an artifact does: `fixtures-<key>`, one
per fixture key, a prerelease that never reads as the latest. `ci.yml`'s
`fixtures` job fetches it, refuses other bytes than its recorded SHA-256 and
uploads the `fixtures` artifact every later job reads.

The run builds fresh instead, and nothing else makes it, when:

- **The key has no release.** `scripts/fixture-key.sh` hashes the fixture
  scripts, the newest reference version when the build started, the harness
  config and pinned refs, every source file the write verb reaches and what
  compiles it, the `fixtures` task and the `fixtures` job. `tests/scripts/fixture-key-covers-its-inputs.sh` fails if one
  is missing. A checker, reader-only or test change is not in it, and reuses the
  images.
- **A pull request changes the key.** Its own run is then a full one, and builds.
- **It is a tag or a release**, or a dispatch with `-f fresh_fixtures=true`.
- **It is the nightly** `fixtures-fresh.yml`: the whole of `ci.yml` over a fresh
  build, then `scripts/fixtures-compare.py` against the kept one. A failure files
  an issue. If a difference is accepted, raise `GENERATION` in
  `scripts/fixture-key.sh`.

When a changed key lands, `fixtures-keep.yml` keeps the build the merge queue
tested that commit with. `differential.yml` keeps its own frozen build, the
`differential-fixtures-1` release, because its expected values are bound to one
build's bytes: a new build there means re-deriving each case.
