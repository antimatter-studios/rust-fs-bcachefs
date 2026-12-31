# Changelog

Notable changes to `rust-fs-bcachefs`, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). This is a `0.x`
crate, so the **minor** is the compatibility boundary: a minor bump may break
API, a patch never does.

Changes not yet released are fragments in [`changelog.d/`](changelog.d/), one per
pull request; a release gathers them into a section here.

## [Unreleased]

## [0.6.0] — 2026-12-31

### Added

- The release ships Windows x86_64 and arm64 CLI zips, built, packaged from the
  release zip's tools and tested on Windows by CI.

- Small files stored as `inline_data_v2` keys, which filesystems of format version 1.40 hold, are read, salvaged, rewritten and removed. Their checksum is verified first: a file whose inline data does not match it is refused.

### Changed

- **The C ABI is behind an `ffi` feature, off by default** (#641). `capi`
  and `capi_write` and rust-fs-core's `ffi` module beneath them compile only
  with `features = ["ffi"]`, so a Rust crate depending on this one no longer
  links a second copy of core's `fs_core_*` symbols. A consumer of the C ABI
  (the static library and `include/fs_bcachefs.h`) must now ask for `ffi`;
  `chore staticlib` does. The time conversion `volume` needs lives in
  `src/epoch.rs`, outside the C ABI.

### Fixed

- The checker reads an alloc key's need_discard flag from the flags byte (word 1 byte 0, bit 0) instead of the write clock, so a bucket left waiting for discard whose need_discard key is missing or changed is reported as the reference reports it (#1010).

- The checker compares a key's low version word with the recorded maximum, as the reference does, so a nonzero high version word alone no longer reports `bkey_version_in_future` (#1014).

- The checker reports a key whose version exceeds the maximum the clean section records, outside the accounting btree, as `bkey_version_in_future`, as the reference checker does.

- The checker reports an extra lru entry for a partly filled bucket under any lru id, beside the bucket's fragmentation entry, as the reference checker does.

- The checker reports a backpointer whose `reconcile_phys` is set when no reconcile work waits, as the reference checker does.

- The checker reports an extent past the end of an inode whose `i_size` is within 511 bytes of 2^64, as the reference checker does.

- A journalled insert into an unclean filesystem continues from the roots and keys a replay reads: it appends to a node past the bsets a replayed entry records instead of overwriting them, and the next journal entry records the root the node now needs (#893).

- The checker no longer reports the expected id-0 time-0 read lru entry beside a partly filled bucket's fragmentation entry as incorrect_lru_entry (#741).

- The reconcile fixture build proves through a read-only reference mount that all four staged files survive replay, naming any file whose name, size or bytes do not (#872, #858).

- The checker accepts format version 1.40 in use and counts `inline_data_v2` as inline data, as the newest reference writes and accepts it (#956, #959, #969).
- The superblock edit tables follow the version of the image the reference made, and the never-started minimum version is 0.14 as the newest reference judges it (#956).
- The allocation oracle tests take their starting keys from `aged`, where the newest reference leaves them (#960).
- The inode field tests accept the newest reference's per-inode options, wording and lister flag bits (#963).
- The CLI stat test reads the ISO 8601 superblock timestamp the newest reference prints (#974).
- Journal replay uses the last root a flush entry records for a btree, so an unclean image's file that only the newer root holds reads back.
- The CLI stat oracle compares lister inodes as strings (above 2^53 awk compares them numerically), and the waiting-bucket oracle selects a bucket whose need_discard flag is set (#960).

- The checker reports an alloc key with a nonzero stripe refcount on a superblock, journal, btree, user or need_discard bucket as `alloc_key_data_type_bad`, as the reference checker does.

- The checker reports a whiteout, error key, cookie or type-40 key at a waiting bucket's need_discard position again, as the newest reference checker reports them over repeated runs, and the exposed `0b38b30` rule is reverted with its black-box re-derivation recorded in the clean-room record (#891).

- The checker reports a nonzero stripe refcount on a free bucket as `alloc_key_data_type_bad`, as the reference checker does.

- The checker reports an alloc key that carries inline backpointers as `alloc_v4_inline_backpointers`, as the reference checker does from 1.40.

- A journal entry whose version is below 0.14 or above major 1 is reported by the checker and refused by the reader, in stale entries too, as the reference does. It was read as if its version were known.

- The checker accepts a never-started image whose one device has a durability of 2 and `metadata_replicas` of 2, which the newest reference starts and checks clean. More metadata replicas than the durability is still reported.

- The checker accepts a started filesystem whose one device has a durability of 2 and `metadata_replicas` of 2, and checks the rest of it instead of stopping at the superblock. More metadata replicas than the durability is still reported.

- A started filesystem whose one device has durability 0 is reported, as the newest reference reports it (#954).

- The checker no longer wraps an `i_size` near 2^64 when rounding it up to sectors, and the guest test expects reference 1.40's measured verdict (finding printed zero times) for the top nine sizes.

- **Inline data v2 is accepted only in the extents btree.** The checker now
  reports key type 40 (`inline_data_v2`) as invalid in every btree except
  extents, as reference 1.40 does, while type 40 remains valid there.

- The checker reports an inode whose time field has a nonzero second varint as an inode unpack error at that field, matching the reference checker (#992).

- The checker counts an `error` extent's size in its inode's sector total, as the reference checker does, instead of reporting `inode_i_sectors_wrong` after an inline extent's key type changes to `error` (#993).

- The CI test outcome list counts a test whose `... ok` line has a caught panic's `note: run with ...` stderr note interleaved at its end, rather than refusing the log as one outcome short (merge-queue run 52441519360).

- **Path resolution treats `.` and `..` as lexical components (#986).** A
  crafted image's stored `.`/`..` directory entries no longer redirect
  lookups and subvolume selection, and every CLI write path refuses dot
  components.
- **C ABI release entry points catch panics (#987).** `fs_bcachefs_umount`,
  `fs_bcachefs_dir_close` and `fs_bcachefs_rw_close` record a panic in the
  last error instead of unwinding across the C ABI boundary.
- **Encrypted-extent MAC comparison is constant-time and secrets are
  zeroized (#988).** `MasterKey` and CLI passphrase buffers are wiped after
  use, and the MAC tag comparison checks every stored byte.

### Security

- **Writes validate freespace and superblock-layout geometry before writing.** A free run outside the member's buckets or over superblock metadata, or a layout copy past the device or overlapping another, is refused with the image unchanged, and sector-to-byte conversions are checked.

### Tests

- **The oracle tests follow reference 1.40's measured verdicts.** The key-type
  matrix, smaller-device size, journal-bucket thresholds, printed wording and
  upstream exit statuses are updated with the evidence recorded in
  `docs/clean-room.md`.

## [0.5.0] — 2026-12-15

### Added

- `fs.bcachefs TARGET export --recursive PATH DEST` copies a directory tree
  through rust-fs-core's shared tree transfer, entering subvolumes and
  snapshots as `ls --recursive` does. Every item is reported as completed,
  skipped, refused or failed, and a partial tree exits 1. Existing
  directories are merged into, `--max-depth` bounds the walk, and special
  files are skipped. A file whose data cannot be read fails alone and is
  never published. `--preserve=links` recreates symlinks without following
  them and keeps hard links, a snapshot's files kept apart from the live
  subvolume's. `--preserve=times` sets the stored access and modification
  times. `--verify` reads each staged file back before publication, for
  single files too. Checked against the reference formatter's tree 33
  directories deep and the reference mount's own links and times (#342).

- **`chore prove` runs every Linux task CI runs.** It runs them in order,
  keeps going after a failure, and ends with a verdict naming each task and
  its log. A script test fails when a Linux CI command has no task in it.

- `fs.bcachefs TARGET import [--replace] [--verify] SOURCE PATH` streams a local file or stdin into the image through the shared import: the bytes go to a staged file beside PATH, every commit through the journal, and are published by one rename, which replaces an existing PATH in the same transaction when `--replace` is given. `--verify` reads the staged file back through a fresh open of the image before publishing, and a failed import removes the staged file and leaves PATH as it was.

- `fs.bcachefs TARGET export --preserve=xattrs PATH DEST` carries each
  file's and directory's extended attributes, name and value, to the host,
  for a tree with `--recursive` and for a single file, through
  rust-fs-core's shared attribute capability. An attribute the host cannot
  hold, such as `trusted.*` without privilege, refuses its item by name
  after the contents are published, and the export exits nonzero; nothing
  is dropped. Attributes need a local DEST, so standard output is refused.
  Checked against the attributes the reference mount set and listed on the
  aged image (#442).

- `fs.bcachefs TARGET write --atomic PATH` replaces a file so that a crash leaves either the old file or the new one, never a mix and never no file. It implies `--journal`: the new contents are staged under a temporary name beside PATH and one rename, one journal entry, puts them in place, keeping the old file's mode, owner and extended attributes. A temporary name a crash left is removed by the next `--atomic` write of PATH. Until the rename the temporary file is root's alone (mode 0600), and only a temporary file marked for PATH is ever removed. It refuses with exit 3, writing nothing, a file with several names, a file whose removal does not fit one journal entry or whose data is reflinked, a file with an extended attribute this tool cannot write or a data option of its own, and a temporary name taken by anything else. The new file's modification and change times are the time of the write, its access and creation times are new, and inode flags are not carried over. `write` without `--atomic` still rewrites the file in place, as before.

- **The volume, primitive and file layers on rust-fs-core 0.5's shared
  traits.** `volume::Volume` opens strictly for the file API or for salvage
  alone, and implements `VolumeAPI`, `OpenVolume`, `PrimitiveAPI` and
  `FileAPI`; `salvage::adapter::BcachefsSalvage` implements
  `SalvageAdapter`, decoding compressed extents through `read_encoded`. They
  pass rust-fs-core's conformance helpers on the reference formatter's
  fixtures, every file rebuilt from its candidate's walk byte for byte, on a
  damaged copy, and in the salvage conformance set over an image the kernel
  module wrote and deleted files in. The existing `Filesystem`, `primitive`
  and `salvage` APIs are unchanged.

- An encrypted filesystem's journal entries are verified against their 128-bit MAC and decrypted when read, so the journal of an unclean encrypted image lists and replays as the reference lists it. An entry whose MAC does not verify is not read, and one carrying a plain checksum on an encrypted filesystem is refused.

- Recursive imports with `--preserve=links,times` now retain hard links, symbolic-link targets, and representable access and modification times in bcachefs images.

- `fs.bcachefs TARGET import --recursive SOURCE PATH` copies a local tree through the shared tree import: directories are made or merged, every regular file is staged and published as a single import is, and each item is reported completed, skipped, refused or failed. A name bcachefs cannot store, or that is not UTF-8, and an existing file without `--replace` are reported per item, their siblings still go in, and the import exits nonzero (#440).
- `fs.bcachefs TARGET import --preserve=xattrs SOURCE PATH`, for one file or a tree, sets each host file's and directory's extended attributes, name and value, after its contents are published. A namespace other than `user.*` or `trusted.*`, or a value one key cannot hold, refuses its item by name with a nonzero exit; nothing is dropped (#443).

- **Recursive listings have finite bounds.** `fs.bcachefs ls --recursive`
  (`-R`), also spelled `tree`, walks in byte-sorted depth-first order with
  default depth 64 and 100000 entries. Exact fits succeed; a stopped walk
  retains its report and names the bound or unreadable path with exit 1.
  Symlinks are never followed; subvolume and snapshot roots are marked and
  entered, and repeated inode/snapshot identities are marked and not entered.

- **A primitive layer that reports damage instead of refusing it
  (`fs_bcachefs::primitive`).** It reads every superblock copy, any btree
  node, every node on the device (older versions the live tree no longer
  reaches included) and every journal entry, each with a verdict: valid, bad
  magic, bad checksum, corrupt, unsupported or unreadable. A node with one
  bad bset keeps every key that still decodes, and a torn journal entry is
  listed and its bucket read on past it. Everything takes the source as
  `&dyn BlockRead`, so nothing in it can write.

- **An encrypted filesystem whose master key is stored unsealed is read
  (#272).** Formatted with `--no_passphrase`, it now opens, and every file
  reads: each data extent is authenticated with the 80-bit Poly1305 MAC in
  its crc entry, then decrypted with ChaCha20 under the master key with a
  nonce made from its key's version. An extent whose MAC does not verify is
  refused as a bad checksum naming the MAC. Compressed and partly
  overwritten encrypted extents are refused rather than read (#275), and a
  filesystem whose key a passphrase seals is still refused (#273).

- **Incompressible encrypted extents are read (#356).** On an encrypted
  filesystem formatted with compression, data the writer found
  incompressible is stored with the incompressible compression type; such
  an extent is now authenticated and decrypted with the same nonce an
  uncompressed extent uses, instead of being refused. Compressed (LZ4)
  encrypted extents are still refused (#330).
- **Partly overwritten encrypted extents whose checksum was narrowed are
  read (#331).** When the reference shrinks such an extent's crc entry to
  its live sectors, the entry records how many sectors in they start; the
  keystream and the MAC are now taken from that point instead of the
  extent being refused.

- **An encrypted filesystem's btree nodes are verified and decrypted when
  its master key is stored unsealed (#271).** Each node's records are
  authenticated with their 128-bit Poly1305 MAC and decrypted with ChaCha20
  under the master key from the superblock's crypt field, so every btree of
  a filesystem formatted with `--no_passphrase` reads as the reference
  lister lists it. A node whose MAC does not verify is refused as a bad
  checksum naming the MAC. Opening such a filesystem to read files is still
  refused: its data extents are #272's (#159).

- **Salvage verbs on the primitive layer (`fs_bcachefs::salvage`).**
  `Salvage::open` needs one valid superblock copy and nothing else: no
  strict open, no readable root. It finds every inode in every btree node on
  the device, live or superseded by an older node version; walks a
  candidate's extents, reflinked data included; rebuilds the tree from every
  directory entry found, naming orphans and conflicting parents; reports
  damage; and materializes a file from a plan to a caller's writer, naming
  where every byte came from and reporting what does not decode as missing.
  Encrypted and multi-device volumes are refused by name.

- `fs.bcachefs TARGET export PATH DEST [--replace]` copies a regular file through the shared bounded transfer, reporting its byte count and SHA-256. Local destinations appear only after a complete copy; existing names require `--replace`, and `DEST -` writes raw bytes to stdout. Failed reads preserve existing destinations and remove staging files.

- **Encrypted extents with 128-bit MACs are read (#335).** A filesystem
  formatted with `--wide_macs` now reads: each data extent's full 128-bit
  Poly1305 MAC, the crc entry's low then high checksum word, is verified
  before the extent is decrypted, and a mismatch in either half is refused
  as a bad checksum naming the MAC.

- **`Error::is_state_refusal`** tells the volume's state refusing a change
  to its names (a name not there, a name already taken, a directory that is
  not empty, a name that is not a directory where one is needed) from
  damage and from this crate's limits (#394).

- Read passphrase-sealed filesystems from the Rust API, the C ABI, and the command line.
- Authenticate and decompress LZ4 extents in encrypted filesystems.

- `Writer::largest_journalled_write` and `Writer::unlink_in_steps`.

- `bcachefs.started` in `fs.bcachefs get`, false on a filesystem nothing has started. `Superblock::never_started` is public.

- `fs.bcachefs get [KEY]` reports the shared properties as JSON, or text
  with `--text`; dotted keys select filesystem-specific fields.
- `set KEY VALUE` and `resize SIZE [--force]` answer unsupported operations
  with exit 3 before opening the target, preserving its bytes.

- **`fs.bcachefs read` streams regular files.** `read PATH` writes raw bytes
  to stdout; `read PATH -o FILE` writes `FILE.partial` and renames it on
  success. Existing partial files are refused, and failed extraction
  preserves the destination.

- **`fs.bcachefs write PATH` creates or replaces a regular file.** Input
  comes from stdin or `--from FILE`; `--mode` and `--journal` retain the
  experimental library writer's creation and commit options. `put` is an
  identical alias, including its canonical `write` report.
- Predictable capability, path and input refusals occur before the target
  is opened for writing and use the shared error statuses on stderr.

### Changed

- rust-fs-core is pinned at 0.3.15, the release carrying the shared tree
  transfer (#342).

- **A write into part of an extent cuts it instead of rewriting it
  (#447).** `Writer::write_at`, `append` and `truncate` read, freed and
  wrote again every extent a write overlapped, whole: a 10-byte write into
  a 64-sector extent rewrote all 64 sectors. An uncompressed, checksummed
  extent is now cut as the reference cuts it: its parts outside the write
  keep their data, pointer and checksum entry, with the entry's offset and
  the key's size naming each part, and only the written blocks are stored
  anew. A compressed, unchecksummed or encrypted extent is still rewritten
  whole.

- **An encrypted filesystem's refusal says whether a passphrase seals its
  key (#270).** The superblock's crypt field is read, and opening an
  encrypted filesystem is refused naming its master key as sealed by a
  passphrase or stored unsealed (formatted without one). Encrypted
  filesystems are still not read (#159).

- **`fs.bcachefs stat` reports the shape every `fs.<fs> stat` shares.** The
  shared keys come first, in order: `path`, `inode`, `type`, `mode`, `uid`,
  `gid`, `nlink`, `size`, `allocated_bytes`, then the access, modification,
  change and creation times as signed seconds since the epoch, each with
  its nanoseconds. A symlink adds its `target` and is not followed; a
  non-UTF-8 path is resolved as bytes and adds `path_hex`. The inode's
  snapshot, sectors, named flags, generation and data checksum and
  compression options are under `bcachefs`. The `ino`, `sectors` and
  `atime_ns`/`mtime_ns`/`ctime_ns` keys are gone: `inode`,
  `bcachefs.sectors` and the seconds plus nanoseconds replace them. Every
  field is checked against the reference mount's own lstat and the
  reference lister (#251).

- **`fs.bcachefs`'s namespace verbs exit 4 when the volume's state refuses
  them (#394).** `mkdir`, `rm`, `rmdir`, `mv` and `ln` return `refused`,
  exit 4, with `"code": 4` in the JSON error, for those refusals. They
  returned 1 before. Every other failure keeps its status, as the CLI
  contract has it.
- **Built on rust-fs-core 0.3.17**, for `CliError::refused_by_state`.

- **`fs.bcachefs` reports a missing path with the `not_found` error kind
  (#404).** `ls`, `ls -R`, `stat`, `read`, `export` and
  `export --recursive` given a path that is not there, or one whose parent
  is not there, still exit 1 and now carry `"kind": "not_found"` beside
  `code` and `error` in the JSON error. A script can match that across
  drivers, whatever the message says. The library's `Error::NotFound` is
  that kind, as it is the C ABI's ENOENT. A structure missing at the open,
  where no path is looked up, stays an ordinary failure.
- **Built on rust-fs-core 0.4.2**, for `CliError::not_found`.

- **rust-fs-core 0.5.0.** The family's scripts, workflows and the crate itself
  move to rust-fs-core v0.5.0.

- Data written in a journalled session leaves free, beyond the 32 buckets kept for btree nodes, the buckets a reclaim of the whole journal needs: 25 on 32 KiB journal buckets and 32 KiB nodes with 16 journal buckets.

- **A partial write rewrites only the extents it overlaps (#366).**
  `Writer::write_at`, `append` and `truncate` read the whole file into
  memory, freed every extent and wrote all of it back, so a 10-byte write
  into a large file cost the whole file in memory, I/O and fresh buckets.
  They now read, free and rewrite only the extents the write overlaps, and
  on a truncate down only those from the block the file now ends in;
  every other extent keeps its key, pointer and bucket.
- **A write or truncate past the device's size is written sparsely.** With
  nothing held whole, a one-byte write at 1 TiB or a truncate to 1 TiB on a
  small filesystem succeeds and leaves the range a hole, where it was
  refused (#196).

- `info [KEY]` is identical to `get`: the ordered shared envelope is `fs`,
  `label`, `total_bytes`, `free_bytes`, `block_size`, `dirty`, `bcachefs`.
  Previously top-level `uuid`, `version`, `btree_node_size`, `devices`,
  `encrypted` and `clean` now live under `bcachefs`; an empty label is null.
  Full reports read filesystem trees to count free bucket runs.

- **`cat` is an identical alias of `read`.** Both refuse symlinks with an
  error naming the target, rather than printing the target's text. Directories
  and special files are refused too.

### Fixed

- The checker reports a journal entry whose declared length exceeds its bucket, including stale entries outside the replay window, instead of silently discarding it. This matches the reference checker's `jset_past_bucket_end` verdict for the pinned aged-unclean differential case.

- A rename within one directory whose new name hashes into the run of names ending at the old one no longer leaves the renamed file unreachable: the old name's slot keeps a whiteout. This affected `mv` and the import's publish.

- Recursive exports retain exit status 1 for partial trees when using the shared core 0.5 APIs, while preserving their complete item reports and successful export status.

- The checker reports accounting counters whose merged totals are negative, including totals after journal replay.

- The checker reports nonzero alloc_v4 `stripe_sectors` on supported single-device filesystems.

- **The checker judges the freespace btree against the alloc keys (#163).**
  A freespace run holding a bucket in use, a free bucket that no run holds
  (with no alloc key, or with one of data type free), and a run on a device
  the filesystem does not have were reported clean; the reference checker
  reports each of them. They are now reported as
  `bucket_incorrectly_set_in_freespace_btree`,
  `hole_in_alloc_btree_missing_in_freespace_btree`,
  `bucket_incorrectly_unset_in_freespace_btree` and
  `freespace_entry_for_nonexistent_bucket`. A filesystem with a free bucket
  at generation 16 or more is not judged: how a run's position records
  such a generation has not been observed.
- **The checker reports a backpointer in a bucket with no alloc key
  (#163)**, as `backpointer_for_nonexistent_alloc_key`.

- The checker reports allocation backpointers whose recorded length disagrees with the reachable btree node, including interior roots and leaf children.

- **The checker reports a key on a device the filesystem does not have
  (#163).** An alloc or bucket_gens key filed under another device of a
  one-device filesystem was reported clean, while the reference checker
  stops on it ("pointer to nonexistent device"). It is now reported as
  `pointer_to_nonexistent_device`.

- The checker reports a `set` key in reconcile_work or reconcile_work_phys that no extent waiting on background work stands behind.

- The checker reports a btree's per-snapshot accounting counters when their key count or unpacked byte total disagrees with the keys that btree holds in that snapshot.

- The checker reports `nr_inodes`, `replicas` and `dev_data_type` accounting keys the reference refuses on read, where it called the image clean: a nonzero position byte after the kind's fields (`accounting_key_junk_at_end`), a replicas entry with no devices, more copies required than devices or devices not in increasing order (`accounting_replicas_bad`), and a value of more than three counters, or of none for `nr_inodes` and `replicas` (`accounting_key_counters_bad`).

- The checker reports a backpointer at a nonzero snapshot as `bkey_snapshot_nonzero`, and one whose level is above 4 as `backpointer_level_bad` (#219), where it called the image clean.

- The checker reports `inode_v3` keys the reference refuses on read, where it called the image clean: a string hash type of 4 or more (`inode_str_hash_invalid`), and a fields_start below 6 or past the value's length in u64s (`inode_fields_start_bad`).

- **The checker reports a key at a position, or with value lengths, its
  btree does not allow (#219).** A subvolume not at `0:id` with an id above
  0, a snapshot_tree at offset 0, an accounting key of the `btree` kind with
  bits set below its btree id or at a snapshot, and an xattr whose name and
  value lengths run past its value were reported clean; the reference
  checker refuses each of them. They are now reported as `subvol_pos_bad`,
  `snapshot_tree_pos_bad`, `accounting_key_junk_at_end` and
  `xattr_val_size_too_small`.
- **The checker reports an xattr key in the dirents btree (#219).** The
  reference checker deletes it as an invalid key type for that btree; it is
  now reported as `bkey_invalid_type_for_btree`.

- **The checker reports a key with a size or a snapshot its btree does not
  allow (#219).** An inode, dirent, subvolume, lru, backpointer,
  bucket_gens, snapshot_tree, inode allocation cursor or accounting key
  with a nonzero size, and a subvolume, snapshot, lru, need_discard or
  freespace key at a nonzero snapshot, were reported clean; the reference
  checker refuses each of them. They are now reported as
  `bkey_size_nonzero` and `bkey_snapshot_nonzero`.

- **The checker reports three more key fields the reference refuses
  (#219).** A snapshot key or a subvolume_children key with a size is
  reported as `bkey_size_nonzero`, and a snapshot_tree key at a snapshot
  as `bkey_snapshot_nonzero`, where the image had been called clean.

- The checker reports a snapshot whose subvol flag is set while it names no subvolume, or clear while it names one.

- The checker reports a snapshot tree whose offset is past U32_MAX as `snapshot_tree_pos_bad`.

- The checker reports a subvolume_children entry at `parent:child` whose child is no subvolume, or whose subvolume's `fs_parent` is another parent, as `subvol_children_entry_wrong` (#382), where it called the image clean.

- **The differential run takes its fixtures from a run that produced them
  (#221).** The automatic choice no longer assumes the newest green main run
  carries fixtures; it walks the last 30 and takes the first with an unexpired
  `fixtures` artifact, failing by name when none has one. An explicit
  `fixture_run` still needs its digest and still fails on a mismatch.

- **A torn btree node is refused (#222).** A node whose valid bsets end
  before the sectors its parent's pointer counts as written -- a later bset
  missing, cut short or carrying another node's sequence -- was read as the
  surviving prefix and reported clean. The reader and the checker now refuse
  it as corrupt, as the reference checker does.

- **The three pinned differential disagreements are replayed and asserted
  (#227).** A `replay` dispatch of the differential workflow judges the
  recorded fixture run, keeps only the named cases the reference judged
  without crashing (mutation patch, mutation and verdict, the reference's
  whole output), uploads them, and fails unless each lands in its exact
  class. No case is kept by default.

- **The #230 missing-backpointer case has a pinned replay with the
  reference's own listings.** `fuzz/differential-replay-230.tsv` pins fixture
  run 38680345154 and case `default-55`; a `replay` dispatch with
  `replay_file` set to it keeps the reference's backpointers and extents
  listings and raw `fsck -n` output of the fixture unchanged and mutated, and
  fails unless the case lands in its class and the fixture's unchanged control
  is clean. Clean means exit 0 with nothing printed beyond a clean image's
  lines, since the reference exits 0 under `-n` after a repair. Listings of
  a crash, hang or internal fault are kept as a status only.
- **A replayed missing-backpointer case is corroborated by the reference's
  listings.** The replay, and the new `corroborate` command, fail unless the
  reference's extents listing places the named extent's pointer where its
  backpointers listing has the backpointer in the unchanged image and lacks
  it in the mutated one. For `default-55` the reference lists the backpointer
  moved to another offset, so the finding is not a lookup false positive.

- **Oracle image copies no longer fill the disk (#235).** A test that
  copied a fixture image left the copy behind in a PID-named temp directory.
  Each mutable copy now retains its directory owner until the caller finishes,
  and the test runner removes its private scratch root on success, failure,
  abort or termination. The next run recovers marked roots of dead runs.

- The checker reports `invalid_bkey` when a `logged_op_truncate` key appears in the freespace btree, matching the reference checker's measured verdict.

- **The checker reports a snapshot tree whose master subvolume is in
  another tree.** A snapshot tree naming a subvolume that exists but whose
  snapshot belongs to a different tree is reported rather than passed as
  clean.

- **The checker reports a logged operation in the subvolume_children btree
  (#266).** A logged_op_truncate or logged_op_finsert key there was called
  clean, while the reference checker deletes it as an invalid key type. It
  is now reported as `bkey_invalid_type_for_btree`.

- **The checker reports an inode key in the backpointers btree (#268).** An
  inode_v3 key there was called clean, while the reference checker deletes
  it as an invalid key type. It is now reported as
  `bkey_invalid_type_for_btree`.

- The checker validates key types in all 29 documented btrees against reference-observed allowances, including hash whiteouts in xattrs and the common set and boundary-type controls.
- Wrong-type keys use the common `invalid_bkey` finding code, including previously recognized pairs, and each offender is reported once.

- The C ABI reports inode times before the filesystem time base as signed offsets.

- **The checker reports an inode allocation cursor at a snapshot or off inode 1.** A `logged_ops` `inode_alloc_cursor` key with a snapshot is reported as `bkey_snapshot_nonzero`, and one at an inode other than 1 as `inode_alloc_cursor_inode_bad`, as the reference checker refused both in the nightly differential run.

- **The checker reports a snapshot key in the backpointers btree (#378).** A
  snapshot key there was called clean, while the reference checker refuses
  it as an invalid key. It is now reported as `bkey_invalid_type_for_btree`,
  as an inode key there is (#268).

- The checker judges an inode's has_inode_opts flag by the reference's rule
  (#379): `project`, `nocow` and `inodes_32bit` count as options, and
  `casefold` counts on a directory only.

- **The checker reports a logged_ops accounting key out of step with the
  btree's nodes (#381).** The key holds the btree's node sectors, nodes and
  interior nodes. The reference reports a mismatch as `accounting_mismatch`,
  where this checker called the image clean. It now counts the logged_ops
  nodes (`btree::node_counts`) and reports a mismatch on a cleanly shut down
  filesystem.

- **The checker reports a backpointer on a device the filesystem does not
  have (#383).** A backpointer's position names its device. One moved to
  another device was called clean, while the reference checker reports
  "backpointer for missing device". It is now reported as
  `backpointer_for_missing_device`.

- **The checker names two more things the reference finds (#419, #426).** A
  subvolume with a parent and no `subvolume_children` entry, and a backpointer
  value shorter than 32 bytes.

- **The checker compares two more generations (#427, #471).** A user-data
  backpointer's generation against its pointer's, and an alloc key's generation
  when no `bucket_gens` key covers its bucket, which then counts as 0.
- **The writer records a data extent's generation in its backpointer (#427).**
  It wrote 0 whatever the bucket's generation, so a file in a reused bucket
  disagreed with its backpointer.

- **The checker reports a backpointer its extent does not point at (#433).**
  Where a bucket's backpointers do not add up to its dirty sectors, a backpointer
  naming an extent with no pointer at its sector is `backpointer_to_missing_ptr`,
  as the reference checker reports it.

- **The checker names more keys the reference refuses (#462, #463, #464,
  #470).** A nonzero snapshot on `bucket_gens`, `subvolume_children` and
  `reflink_v` keys, a nonzero size on `need_discard` and `alloc_v4` keys, a
  subvolume or snapshot at offset `U64_MAX`, a snapshot at offset 0, a
  `reflink_v` key at a nonzero inode, a stray offset on `btree` and `snapshot`
  accounting keys, and a `reflink_p` whose index is below its `front_pad`.

- The checker reports a snapshot whose depth disagrees with its parents, whose subvolume does not name it back, or whose child does not exist or names another parent, as the reference checker does.

- Read surviving sectors of partly overwritten incompressible encrypted extents after authenticating the stored data.

- Read surviving sectors of partly overwritten incompressible encrypted extents after authenticating the stored data.

- The checker reports a size on a `set` key in reconcile_work_phys, a snapshot on a compression or per-snapshot accounting key, and a value on a `set` key in accounting, as the reference checker does.
- The checker no longer reports a key of type 50 in the accounting btree, which the reference checker accepts.

- **A negative per-inode accounting total is no longer reported as an
  underflow.** The checker reported `accounting_underflow` on an `inum`
  accounting key whose total was below zero, which the reference checker
  accepts. Other accounting totals are still judged.

- The checker reports a superblock, journal or btree bucket whose alloc key names another data type, or that has no alloc key, as the reference checker does.

- **The checker judges each compression type's accounting counter against the extents (#616).** A counter whose extents, sectors before or sectors after compression differ from what the extents stored with that type add up to was reported clean; the reference checker reports "accounting mismatch for compression", and this checker now reports it as `accounting_mismatch`. A filesystem with an extent of more than one pointer, or a compressed indirect extent, is not judged: how those count has not been observed.

- The checker reports `accounting_mismatch` when a cleanly shut down filesystem's `nr_inodes` counter is not the number of inodes it holds.

- The checker counts the indirect extents a reflink pointer's front and back padding reach when it checks each one's refcount, so it reports the wrong refcount the reference reports after a pad is set.

- The checker reports a `cookie` key at a snapshot in reconcile_scan as `bkey_snapshot_nonzero`, as the reference checker does.

- The structural checker judges an entry whose type is a subvolume as the
  wrong back-reference for the inode that names it, unless the inode is
  that subvolume's root. Before, a `DT_SUBVOL` entry was exempt, so an
  inode whose `bi_dir`/`bi_dir_offset` named one was not judged at all:
  the reference names `inode points to dirent that does not point back`,
  and this checker called the image clean — the data-loss direction. A
  valid entry naming a subvolume names the subvolume's id, never the
  inode that names the entry.

- The checker reports a backpointer moved within its extent's sector, a btree's own accounting key out of step with its nodes for btrees other than logged_ops, and data sectors counted for a snapshot whose keys hold none.

- **A bit set past a btree node's checksum is reported.** A node's checksum field is 16 bytes, and crc32c fills four of them. The checker and the salvage evidence now refuse a node whose field has any other bit set, as the reference checker does (`btree node read error ... checksum error`), instead of calling the image clean.

- The checker reports `inode_has_access_acl_flag_wrong` for an inode whose has-access-ACL flag (bi_flags bit 13) is set while it has no xattr that could be its ACL, as the reference checker does; it had called such an image clean (#772).

- **An alloc key at a snapshot is reported.** The checker now reports an
  `alloc_v4` key whose snapshot field is not zero as `bkey_snapshot_nonzero`,
  as the reference checker does; it used to call such an image clean.

- The checker reports a nonzero size on a `cookie` key in reconcile_scan as `bkey_size_nonzero`, as the reference checker does.

- **The checker reports a `set` key with a value in the dirents btree
  (#775).** A `set` key carries no value, and the reference checker deletes
  one with a value in dirents as an incorrect value size; this checker called
  the image clean. It is now reported as `bkey_val_size_nonzero`. A `set` key
  with no value is judged as before.

- The checker reports an inode whose back-reference names entry `bi_dir_offset` of directory 0 as pointing to a missing directory entry, as the reference checker does.

- The checker reports a subvolume whose root inode names another subvolume in `bi_subvol`, as the reference checker's "subvol root has wrong bi_subvol field" does.

- `rm`, `rmdir`, `mv`, and both forms of `ln` now name legacy SipHash
  (`siphash_old`) when refusing to change a directory that uses it (#867).

- The checker reports alloc keys whose dirty or cached sector counts disagree with the extents, btree nodes, journal and superblock copies their buckets hold.

- The checker reports alloc_v4 keys whose value is shorter than its fixed fields or cannot hold the start and backpointer count encoded in its flags.

- The checker no longer reports a data backpointer's generation in a bucket that has no backpointer at its pointer's generation. The reference checker passes such a bucket, which an earlier version of this crate's writer could leave. A generation beside a backpointer at the pointer's generation is still reported.

- **The checker reports a btree-node backpointer displaced from every reachable node's physical address (#453).** The check requires a reachable target and preserves the reference-accepted header mutations at real node addresses. Missing backpointers are not inferred from this check.

- The checker judges a subvolume root inode's back-reference, which it
  used to call clean: an entry of type `subvol` that names another
  subvolume, instead of the subvolume whose root the inode is, is
  `inode_points_to_wrong_dirent` (#700).

- The checker reports replicas accounting counters that disagree with allocated sectors on clean single-device filesystems.

- The checker reports an `inode_v3` key in the `logged_ops` btree, matching the reference checker on the recorded kernel fixture mutation.

- The checker reports `backpointer_to_missing_ptr` when a written data extent's backpointer value disagrees with its target inode and offset, physical length, btree, level or data type at an already-supported backpointer location.

- **The checker reports damaged inode metadata.** A directory whose size
  is not 0, an inode whose journal sequence is far past the newest the
  journal wrote, and an inode whose sector count is not what its extents
  add up to are reported rather than passed as clean.
- **The checker reports a dirent away from its hash slot.** An entry that
  a lookup from its name's hash slot cannot reach, because an empty slot
  lies between, is reported as a hash table key at the wrong offset;
  entries displaced past a collision or a whiteout stay valid.
- **The checker reports a bucket_gens key with a size.** A bucket_gens
  key whose size is not 0 is reported as `bkey_size_nonzero`, as the
  reference checker refuses it.
- **The checker reports an xattr key in the dirents btree.** Such a key
  is reported as `invalid_bkey`, as the reference checker refuses it.

- The checker reports `inode_pos_inode_nonzero` for an inode_v3 key in the inodes btree with a nonzero inode position, matching the reference checker's observed rejection.

- The checker reports a snapshot whose reserved pad word is nonzero (`snapshot_pad_nonzero`) and a subvolume whose state is unset (`subvol_state_bad`).
- A dirent's type is read from the low five bits of its type byte, so the checker no longer reports entries the reference accepts, and readers take bits 5 and 6 as the reference does.

- **The checker reports a key of a type its btree does not hold.** A key of
  a type the reference checker refuses in the `logged_ops`, `accounting` or
  `reconcile_work_phys` btree is a finding, as the reference checker's
  `invalid bkey` is, rather than passing unchecked.
- **Accepted key types match the recorded reference verdicts.** The three
  judged btrees accept `set` and unnamed type 40, and findings for
  `reconcile_work_phys` identify the tree by name.

- The checker reports an LRU key in the xattrs btree, matching the reference checker's observed rejection.

- The checker judges non-live subvolumes against roots, dirents, live snapshots, snapshot-tree masters and subvolume-children entries, while accepting an unreferenced deleted subvolume (#507).

- The checker reports a replicas accounting key holding sectors on a device the filesystem lacks (`insufficient_devices_to_start`, `accounting_to_invalid_device`), or not in the superblock's replicas when its data type must be (`accounting_replicas_not_marked`).
- The checker reports a replicas accounting key holding sectors of an unknown data type (`accounting_mismatch`).
- The checker reports a replicas accounting key requiring all of several devices (`accounting_replicas_bad`).

- The checker names a snapshot value shorter than 24 bytes or a subvolume value shorter than 16 bytes as `bkey_val_size_too_small`, including its position and sizes.

- The checker reports `snapshot_pos_bad` for a snapshot key with a nonzero inode position, matching the reference checker's observed rejection.

- **The checker reports damaged snapshot links.** A snapshot tree whose
  master subvolume is missing, a snapshot naming a tree that is missing or
  whose root is not the root its parents lead to, a parent cycle, and a
  skiplist entry naming neither the snapshot nor one of its ancestors are
  reported rather than passed as clean.

- The checker reports `snapshot_tree_pos_bad` for a snapshot-tree key with a nonzero inode position, matching the reference checker's observed rejection.

- The checker reports a snapshot's state word and a subvolume's state and pad words as the reference does (`snapshot_state_bad`, `snapshot_state_bitflip`, `subvol_state_bad`, `subvol_state_bitflip`, `subvol_state_invalid`, `subvol_pad_nonzero`).
- The checker reports a snapshot in a state at odds with its subvolume, its children or the keys accounted to it (`snapshot_deleted_but_subvol_live`, `snapshot_deleted_has_live_children`, `snapshot_deleted_but_has_data`).
- The checker no longer reports an unset subvolume state below format version 1.39, where the reference has no finding for it.

- **The superblock-copy check reads optional fields only from the copy it
  selects.** The checker validates optional superblock fields only in the
  checksum-valid copy chosen by sequence number, as the reference checker
  does. Malformed fields in an unused copy no longer produce a false
  superblock-copy finding, and malformed fields in the selected copy are
  reported instead of falling back to an older copy. Unreadable headers and
  bad checksums are still reported.

- The checker reports `bkey_size_nonzero` for an xattr key in the xattrs btree whose size field is nonzero.

- **Every `fs.bcachefs` verb uses the filesystem device offset.** Global
  `--offset BYTES` selects the filesystem inside an image or device for reads,
  experimental writes and read-only preflight checks. Malformed offsets
  return the shared exit-2 error.

- **This crate can be depended on by git revision.** `rust-fs-core` is taken
  from crates.io by version (`0.5`) instead of a path to a sibling checkout,
  which made a git dependency on this repository fail to resolve. Local
  development against an unreleased `rust-fs-core` overrides it in an
  untracked `.cargo/config.toml`.

- **The last ChaCha20 counter block can be read (#318).** A valid request
  ending in block `0xffff_ffff` no longer fails with an out-of-range error.
  Requests extending beyond the 32-bit counter are still refused before
  changing the input.

- The checker reads the btree of a per-snapshot accounting counter as the 32-bit field it is, and reports `accounting_mismatch` for a counter whose btree id names no btree, as the reference does for "btree=(unknown btree 65536)". It used to read one byte of the field and compare the counter with another btree's keys.

- The checker reports an extent whose data checksum type is not the one its `data_checksum` option asks for, and which records no reconcile work, as `extent_io_opts_not_set`, as the reference checker does.

- Extent pointer flag values 2 and 6 no longer produce a cached-pointer refusal when the reference checker accepts them; combined unwritten flags still read as zeros. Cached pointers, stale generations and missing allocation keys remain refused.

- **Unpacked keys' versions are read as the reference lister prints them.**
  The 12 version bytes are read as version_lo (u64) then version_hi (u32);
  they were read the other way round, so every unpacked extent key of an
  encrypted, compressed image reported version 0 and its extent nonce was
  wrong. Keys the writer makes keep the bytes they had.

- Equal-sequence superblock copies are selected in read order, with the later valid copy winning, avoiding false fragmentation LRU findings after a primary-only bucket-size change (#247).

- The checker reports a partly filled bucket's fragmentation LRU entry when it is stored under another LRU ID.

- `fsck.bcachefs --help` names the allocation, accounting and backpointer checks it makes, and says what it leaves out, instead of saying none of them is checked.

- The fuzz-decoder tests print their progress on the same stream libtest writes
  its own lines to, so the CI runner cannot splice the two: `test … ...` goes to
  stdout, and the progress line went to stderr, where the runner's merge of the
  two streams produced `test every_inode_seed_round_trips_byte_for_byte ...
  replaying oksuperblock` and `/test every_key_seed_decodes_as_its_kind ...
  crc64ok` in run 49267836615. Two of the eight outcomes were unreadable, and
  the unit tier refused the log with `ran 8 tests but 6 outcomes were found`.

- The fuzz-decoder replay progress is written once, starting on a line of its
  own. With `--nocapture` the progress and libtest's verdict share one stream,
  and libtest writes ` ... ` and `ok` as separate calls, so a progress line
  printed between them landed inside the verdict: run 49362596907 read `test
  every_key_seed_decodes_as_its_kind ... okreplaying superblock/crc64`, the
  tier no longer found that outcome at the end of its line, and the `unit (no
  tools, no fixtures)` job refused the log with `tests/fuzz_decoders.rs ran 8
  tests but 7 outcomes were found`.

- A journal reclaim by a writer that did not take the buckets the journal's entries hold no longer writes a btree node over a file's data, and no longer fails with `bucket N is free and has an alloc key`.
- A journal reclaim changes only free buckets until the one superblock write that ends it, so a reclaim that stops part way leaves the journal to replay, and its writer commits nothing more. It used to mark the filesystem clean with only some of the keys in their nodes, which lost the rest.
- A journalled session reclaims its journal before its entries take the last quarter of the journal's buckets, at least two, because a replay needs journal space of its own.
- `fs.bcachefs import` of a file larger than one journal entry holds succeeds: it commits in runs that fit one entry.
- A failed `fs.bcachefs import` removes a staged file of any size, over as many commits as that needs.
- Buckets freed by removing a large amount of data are made free over as many commits as they need, where one commit was refused as too large for a journal entry.

- The checker reports an inline_data key in the extents btree whose size is greater than its offset, as the reference checker does.

- The differential judge correlates the exact retained extent-checksum disagreement with independently captured reference FUSE reads. Physical image, patch, case, artifact and reference-version bindings are checked, with negative controls; other disagreements and the checksum validation remain unchanged.

- The checker accepts inode_v3 values with bytes after the declared fields when the reference checker does (#435).

- The job memory sampler's `start` removes the previous sampler's pid file
  before it starts its own. The wait for the file to appear therefore waits
  for the sampler it had just made; before, a start after another one returned
  at once on the old file, and `report` then stopped the pid written there — a
  dead process, or, once the kernel reused the number, one that was not the
  sampler — while the sampler this job had started kept running. The family's
  `rust-fs-xfs` run 48951861375 measured it as "the sampler N outlived the
  report" ten seconds after the report, on a pull request that changed nothing
  in the sampler. The check also reads the process state now: a killed process
  answers `kill -0` until its parent reaps it, and a reused number answers for
  a process that is not the sampler, so `ps` decides and `kill -0` stays the
  fallback for a host with no `ps`.

- Journal surveys report entries whose lengths overrun their bucket as corrupt and recover readable entries later in the same bucket.

- Positioned writes retain unaffected file extents and write only the covered range; journalled replacements and removals that exceed one entry refuse before changing the visible file.
- Journal reclaim records a btree root created during the current session, so repeated imports continue after the journal fills.

- The checker rejects `logged_op_truncate` keys in `logged_ops` whose value is shorter than 24 bytes.

- The checker recognises an image the reference formatter left to its first start, at a format version below the one it starts itself, and judges its superblock instead of reporting a `journal` problem. A superblock with damage the reference reports is reported under the reference's error names, and one that records a start is still read as a started filesystem.

- The read tools say what an image is that the reference formatter left to its first start, in place of `not implemented: no journal_v2 field`. `get` reports its superblock, with the new `bcachefs.started` false and `free_bytes` null, since nothing records free space until a start. A verb that needs a directory, and a write verb, refuses with exit 4, saying the filesystem has not been started, and the C ABI's mount refuses with `ENOTSUP`, as the reference holds no directory on such an image until a start makes one.

- The CI test outcome list counts parallel tests whose verdicts appear on
  separate lines and uses libtest's failure summary to identify which tests failed.

- A test whose own output starts on the line after its name is counted. libtest
  prints `test NAME ...` and ends the line there when the output begins below
  it, and the reader only recognised a pending test when a space followed the
  dots, so one test was never pending and the count then refused the log: run
  49255070937 failed the `unit (no tools, no fixtures)` job with
  `tmp/logs/unit.log: unittests src/lib.rs ran 181 tests but 180 outcomes were
  found`, the missing test being
  `journal::encrypted_tests::an_encrypted_entry_without_a_key_is_refused`.

- The checker reports a nonzero size on a `set` key in reconcile_work as `bkey_size_nonzero`, as the reference checker does.

- The test scratch supervisor reports the child's own exit status when a forwarded signal interrupts its wait and the child exits before its liveness probe.

- The checker reports a snapshot claimed by two subvolumes that are not deleted, as `snapshot_claimed_twice`, as the reference checker does.

- The checker reports an extent key whose inode exists only in an ancestor snapshot.

- **A sparse file keeps its holes when it is written inside or cut short
  (#156).** `Writer::write_at` and `Writer::truncate` rewrite a file whole,
  and they read its holes as zeros and stored those zeros back, so one write
  anywhere in a sparse file allocated every hole it had. Now only the blocks
  that held something, and the blocks a write covers, are rewritten; the
  holes have no extent and still read as zeros.

- **The checker reports a stale backpointer on a filesystem not shut down cleanly, and passes one in a bucket the reference checker passes (#563).** A backpointer that names an extent none of whose pointers land on its sector was judged only on a filesystem shut down cleanly, so an image last written through the reference's mount was called clean where the reference checker reports `backpointer_to_missing_ptr`. Such a backpointer is now judged either way. In both cases, and as the reference checker does, a bucket is passed when none of its backpointers is at its generation, and a journal or superblock bucket is passed.

- The checker reports the superblock damage the reference refuses on a started filesystem, which it used to call clean: a bad `block_size`, `version` or minimum, `offset`, user UUID, `time_precision`, unknown feature bit, layout, member or option out of range. The problem is named under the reference's `invalid_sb_*` errors, and nothing past such a superblock is read.

- The checker reports started superblocks that lack journal metadata or request more metadata replicas than the available devices.

- **A write past a file's end leaves the gap a hole (#156).** `Writer::write_at`
  stored the range between a file's old end and a write that starts a block or
  more past it as allocated zeros, because the file was rewritten whole. Now
  only the old data's blocks and the blocks the write covers are allocated,
  and the gap reads as zeros because nothing is stored there, as after a
  truncate up.

- Write-study cleanup no longer waits again for an interrupted tool and bounds FUSE termination before unmounting. Its lifecycle guard shares progress-aware waits and signal reset helpers with the fixture guard, tolerates slow tools and inherited ignored signals, and diagnoses stalled or leaking supervisors by case.

- `fs.bcachefs mkdir`, `rm`, `rmdir`, `mv`, `ln`, `chmod`, `chown`, `setfattr` and `rmfattr` carry examples in their `--help` and generated man pages, as every other subcommand does.

- The writer refuses an inode allocation cursor at `u64::MAX` instead of overflowing while advancing it.

- **Writes preserve the selected superblock copy (#250).** When a newer
  backup is authoritative, or the primary is unreadable, the writer uses
  that backup's bytes for root updates and every rewritten copy instead of
  reverting to the primary's metadata.

- **A snapshot tree whose root snapshot is missing or belongs to another
  tree is reported (#267).** The checker accepted such a tree; the
  reference refuses it as pointing to a missing or incorrect snapshot. It
  is now named as `snapshot_tree_to_bad_root_snapshot`.

- The checker no longer reports a missing need_discard key where the reference
  checker accepts a whiteout, an error key or an unnamed type-40 key (#743). A
  deleted key is still reported.

- **A write refused for space is the volume's state refusing it.** The write
  verbs and `import` exit 4 with the writer's own words when too few buckets
  are free, not exit 3 with "not implemented".

## [0.4.2] — 2026-10-14

### Added

- **Preallocated space reads as zeros (#158).** An extent whose pointer is
  marked unwritten, which the reference kernel module makes when a MiB is
  preallocated with `fallocate` in a `nocow` file, used to make the whole
  file unreadable; it now reads as zeros over its range, as the reference
  reads it, and the checker accepts it. The flag was observed rather than
  guessed: the kernel oracle builds a fifth image for it, and
  `tests/oracle_unwritten.rs` reads both a `nocow` and an ordinary
  preallocated file back as their 4 KiB in a MiB of zeros. A pointer with
  any other flag (S1's cached pointers, never observed) is still refused.

### Fixed

- **One damaged alloc node no longer makes every file unreadable.** Every
  data read checked its pointer's generation against the bucket's alloc
  key, so a torn alloc node failed every file though the data and its
  checksums were intact. When the alloc btree cannot be read, the
  generation now comes from the bucket_gens btree, and when that has none
  either, the extent's own data checksum stands in; an extent with no
  checksum is still refused (#167).

- **The checker judges allocation information only on a filesystem shut
  down cleanly (#163).** After an unclean shutdown the allocation btrees
  can lag the rest of the filesystem, as the reference leaves them in its
  own crash images (a bucket's generation in bucket_gens one ahead of its
  alloc key), and the reference rebuilds them in recovery. The checks of
  bucket_gens, backpointers, data types, the fragmentation lru,
  need_discard and accounting reported such an image as damaged; they are
  now made only when the filesystem was shut down cleanly.

- **The checker reports more allocation damage (#163): a data bucket of
  the wrong type, a fragmentation lru, need_discard btree or device
  accounting out of step with the buckets, and a missing backpointer of a
  piece of a checksummed region.** Each bucket holding a written data extent, or an indirect
  extent's data, must be a user bucket in its alloc key; one that is not,
  or that has no alloc key, is reported as `alloc_key_data_type_wrong`. On
  a single-device filesystem each partly filled user or btree bucket must
  have its fragmentation lru entry, as the reference checker requires (one
  without is `missing_fragmentation_lru_entry`, an entry no bucket's fill
  gives is `incorrect_lru_entry`), and each bucket waiting for discard its
  need_discard key (`missing_need_discard_entry`, and
  `incorrect_need_discard_entry` for a key no such bucket gives), and the
  device's accounting of each data type must be what its alloc keys add
  up to (`accounting_mismatch`, the reference checker's words). A piece
  of an uncompressed checksummed region, which the reference leaves where
  it overwrote part of a file, must have its backpointer at its region's
  sector plus its offset, and is reported as `missing_backpointer` without
  it.

- **The checker reads the allocation btrees' bucket generations (#163).**
  A bucket whose generation in `bucket_gens` is not the one its alloc key
  holds is reported as `incorrect_gen_in_bucket_gens`, as the reference's
  checker reports "incorrect gen in bucket_gens". The checker judged no
  allocation btree before.

- **The checker reports a data extent with no backpointer (#163).** Each
  data extent written whole, not unwritten and not a piece of a checksummed
  region, must have its backpointer at its device sector, as the reference
  checker requires ("missing backpointer"); one without is reported as
  `missing_backpointer`, naming the extent.

- **The checker finds xattr, back-reference and options-flag damage
  (#163).** `check::check` and `fsck.bcachefs` now report an xattr whose
  inode is gone (`key_in_missing_inode`), an xattr its name's hash slot
  cannot reach (`hash_table_key_wrong_offset`), an inode whose
  back-reference names no entry or another inode's
  (`inode_points_to_missing_dirent`, `inode_points_to_wrong_dirent`), and an
  inode whose has-options flag disagrees with its option fields
  (`inode_has_inode_opts_flag_wrong`). The reference checker found each of
  these on images where this one reported nothing.

- **A crafted reservation, whiteout or extent size no longer aborts the
  process.** A reservation or whiteout read as zeros through a buffer as
  large as its key, and an extent with no checksum entry was read into a
  buffer as large as the extent, both before anything bounded them; a key
  claiming up to 2 TiB aborted the process. Reservations and whiteouts now
  zero only the bytes a read asked for, and an extent whose stored sectors
  run past the end of the device is refused as corrupt (#151).

- **A create, link, rename or removal reads only its name's run of dirent
  hash slots.** Finding a name's slot read every dirents key of the directory
  from the name's hash on, so in a large directory one create could read
  most of its dirents nodes; it now stops at the first offset its run
  skips (#191).

- **A write or truncate past the device's size no longer aborts the
  process.** The writer rewrites a file whole and held the new size in
  memory before checking it, so a truncate to 1 TiB, or a one-byte write
  at 1 TiB, asked for a terabyte and aborted the caller, C ABI hosts
  included. A new size larger than the device is now refused before
  anything is allocated (#156).

- **A btree node is checked against the pointer that leads to it.** The
  reader believed what a node's header said about itself, so a node naming
  another btree or another level, or starting or ending somewhere its
  pointer does not, fed its keys into the wrong place. Such a node is now
  refused, as is a key format whose fields unpack past their width and a
  bset whose keys are out of order, both of which wrapped or re-sorted keys
  silently (#162).

- **Unlinking a reflinked file reads its run of indirect extents, not the
  rest of the reflink btree (#193).** Dropping a `reflink_p`'s references
  collected every reflink key from the pointer's start to the end of the
  btree before it looked at any of them, so its cost grew with the reflink
  btree rather than with the file. It now reads through a cursor and stops
  at the run's end or at its first gap.

- **Removing a directory reads up to its first entry, not all of them.**
  The check that a directory is empty read every dirents key it held, so
  refusing to remove a large one read its every leaf; it now stops at the
  first live entry (#193).

- **A superblock root that will not read is replaced by the journal's
  (#166).** The journal records every btree root again, and on every clean
  fixture it records the same roots as the superblock's clean field. The
  reference opened images whose clean-field root had been damaged, and so
  does this reader now: when a root's key does not decode, its node does not
  read, or the node belongs to another btree or level, `Filesystem::open`
  and the checker read the filesystem through its journal, as after an
  unclean shutdown, instead of refusing it or failing that btree.

- **A damaged journal entry outside the replay window no longer makes the
  filesystem unreadable.** The journal is a ring, and entries older than
  the window are stale writes recovery never reads, but the reader parsed
  every entry and refused the filesystem over one damaged anywhere. Damage
  older than the window, or newer than its last flush, is now passed over;
  damage inside the window is still refused (#165).

- **The CLI tarball and the static library carry their crates' licence
  notices.** Both link nineteen crates under MIT, Apache-2.0, Zlib and
  0BSD, and carried only this repository's `LICENSE`. They now ship
  `THIRD-PARTY-LICENSES.md` beside it, generated from `cargo metadata` by
  `scripts/third-party-notices.py`, and `chore lint` fails when a shipped
  crate has no notice there (#155).

- **Truncating a file up leaves the new range a hole (#156).** A truncate
  up rewrote the file with the added range as allocated zeros, so an
  empty file truncated to 1 MiB took a MiB of buckets, and a sparse file
  lost its holes. Only the file's last block is rewritten now, zero-filled
  past the old end, and the size set; the added range has no extent and
  reads as zeros. A write past the end still writes the gap as zeros.

- **A file held by pieces of checksummed regions can be rewritten
  (#169).** Where the reference overwrites part of a file, it leaves
  extents whose checksum entry covers more than they do, and the writer
  refused to free them ("freeing part of a checksummed extent is not
  implemented"), so any write, truncate or unlink of such a file failed.
  A piece of an uncompressed region is now freed as the reference counts
  it: its live sectors from its bucket, and its backpointer at the
  region's sector plus its offset. A piece of a compressed region, which
  no image has shown, is still refused.

- **A write to a file with preallocated space keeps that space reading as
  zeros (#207).** The writer rewrites a file whole from what it reads of
  it, and it read an unwritten extent's device sectors as the file's data,
  so any `write_at`, `append` or `truncate` on such a file stored whatever
  the device held there, a deleted file's bytes on a reused bucket. Those
  ranges are now zeros, as the reader reads them.

- **A reflinked file can be written (#169).** `write_at`, `append` and
  `truncate` refused a file whose data is shared through a `reflink_p`
  ("extent key type 15 cannot be rewritten"), so a cloned file could not be
  modified at all. The rewrite now reads the shared data and copies it into
  extents of the file's own, dropping one reference to each indirect
  extent; the last reference frees it, as an unlink does.

- **Setting an xattr reads its run of slots, not the rest of the table.**
  The probe for an xattr's slot read every xattr key of the inode from the
  name's hash onwards, so on an inode with many xattrs one set read most of
  its table; it now stops at the first slot its run skips (#193).

## [0.4.1] — 2026-10-12

### Fixed

- **A file whose inode claims an impossible size is refused instead of
  taking down the process.** Reading a file sized its buffer from the
  inode's size before reading anything: past `isize::MAX` that panicked, and
  past what memory holds the allocation failed and Rust aborted, which no
  caller and no C ABI guard can catch. A whole-file read now refuses a file
  that claims more than its device holds (it can only be mostly holes; read
  it in ranges), the buffer is reserved fallibly, and `fs_bcachefs_readlink`
  refuses a symlink target over 4096 bytes; the writer's partial writes are
  bounded the same way (#149).

- **A write refused for space leaves the file as it was.** A commit writes
  each btree's change to disk as it goes, and data could take a filesystem's
  last free buckets: a later node split then found none, and a write that
  returned an error had already changed the file (on `block4k`, the last
  byte of a 10-byte file). Data now leaves 32 buckets free for btree nodes,
  so a write that would need them is refused before anything is written
  (#168).

## [0.4.0] — 2026-10-12

### Added

- **The C ABI writes through an fs_core device** (#188):
  `fs_bcachefs_mount_rw_with_fs_core_device` opens a write handle on a
  file, a slice or host callbacks, as `fs_bcachefs_mount_with_fs_core_device`
  does for reading; a device that cannot be written is refused at open
  with EROFS.
- **Every C ABI failure names its errno** (#188): `fs_bcachefs_last_errno`
  gives the errno of the thread's most recent failed call, read or write:
  ENOENT for a path that is not there, EINVAL for a readlink of what is not
  a symlink, ERANGE for a buffer too small, ENOATTR (ENODATA on Linux) for
  a missing extended attribute, and the writes' own.
- **Inode times are read through the C ABI** (#188):
  `fs_bcachefs_stat_times` gives a path's access, modification and change
  times as seconds and nanoseconds since the epoch.
- **Capacity and free space are reported** (#188): `fs_bcachefs_statfs`
  and `Filesystem::usage` give the member's buckets and the freespace
  btree's runs in bytes, as the reference tools count them.

- **The C ABI writes, behind the `write` feature** (#103):
  `fs_bcachefs_mount_rw` and entry points for create, mkdir, unlink, rmdir,
  rename, symlink, link, write_file, chmod, chown, setxattr and
  removexattr, by absolute path, each committed in place; failures come
  back as negative errnos (`include/fs_bcachefs.h`).
- **Per-file options are read** (#81): `Inode::option` gives a file's
  data checksum, compression, background compression and replicas as the
  reference tool names them, including options inherited from its
  directory; `Inode::options` keeps the stored fields. `Inode` gains a
  public field, so the minor version moves to 0.4.

- **Subvolumes and snapshots are read** (#12): `Filesystem::resolve` turns
  a path into a `Node` (an inode number and the snapshot it is read at),
  entering each subvolume on the way, and `inode_at`, `readdir_at`,
  `read_at`, `read_range_at` and `xattrs_at` read it as that snapshot sees
  it. The plain calls read the root subvolume; `lookup` refuses a path into
  another, whose inode numbers repeat in its snapshots.
- **Reflinked files are read** (#7): a `reflink_p` is followed into the
  reflink btree, laid out as the reference kernel module writes it. The
  kernel oracle clones a file with FICLONE and both read back as its mount
  reported.
- **Journal reclaim** (#113): when a journalled session's journal is full,
  everything it holds is written into the btree nodes in place, its
  accounting deltas summed, the superblock is marked clean at the newest
  sequence, and the session goes on in a fresh journal window, instead of
  refusing the write.
- **Buckets a writer frees are used again in the same session** (#132): a
  write that allocates first returns buckets emptied by earlier commits to
  the free pool, as the reference kernel module does, so a long session on
  a small image no longer runs out of space.
- **Data is written on every data checksum and on compressed
  filesystems** (#105): crc64 and xxhash in a crc64 entry, none as a bare
  pointer, as the formatter's fixtures store them; on a filesystem
  formatted with lz4 or zstd each piece is compressed (lz4 as a bare
  block, zstd length-prefixed) and stored so when that saves a block, or
  stored as it is and marked incompressible, as the reference stores data
  it cannot compress. On a gzip filesystem data is stored as
  incompressible: the reference mount crashed reading this writer's raw
  deflate (open question 20).
- **`Writer::write_at`, `append` and `truncate`** (#102): a write into
  part of a file, an append, and a truncation to any size. The file's
  contents are read (compressed and checksummed extents included, through
  the reader's own extent decoding), changed, and rewritten whole, laid
  out as `write_file` lays it out.
- **A read-only spike of a clean-room bcachefs reader.** The superblock is
  parsed and checksummed; btree nodes are read, checksummed and walked;
  inodes, directory entries and extents are decoded; files read back byte
  for byte, with crc32c, crc64 and xxhash data checksums and lz4, zstd and
  gzip compression. Every structure is compared with the reference tools'
  view of eight fixture sets.
- **A C ABI** (`fs_bcachefs_mount`, `_stat`, `_readdir`, `_read_file`,
  `_umount`) and the `fs.bcachefs` tool (`info`, `ls`, `cat`).
- **Fuzzing the way the family does it.** Seven `cargo-fuzz` targets
  (superblock, btree node, journal entry, key values, inode_v3 with a
  decode-encode round trip, extent entries, the LZ4 block decoder) share
  their drivers with the gate, `tests/fuzz_decoders.rs`, which replays and
  mutates the corpus on every pull request with hang detection and a
  case floor. Checksums are re-stamped by the harness so the decoders
  behind them are reached: the `fuzzing` cargo feature that switched
  verification off in the library is gone, which removes a cargo feature
  and so moves the minor version to 0.3. `scripts/make-fuzz-corpus.sh`
  (`chore fuzz:corpus`) cuts the seeds from the fixtures and keeps
  committed reproducers; `chore test:scripts` tests both scripts.
- **Fixtures made by the reference formatter in the Linux test VM**, each with
  a JSON record of what the reference tools say is in it.
- **docs/clean-room.md**, the provenance of every fact about the format,
  the licence position on the specification it was learned from, and the
  open questions.
- **A licence gate**: `chore lint` runs `cargo deny check licenses` against
  `deny.toml`, which allows permissive licences only; CI installs cargo-deny
  for it.
- **Journal replay, in memory**: a filesystem that was not cleanly unmounted
  is read through its journal (`journal::read_entries`, `journal::replay`,
  `btree::walk_replayed`), as the reference sees it after its own replay,
  without writing to the device.
- **Extended attributes** (`Filesystem::xattrs`, `xattr::Xattr`): the
  user and trusted namespaces, read through a journal replay too.
- **`fs.bcachefs stat` and `tree`**: one path's inode (number, type, mode,
  owner, links, size, sectors, times) and every path under a directory.
- **C ABI**: `fs_bcachefs_last_error`, `_mount_with_fs_core_device`,
  `_get_volume_info`, `_stat_ino`, a directory iterator (`_dir_open`,
  `_dir_next`, `_dir_close`), `_readlink`, `_listxattr` and `_getxattr`.
- **`fsck.bcachefs`, check-only** (`check::check`): btree nodes, key order,
  directory entries, link counts, extents and data checksums; fsck(8) exit
  status. Never writes.
- **Writing, behind the `write` feature (off by default)**:
  `write::Writer` appends bsets to btree nodes and carries their length to
  the superblock, and `Writer::create_file` creates a small (inline) file in
  an existing directory; `mkdir`, `unlink`, `rmdir`, `rename` and
  `write_file` (whole inline contents) follow, and files larger than
  inline data are written into allocated buckets with every alloc,
  freespace, backpointer, lru and accounting key the reference writes;
  unlinking or rewriting them frees their buckets for discard; and
  `Writer::journal_commits` commits each operation as a journal entry the
  reference replays, so an interrupted write is recovered whole or not at
  all; `symlink`, `link`, `set_attributes`, `set_xattr` and
  `remove_xattr` round it out. Full btree nodes are rewritten or split into
  fresh buckets. `Writer::open_journalled` continues a journal left for
  replay, and `fs.bcachefs` carries the write verbs (`put`, `mkdir`, `rm`,
  `rmdir`, `mv`, `ln`, `chmod`, `chown`, `setfattr`, `rmfattr`), marked
  experimental, with `--journal`. Every image it writes in the tests passes the
  reference checker and reads back through the reference implementation.
- **`Filesystem::read_range`** (#57): a window of a file, reading only the
  extents that cover it; `fs_bcachefs_read_file` uses it, so a C consumer
  reading a file in pieces no longer decodes the whole file per piece.
- **Encoders**: `inode::InodeV3Raw`, `inode::varint_encode`,
  `Dirent::encode_value`, `inode::dirent_hash` and `siphash::siphash24`.
- **Inline data**: small files a mounted filesystem stores inside the
  extents btree read back byte for byte.
- **An aged fixture**, mounted and aged by the reference implementation in
  the test VM, with hard links, renames, deletions, overwrites, sparse and
  fragmented files; every file and listing is compared with the mount's view.

- **Encrypted and multi-device filesystems are refused by name**
  (`Superblock::is_encrypted`), and `fs.bcachefs info` reports `encrypted`
  and `clean`.

### Changed

- **The writer's lookups read only the nodes on a key's path** (#108): an
  inode, a dirent slot, an inode's extents and a directory's entries go
  through `btree::Cursor`, with a journalled session's replay laid over the
  nodes, instead of a walk of the whole btree. `Writer::device` gives the
  device back.
- **Lookups, listings and reads go through a lazy btree cursor**
  (`btree::Cursor`): nothing but the superblock is loaded at open, and a
  lookup reads only the nodes on its path; a name is found at its hash.
  `Filesystem::inode` and `Filesystem::readdir` return owned values, and
  `Inode` carries `hash_seed`: the minor version moves to 0.2.
- **The crate describes itself as read-only by default with an optional
  `write` feature**, rather than read-only outright.
- **The test VM deletes the reference tools' source tree** as soon as their
  binary is installed, so nothing in the guest can open it by accident.

### Fixed

- **The C ABI's errnos are the platform's numbers** (#188): the writes
  returned Linux's numbers everywhere, so on macOS a non-empty `rmdir` came
  back as -39 rather than -ENOTEMPTY (66), and ENOTSUP as -95 rather than
  45.

- **The checker reports an extent far past the end of its file.** It
  compared an extent's start with its file's size in bytes, and a start 2^55
  sectors in overflowed: a panic with overflow checks on, and in a release
  build a wrap to 0 that judged the extent inside the file. It compares in
  sectors now (#150).

- **Removing a file removes its extended attributes.** Unlinking a file's
  last name, removing a directory, or renaming over a file deleted the inode
  and freed its data but left its xattr keys behind, which the reference
  checker reports as `key_in_missing_inode`. They go in the same transaction
  as the inode now (#161).

- **The writer honours per-file options** (#142): data is checksummed and
  compressed as the file's `data_checksum` and `compression` say, the
  filesystem's where the file has none, and a new inode takes its
  directory's options, stored but not marked set, with the has-options
  flag, as the reference kernel module's own file there does.
- **Data on a gzip filesystem is written gzip-compressed** (#141): as a
  raw deflate stream, the framing the reference kernel module uses. The
  kernel oracle has this crate's tools write a gzip file, and the module
  reads it back byte for byte; it was stored as incompressible since open
  question 20.
- **The writer frees reflinked data** (#140): unlinking or truncating a
  file drops one reference from each indirect extent its `reflink_p`
  covers, and the last reference deletes the indirect extent and frees its
  data, counted at inode 0 as the reference counts shared data. A pointer
  to nothing is refused as corrupt.
- **The checker judges snapshots and follows reflinks** (#139): entries,
  inodes and link counts are checked as each subvolume sees them through
  its snapshot's chain, an entry naming a subvolume is checked against the
  subvolumes btree, and every `reflink_p` against the reflink btree: its
  range is covered, each indirect extent's refcount matches the pointers
  into it, and its data is checked. Every image the reference kernel module
  made is clean to it, as it is to the reference checker.
- **The writer refuses a filesystem whose root subvolume is snapshotted**
  (#138): its keys are at snapshot u32::MAX, which such a root shares with
  its snapshot, so a write there changed the snapshot too. The kernel
  oracle makes such a filesystem (`kernel-rootsnap.img`).
- **Nodes smaller than their bucket are written** (#109): a new node takes
  a bucket of its own and leaves the rest unused, as the accounting already
  recorded; the 4096-byte-block, 32 KiB-node geometry is now tested to
  split and grow.
- **A non-ASCII name in a casefolded directory is found in any case**
  (#111): names fold by Unicode full case folding after canonical
  decomposition, then NFD (`inode::casefold`), checked against every
  folded name the reference stored in the `casefold` set. The tables come
  from the `caseless` and `unicode-normalization` crates (MIT, MIT OR
  Apache-2.0).
- **Xattrs are written on crc32c-hashed inodes and when their slot is
  taken** (#106): the writer probes along the hash run and reuses
  whiteouts, as for dirents, and a removal inside a run leaves a
  `hash_whiteout`. The crc32c xattr slot is the dirents' crc32c hash over
  the namespace byte and the name, as the write study's `xcollide` images
  show.
- **rename replaces an existing file and moves a directory to another
  directory** (#104), as the write study shows the reference does: the
  replaced inode and its extents are deleted unless another name links it,
  the dirent keeps its slot, and the parents' `bi_nlink` follows the moved
  directory. A directory cannot move below itself; renaming over a
  directory is still refused.
- **A create no longer fails when the inode allocation cursor names a
  number in use** (#107): the writer takes the next free number above it
  and moves the cursor past it. How the reference picks a number then is
  unobserved: every fixture holds a single cursor.
- **A journalled session that fills its journal is refused instead of
  overwriting its own entries** (#101): nothing is reclaimed, so every entry
  since the session began is one a replay needs. The ring used to wrap onto
  the oldest of them, so a long session, or a chain of `--journal` runs,
  wrote over transactions a replay still needed. Now the entry that does not
  fit is refused ("the journal is full"); journal reclaim is #113.
- **A transient HTTP 5xx from the chore release download no longer fails a CI
  job.** `scripts/ci-install-chore.sh` retries both downloads up to five
  times on any error; the checksum check still guards what was fetched.
- **`fs_bcachefs_stat` reports the link count as a mount does**, not the
  stored count.

- **An uncleanly unmounted filesystem is no longer read from its stale
  superblock roots**: `btree::walk` refuses it, and `Filesystem::open`
  replays its journal.
- **Key positions print as the reference lister prints them** (`POS_MIN`,
  `SPOS_MAX`, `U64_MAX`).
- **Link counts** are reported as a mount reports them (`Inode::link_count`).
- **The error for a superblock without a `clean` field** no longer says
  journal replay is not implemented; it points at the journal.
- **A filesystem with snapshots is refused, not misread** (#53): every key
  must carry the root inode's snapshot, and `fsck.bcachefs` reports
  `snapshots` when one does not.
- **Overlapping extents are refused by the reader and reported by the
  checker** (`extent_overlap`, #60) instead of the later key silently
  overwriting the newer one's bytes.
- **An unknown checksum type never verifies** (#48): `csum::verify` returns
  an error for a type it cannot compute instead of passing it.
- **The fixture build probes the reference mount for a subvolume, a
  snapshot, a casefolded directory and a reflink** on a scratch image and
  records the answers and the lister's view (`probe.*`); `tests/oracle_probes.rs`
  asserts what the reader does with the image either way, so the fixtures
  behind #12, #54 and #7 turn a test red the first time the reference
  implementation honours one of them, and `tests/oracle_bgcompress.rs` does
  the same for an extent entry kind this reader cannot decode (#52).
- **Casefolded directories are read** (#54). The formatter makes them
  with `--casefold` although the reference mount refuses to set the
  option on a directory, and a `casefold` fixture shows their entries:
  the name as given and its folded form, with their lengths. Listings
  give the names as stored. A lookup finds an ASCII name in any case, as
  the reference mount does, and any other name as stored (#111). The
  writer refuses to change a casefolded directory.
- **An extent entry kind this reader cannot decode is refused by name**
  (crc128, stripe_ptr, flags, reconcile; #52), and a `bgcompress` fixture is
  built so a reconcile entry's layout can be observed.
- **Reflinked data is refused by name** (#7): a `reflink_p` in the extents
  btree is refused by the reader instead of reported as an unknown key type.
  The checker reports it as `reflink` instead of passing it unread, and the
  writer will not free it as if it were data. The fixture build tries every
  route to a clone through the reference mount (FICLONE, FICLONERANGE,
  `copy_file_range`, FIDEDUPERANGE). None makes a reflink. The reference
  tool's `kvdb` key editor is the route left for learning the layout.
- **crc128 and flags extent entries are read** (#52). A `crc128` fixture
  (`--encoded_extent_max=1M`) shows the entry the reference writes for
  extents over 512 sectors, and a `poison` image shows the flags entry its
  mount writes when a read finds bad data: a poisoned extent now fails to
  read with an I/O error, as the reference's does, and `fsck.bcachefs`
  passes the image as the reference checker does (`extent::poisoned`).
  The stripe pointer of an erasure-coded extent, seen on a three-device
  probe, is refused by name.
- **The writer refuses a filesystem whose time precision is not
  nanoseconds** (#58), since the times it stamps would be in the wrong unit;
  the guest test that could pass by refusing a full node is named for both
  of its outcomes, and the unconditional create-and-read-back stays on the
  write-study base.
- **Directories hashed with crc32c or crc64 are scanned, not mis-hashed**
  (#51): `Inode::hash_type` reads the inode's string hash type, the reader
  falls back to a scan for any type but SipHash, and the writer refuses to
  place a name in such a directory. A `strhash` fixture (`--str_hash=crc32c`)
  exercises the scan.
- **A cursor past the last key stands before nothing** (#56): the end of a
  btree is the root key's position, not an assumed all-ones one, and a seek
  beyond it is not an error.
- **Extent pointers are judged before they are read** (#59): the bucket's
  generation from its `alloc_v4` key must match (a stale pointer is
  refused), the device must be this one, and a pointer with any flag set
  (cached, unwritten) is refused; the checker reports `extent_pointer`.
- **An `error` extent reads as an I/O error naming the lost range** and the
  checker reports `data_lost` (#61); an `extent_whiteout` reads as a hole;
  an `inode` or `inode_v2` key is refused as an older encoding instead of
  being reported as a missing inode (#55).
- **Bsets from blacklisted journal sequences are ignored** (#50): the
  superblock's `journal_seq_blacklist` (`Superblock::journal_seq_blacklist`,
  end exclusive) is applied to every node read, and a journal replay window
  carrying a blacklist entry of its own is refused.
- **Every superblock copy is read and the highest `seq` wins** (#49), with
  the layout at sector 7 as the fallback when the primary is gone;
  `fsck.bcachefs` reports a copy that does not read (`superblock_copy`).
