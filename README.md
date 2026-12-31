# rust-fs-bcachefs

A pure-Rust bcachefs driver with a C ABI (`fs_bcachefs_*`) and command-line
tools (`fs.bcachefs`, `fsck.bcachefs`), written clean-room: from prose
documentation and black-box observation of images, never from the GPL
implementation. MIT-licensed.

Reading is the supported use. Writing is being built behind the `write`
cargo feature, off by default: every image it writes in the tests passes the
reference checker and reads back through the reference implementation's
mount, but it is new, partial, and has not been used on data anyone cares
about.

## Status

Reading is supported for single-device filesystems, clean or not, with
every checksum and compression the reference writes. For encrypted
filesystems, the reader handles uncompressed and LZ4 extents and can unlock
the master key with a passphrase. `fsck.bcachefs` checks unencrypted images
without repairing. Writing is experimental. **[docs/features.md](docs/features.md)
is the full list**: every feature, its state (supported, experimental,
partial, refused, upcoming, or unobservable clean-room), the release it
shipped in, its tracking issue and the test that checks it. Every pull
request that changes behaviour records its row in
[features.d/](features.d/README.md), which a release writes into it.

A create that would need a btree node with no room left is refused before
anything is written, until splitting full nodes lands. A kernel mount has not
been used as a judge: the harness has no kernel whose bcachefs module reads
what the reference tools write, so the reference implementation's own mount
stands in for it.

## Clean room

bcachefs's kernel code and userspace tools are GPL-2.0. Nothing from them is
in this repository: not copied, not translated, not linked, not a dependency.
The reference tools are used only as a test oracle, run inside a disposable
Linux VM, and are referred to by role. `docs/clean-room.md` records every
source used and what it told us, so the provenance of each fact is auditable;
what could not be learned that way is listed there as an open question.

## Test contract

- **unit** (`chore test:unit`): no tool, no fixture, no VM; debug profile with
  overflow checks on; and the fuzz targets' decoders with checksums switched
  off (`--features fuzzing`).
- **oracle** (`chore test:oracle`): every fixture the reference tools made in
  the Linux VM (`chore fixtures`), compared with what they recorded about it.
  A missing fixture fails the test; nothing skips.
- **vm** (`chore test:vm`): the same, compiled and run inside the guest, plus
  the tests that need the reference tools there: the write path and the
  checker against the reference checker. CI does not run it: every test it runs
  already runs in the jobs above, so a developer on a Mac runs the whole suite
  in the guest themselves. CI's `guest smoke` job instead boots the guest and
  checks that its reference tools, its share, a loop device and a command's
  exit status answer, so the in-guest path is still noticed when it rots.
- **cli** (`chore test:cli`): the installed tools, found on PATH.
- **scripts** (`chore test:scripts`): the shell guards in `tests/scripts`, on
  Linux and macOS. They need `python3` with PyYAML, and no VM, fixture or
  toolchain. A host with no `setsid` or `timeout` uses the ones in
  `tests/scripts/support`.
- **coverage** (`chore coverage`) and **semver** (`chore check:semver`).

Every tier runs through rust-fs-core's `tier.sh`, quiet and output-budgeted,
with an executed-test floor from `test-floor.sh`.

CI keeps per-test outcome lists (`*-outcomes.tsv`) beside the Cargo test tier
logs. A successful `chore test:vm` writes `tmp/logs/vm-outcomes.tsv` beside
its guest log. To regenerate the list from a retained log, run:

```sh
python3 scripts/test-outcomes.py list tmp/logs/vm.log tmp/logs/vm-outcomes.tsv
```

The command also accepts an archived `vm.log` from when CI ran the full guest
suite. Use `scripts/test-outcomes.py compare` with two outcome lists to see
which tests were added, removed, or changed outcome.

Mutable image copies have scoped owners and live below one private scratch
root per test command. The unit, oracle, coverage and guest commands use
`scripts/test-scratch-run.sh` to remove that root after success, failure or
termination. A later run recovers marked roots whose supervisor and children
have died. Fixtures remain inputs, outside those roots. Set `CARGO_TARGET_DIR`
to a fast build disk to choose the scratch location too. Use the same wrapper
for a direct `cargo test` invocation so aborted tests also get run cleanup.

Most integration cases share the `main` test target. Pass a module-name
filter to libtest to run a group, for example
`scripts/test-scratch-run.sh cargo test --locked --test main -- scratch_dir::`.
The fixture and C ABI cases use the `fixture_oracles::` prefix.

## Building

```sh
chore siblings     # ../rust-fs-core and ../fs-linux-test-harness at pinned refs
cargo build
chore staticlib    # dist/libfs_bcachefs.a and its headers
chore cli:install  # the tools, staged in tmp/cli
```

`rust-fs-core` is a crates.io dependency, named by version only, so another
repository can depend on this crate by git revision. To build against an
unreleased `rust-fs-core` checkout, override it locally in
`.cargo/config.toml`, which git ignores:

```toml
[patch.crates-io]
rust-fs-core = { path = "../rust-fs-core" }
```

Remove the override before pushing: CI builds the published version.

## Listing trees

`fs.bcachefs disk.img ls -R --max-depth 8 --limit 1000 /dir` walks in
byte-sorted depth-first order; `tree` is an identical alias of `ls -R`.
Each existing ls entry adds a volume-absolute `path` and relative `depth`
(direct children are depth 1, a starting file or symlink is depth 0).
Non-UTF-8 paths also carry `path_hex`. Plain `ls` still lists one directory.
Symlinks are never followed. Subvolume and snapshot roots are entered and
marked with their `subvolume` and `snapshot` IDs; repeated directory
identities (inode plus snapshot) carry `revisited: true` and are not entered.

Defaults are depth 64 and 100000 entries. Exact fits succeed; one further
entry beyond either bound, or an unreadable directory, exits 1 with the
collected JSON array (or `--text` lines) on stdout and the bound or path in
the stderr error. A missing starting path prints no report. Bounds accept
zero and require `--recursive` on `ls`; an empty directory fits zero bounds.

## One path's metadata

```sh
fs.bcachefs disk.img stat /etc/hostname
fs.bcachefs disk.img stat --text /var/log
```

`stat PATH` reports one path without following it when it is a symlink.
The shared keys come first, in this order: `path`, `inode`, `type`, `mode`,
`uid`, `gid`, `nlink`, `size`, `allocated_bytes`, then `atime`, `mtime`,
`ctime` and `btime` (the creation time) as signed seconds since the epoch,
each with `*_nsec` beside it. `type` is `file`, `dir`, `symlink`, `char`,
`block`, `fifo` or `socket`. A symlink adds `target`; a device node adds
`major` and `minor`, null because the device number's encoding has not been
observed. A non-UTF-8 path is resolved as bytes and adds `path_hex`; paths
inside subvolumes and snapshots resolve as `ls -R` walks them.

The `bcachefs` object holds `snapshot`, `sectors`, `flags` (by name, with
any unnamed bits as one hex value), `generation`, and the inode's
`data_checksum`, `compression` and `background_compression` options (null
when it carries none). A missing path is exit 1 with the shared stderr
error. Compatibility change: the earlier `ino`, `sectors` and
`atime_ns`/`mtime_ns`/`ctime_ns` keys are gone; `inode`, `bcachefs.sectors`
and the seconds plus nanoseconds replace them.

## Reading files

`fs.bcachefs` reads an image or device directly, without mounting it:

```sh
fs.bcachefs disk.img read /hello.txt
fs.bcachefs disk.img read /big/random.bin -o random.bin
```

```sh
fs.bcachefs disk.img export /hello.txt hello.txt
fs.bcachefs disk.img export --recursive --preserve=links,times /etc etc
```

`export PATH DEST` copies one regular file and publishes DEST only when it
is complete, reporting its byte count and SHA-256; an existing DEST needs
`--replace`, `DEST -` writes the raw bytes to stdout, and `--verify` reads
the staged copy back first. With `--recursive` a directory tree is copied
through the shared tree transfer, every item reported, subvolumes entered as
`ls --recursive` enters them; a partial tree exits 1. `--max-depth` bounds
the walk, existing directories are merged into, and special files are
skipped. Symlinks need `--preserve=links`, which recreates their targets
without following them and keeps hard links; `--preserve=times` sets the
stored access and modification times.

```sh
fs.bcachefs disk.img import hello.txt /hello.txt
fs.bcachefs disk.img import --replace --verify hello.txt /hello.txt
fs.bcachefs disk.img import --recursive etc /etc
fs.bcachefs disk.img import --recursive --preserve=xattrs home /home
```

`import SOURCE PATH` streams a local file, or stdin with `-`, into a staged
file beside PATH, committed through the journal in bounded runs, and
publishes it with one rename; an existing PATH needs `--replace`, which the
rename does in the same transaction, and `--verify` reads the staged file
back through a fresh open of the image first. A failed import removes the
staged file and leaves PATH as it was.

`--recursive` imports a local tree the same way, file by file, making
directories and merging into those already there, and reports every item: a
name bcachefs cannot store, or an existing file without `--replace`, is
reported, its siblings still go in, and the import exits nonzero.
`--preserve=xattrs`, on one file or a tree, sets each item's extended
attributes after its contents are published; a namespace other than `user.*`
or `trusted.*`, or a value too large for one key, refuses that item by name.
`--verify` applies only to one file without `--preserve`. A long run of
imports on a freshly formatted image can be refused when its journal cannot
be reclaimed (#490): that item is reported, and later writes are refused until
the journal is replayed.

To read a passphrase-sealed image, supply the passphrase on standard input:

```sh
fs.bcachefs --passphrase-stdin encrypted.img read /hello.txt < passphrase-file
```

The CLI removes one trailing newline. The Rust and C APIs take the
passphrase through `Filesystem::open_with_passphrase` and
`fs_bcachefs_mount_with_passphrase`.

`read` streams regular-file bytes to stdout. With `-o FILE`, it writes
`FILE.partial` and renames that file to `FILE` after a successful read;
an existing partial is refused. `cat` is an identical alias. Both refuse
directories, special files and symlinks; a symlink error names its target
so it can be read explicitly. Errors use JSON on stderr by default, or
text with `--text`.

## Filesystems inside whole-disk images

`--offset BYTES` is the unsigned byte offset of the filesystem within the
target file or device, as reported by a partition probe. It defaults to zero
and applies to every `fs.bcachefs` verb, including experimental writes and
their preflight checks. It never means a position within a file's contents.
The global option can appear before the target, before the verb, or after
the verb's arguments:

```sh
fs.bcachefs --offset 1048576 whole-disk.img info
fs.bcachefs whole-disk.img --offset 1048576 ls /
fs.bcachefs whole-disk.img read /hello.txt --offset 1048576 -o hello.txt
fs.bcachefs whole-disk.img write /hello.txt --from hello.txt --offset 1048576
```

Malformed or overflowing offsets return the shared exit-2 argument error.
An offset at or beyond the target's end fails before any filesystem operation.
Unimplemented verbs still refuse before opening a target.

## Writing files (experimental)

The `cli` feature includes the library's experimental `write` feature:

```sh
printf 'hello\n' | fs.bcachefs disk.img write /hello.txt
fs.bcachefs disk.img write /hello.txt --from hello.txt --mode 640
fs.bcachefs disk.img write /hello.txt --from hello.txt --journal
fs.bcachefs disk.img write /hello.txt --from hello.txt --atomic
```

`write PATH` creates or replaces a regular file from stdin, or from
`--from FILE`. Empty input truncates the file. `put` is an identical alias.
`--mode OCTAL` sets permissions on creation (default `644`); replacement
preserves the existing mode. `--journal` commits through the library's
journal path and can continue an earlier journalled session. In-place
writes require a clean image and are not crash-safe.

`--atomic` replaces a file so that a crash leaves either the old file or the
new one, never a mix and never no file. It implies `--journal`: the new
contents go into a temporary name beside PATH
(`.fs-bcachefs-atomic-*.partial`), then one rename, one journal entry,
replaces PATH with them and removes the old file, keeping its mode, owner and
extended attributes. Its modification and change times are both the time of
the write, its access and creation times are new too, and inode flags are not
carried over. Until that rename the temporary file is mode 0600 and owned by
root, and carries a `trusted.fs-bcachefs-atomic-stage` attribute naming PATH
from the commit that creates it;
the rename's own entry removes it and sets the final mode and owner. A crash
before the rename can leave the temporary name; the next `--atomic` write of
PATH removes it, and nothing else at that name is ever removed. `--atomic`
refuses with status 3, before opening the image for writing and with nothing
written:

- a file with several names (replacing one would leave the others on the old
  contents);
- a file whose removal does not fit one journal entry on the image, or whose
  data is shared through reflink;
- a file carrying an extended attribute this tool cannot write (such as a
  POSIX ACL or `security.*`) or the stage marker itself, or a data option set
  on the file itself;
- a temporary name already taken by anything but PATH's own stage.

The room removing the old file takes is estimated from above: every extent it
frees takes about twice the journal room that writing it took, and the rename's
own keys share the same entry. So `--atomic` can create a file larger than
somewhat under half of one journalled write, but cannot replace one: any
existing file over that limit is refused (status 3, nothing written), however
it was written. The limit counts extents, not bytes, so it is lower for a
fragmented file or one with extended attributes, and it depends on the image's
bucket size: on 32 KiB buckets a file of more than 32 extents, about 1 MiB, is
refused.

Capability, path and input refusals are checked before opening the image
for writing. Symlinks are refused. Errors use the shared stderr contract:
status 1 for failure, 2 for invalid arguments, 3 for unsupported operations,
and 4 when the volume's state refuses `mkdir`, `rm`, `rmdir`, `mv` or `ln`: a
directory that is not empty, a name already there, a missing target or a part
of the path that is not a directory.

## Filesystem properties

`get [KEY]` and `info [KEY]` are identical:

```sh
fs.bcachefs disk.img get
fs.bcachefs disk.img info label --text
fs.bcachefs disk.img get bcachefs.uuid
fs.bcachefs disk.img set label BACKUP     # unsupported: exit 3
fs.bcachefs disk.img resize 20G --force   # unsupported: exit 3
```

JSON is the default. The ordered shared keys are `fs`, `label` (null when
empty), `total_bytes`, `free_bytes`, `block_size`, `dirty`, and `bcachefs`.
Capacity counts the member's usable buckets; free space counts the free
bucket runs, both in bytes, as in the C ABI's filesystem statistics.
`dirty` means the superblock is not marked clean, even after in-memory
journal replay. The `bcachefs` object holds `uuid`, `version`,
`btree_node_size`, `devices`, `encrypted`, `clean` and `started`.

An image the reference formatter left to its first start, as it does below the
newest format version, holds only its superblocks. `get` reports what they say,
with `bcachefs.started` false, `dirty` true because the superblock is not marked
clean, and `free_bytes` null because nothing records it until a start. Every verb
that needs a directory, and every write verb, refuses by name with exit 4: `the
filesystem has not been started`. The C ABI's mount refuses it with `ENOTSUP`.

Selection returns an object such as `{"bcachefs.uuid": "..."}`; `--text`
prints that value alone. Unknown keys return exit 2. `set KEY VALUE` and
`resize SIZE [--force]` return exit 3 before opening the target, without
stdout or image changes; errors use the shared stderr format.

Compatibility change: `info` previously returned filesystem-specific fields
at the top level and an empty label as `""`. Those fields now live under
`bcachefs`, and an empty label is null. Full reports require readable
filesystem trees for the free-space count.

## Changelog

The latest releases; every release, with the reasoning behind each change, is in [CHANGELOG.md](CHANGELOG.md).

### v0.6.0 — 2026-12-31

- The release ships Windows x86_64 and arm64 CLI zips beside the macOS and
  Linux tools, with the release published only once every asset is attached.
- The C ABI is behind the `ffi` feature, off by default, so a Rust consumer
  links no second copy of core's `fs_core_*` symbols.
- The reader, checker and journal replay follow reference format 1.40,
  including `inline_data_v2`; path resolution treats `.` and `..` lexically.

### v0.5.0 — 2026-12-15

- `fs.bcachefs` supports verified file import and recursive import and
  export. Namespace operations refused by the volume's state exit 4,
  and missing paths report the JSON error kind `not_found`.

### v0.4.2 — 2026-10-14

- Writes: a file with preallocated space keeps it reading as zeros, a reflinked file and one the reference split into pieces of checksummed regions can be rewritten, and truncating up leaves the new range a hole.
- The checker reports what the reference checker reports on the allocation btrees (bucket generations, data types, backpointers, the fragmentation lru, need_discard and accounting, on a filesystem shut down cleanly) and on xattrs and inode back-references.
- Unwritten extents read as zeros; a damaged alloc node, root or journal entry no longer makes the filesystem unreadable.

### v0.4.1 — 2026-10-12

- A file whose inode claims an impossible size is refused with an error instead of aborting the reading process, and a symlink target over 4096 bytes is refused as damage.
- A write refused for space leaves the file as it was: data leaves buckets for the btree nodes a commit rewrites.
- The first release published through crates.io trusted publishing.

### v0.4.0 — 2026-10-12

- The first release.
- Reads single-device, unencrypted filesystems, clean or not, with their subvolumes, snapshots and reflinks.
- `fsck.bcachefs` checks without repairing.
- Writing, through the Rust API, the tools and the C ABI over a path or an fs_core device, is experimental behind the `write` feature.

## Licence

MIT. See `LICENSE`.
