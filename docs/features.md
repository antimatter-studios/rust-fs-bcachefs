# Features

What this driver does today, what it refuses, and what is coming. **Every
pull request that adds, fixes or removes behaviour adds its row to
[`features.d/`](../features.d/README.md), in the same pull request**
(AGENTS.md), never an edit to this page; a release writes those rows here.
The provenance of each on-disk fact is in [clean-room.md](clean-room.md); the
reasoning behind each change is in [CHANGELOG.md](../CHANGELOG.md).

**Since** is the release a row's current state shipped in, with the pull
request that landed it: `Unreleased (#N)` in its fragment until a release,
then the version. The first release is 0.4.0. **Tracking** names the issue
for anything not finished.

States:

- **Supported**: works, and is checked against the reference tools.
- **Experimental**: works in every test, but is new. The `write` feature is
  experimental as a whole.
- **Partial**: works for part of the case, and the row says which part.
- **Refused**: recognised and refused by name, rather than misread.
- **Not supported**: neither read nor refused by name.
- **Upcoming**: an open issue with a plan.
- **Unobservable**: blocked because the reference tools cannot make an image
  that shows it, so it cannot be learned clean-room.

## Reading

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| Superblock: identity, geometry, layout, fields, members, btree roots | Supported | 0.4.0 (#1) | | `oracle_superblock.rs` |
| Superblock copies: the highest `seq` wins, the layout copy is the fallback | Supported | 0.4.0 (#66) | | `oracle_superblock_copies.rs` |
| Btree nodes: bsets, packed and unpacked keys, interior nodes, many bsets | Supported | 0.4.0 (#1, #40) | | `oracle_tree.rs`, `oracle_formats.rs` |
| Packed key formats of every width the reference writes (whole bytes) | Supported | 0.4.0 (#90) | | `oracle_formats.rs` |
| Node header flags: btree id (16 and above too) and level | Supported | 0.4.0 (#92) | | `oracle_node_flags.rs` |
| Lazy btree cursor: a lookup reads only the nodes on its path | Supported | 0.4.0 (#40, #71) | | `oracle_cursor.rs`, `oracle_cursor_end.rs` |
| Inodes, every field by name | Supported | 0.4.0 (#93) | | `oracle_inode_fields.rs` |
| Directory entries at their hash slot, SipHash and crc32c directories | Supported | 0.4.0 (#88) | | `oracle_fs.rs`, `oracle_strhash.rs`, `oracle_collisions.rs` |
| Colliding directory entries (hash run, `hash_whiteout`) | Supported | 0.4.0 (#88) | | `oracle_collisions.rs` |
| crc64-hashed directories | Partial: found by scanning the directory | 0.4.0 (#72) | open question 17 | |
| Extents, inline data | Supported | 0.4.0 (#1) | | `oracle_fs.rs`, `oracle_aged.rs` |
| Unwritten extents (preallocated in a `nocow` file), read as zeros; `fallocate` elsewhere makes reservations, also read as zeros | Supported | 0.5.0 (#596) | #158, #575; cached pointer flag 0b001 is refused; the meaning of accepted flag 0b010 remains open | `oracle_unwritten.rs`, `check_oracle.rs::both_checkers_agree_on_every_extent_pointer_flag_value` |
| Ranged reads (a window of a file) | Supported | 0.4.0 (#70) | | `oracle_read_range.rs` |
| Data checksums: crc32c, crc64, xxhash | Supported | 0.4.0 (#1) | | `oracle_fs.rs` |
| Compression: lz4, zstd, gzip | Supported | 0.4.0 (#1) | | `oracle_fs.rs` |
| Background compression (`reconcile` extent entry) | Supported | 0.4.0 (#75) | | `oracle_bgcompress.rs` |
| Extent pointers checked against the allocator's generations, a bucket reused by the reference kernel module among them | Supported | 0.4.0 (#69, #95) | | `oracle_pointers.rs` |
| A damaged alloc node does not fail every file: a pointer's generation is checked against the bucket_gens btree when the alloc btree cannot be read, and the extent's own checksum stands in when neither can; an extent with no checksum is then refused | Supported | 0.4.2 (#186) | | `oracle_alloc_damage.rs` |
| Error extents, extent whiteouts, older inode encodings | Supported | 0.4.0 (#68) | | `oracle_refused_local.rs` |
| Extended attributes, user and trusted namespaces | Supported | 0.4.0 (#18) | | `oracle_xattr.rs` |
| Unclean filesystems, through an in-memory journal replay | Supported | 0.4.0 (#17) | | `oracle_journal.rs` |
| A clean filesystem whose superblock records a root that will not read, through the journal's copy of the roots | Supported | 0.4.2 | #166 | `oracle_journal_roots.rs` |
| A damaged journal entry older than the replay window, or newer than its last flush, is passed over as recovery passes over it; one inside the window is refused | Supported | 0.4.2 (#183) | `Writer::open_journalled` still refuses a journal holding any damaged entry | `oracle_journal_window.rs` |
| Journal sequence blacklist | Supported | 0.4.0 (#67) | | `oracle_blacklist.rs` |
| crc128 extent entries (extents over 512 sectors), partly overwritten ones too | Supported | 0.4.0 (#97) | | `oracle_extent_entries.rs` |
| Poisoned extents (flags entry): reads fail with an I/O error, as the reference's do | Supported | 0.4.0 (#97) | | `oracle_extent_entries.rs` |
| Stripe pointers (erasure coding, several devices) | Refused by name | 0.4.0 (#97) | | `src/extent.rs` unit tests |
| Encrypted filesystems | Read with an unsealed master key (#272) or a passphrase (#699); refused, saying so, when neither opens it | 0.5.0 (#761) | #159, #699 | `oracle_refused.rs`, `oracle_encrypted_passphrase.rs`, `test-passphrase.sh` |
| Multi-device filesystems | Refused | 0.4.0 (#19) | | `oracle_refused.rs` |
| A key at a snapshot the snapshots btree does not have, overlapping extents, unknown checksum types | Refused | 0.4.0 (#65) | | `oracle_refused_local.rs` |
| A whole-file read of a file that claims more than its device holds (read it with `read_range`), and a size memory cannot hold, refused with an error rather than a panic or an abort; a symlink target over 4096 bytes | Refused | 0.4.1 (#176) | #149 | `oracle_crafted_inode_size.rs` |
| A btree node whose header disagrees with its pointer (btree id, level, min_key, max_key), a key format whose fields unpack past their width, and keys out of order in a bset | Refused | 0.4.2 (#185) | | `oracle_node_header.rs` |
| A reservation or whiteout read through a window of zeros, not a buffer the size of its key; an extent whose stored sectors run past the device, refused as corrupt before anything is allocated for it | Refused | 0.4.2 (#177) | #151 | `oracle_crafted_extent_size.rs` |
| Snapshots and subvolumes: each subvolume and snapshot read as it is (`Filesystem::resolve` and the `_at` calls) | Supported (read) | 0.4.0 (#129) | #12; the writer writes the root subvolume only (#138) | `oracle_kernel.rs` |
| Reflinked extents (`reflink_p` into the reflink btree): read, checked, and freed by the writer one reference at a time; a write into a reflinked file copies its data out of the shared extents | Supported | 0.4.0 (#128, #144, #145); writes 0.4.2 (#169) | #7, #140; a pointer covering part of an indirect extent is refused (none seen) | `oracle_kernel.rs`, `oracle_check.rs`, `oracle_refused_local.rs`, `oracle_write_local.rs`, `write_oracle.rs` |
| Casefolded directories (`--casefold`): names listed as given, found in any case, non-ASCII included (Unicode full folding and NFD) | Supported | 0.4.0 (#98, #126) | folding tables are a newer Unicode than the reference's 12.1 (open question 18) | `oracle_casefold.rs` |
| Per-inode options: data_checksum, compression, background_compression and data_replicas read as the reference tool reports them, inherited ones included (`Inode::option`) | Supported (read) | 0.4.0 (#127) | #81; the other option fields are read raw, no image sets them | `oracle_kernel.rs`, `oracle_inode_fields.rs` |
| Encrypted data extents (master key unsealed) | Read, every extent's MAC verified; compressed or partly overwritten ones refused | 0.5.0 (#272) | #159 | `oracle_encrypted.rs` |
| Encrypted btree nodes (master key unsealed) | Read, every record's MAC verified | 0.5.0 (#271) | #159 | `oracle_encrypted.rs` |
| Partly overwritten incompressible encrypted extents | Read, authenticating the stored sectors before selecting the live range | 0.5.0 (#761) | #699 | `oracle_encrypted_reads.rs` |
| Unclean encrypted filesystems (master key unsealed) | Read after authenticated journal replay | 0.5.0 (#761) | #699 | `oracle_encrypted_reads.rs` |
| Encrypted LZ4 extents | Read after authenticating the ciphertext | 0.5.0 (#761) | #699 | `oracle_encrypted_compressed.rs`, `oracle_encrypted_reads.rs` |
| A journal survey reports an entry whose length overruns its bucket as corrupt and recovers readable entries later in that bucket | Supported | 0.5.0 (#869) | #868 | `oracle_primitive.rs` (`a_journal_length_past_the_bucket_keeps_the_next_readable_entry`) |
| Images formatted and never started | Partial: `fs.bcachefs get` reports the superblock, `bcachefs.started` false and `free_bytes` null. A listing, a read and a write are refused by name with exit 4, the C ABI's mount with `ENOTSUP`, since what the reference lists on one it makes at each start and does not keep | 0.5.0 (#544) | #534 | `tests/read_oracle_never_started.rs`, `tests/cli_never_started.rs` |

## Checking

Fixture producer FUSE lifecycle: owned mount IDs are detached even when the
endpoint is disconnected; readiness requires a live daemon and a connected
mount. Native refusals retain their stderr and exit status without retrying or
rewriting the image (Unreleased #236, tracking #235). Lifecycle controls are in
`tests/scripts/guest-build-fixtures-cleans-up.sh`; independent native crc128
overwrite and full fixture/oracle CI validation remain required.

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| `fsck.bcachefs`, check-only: nodes, key order, dirents, link counts, extents, data checksums; fsck(8) exit status | Supported | 0.4.0 (#39) | | `check_oracle.rs`, `oracle_check.rs` |
| Damaged superblock copies reported | Supported | 0.4.0 (#66) | | `tests/cli/test-fsck.sh` |
| An extent or a size near the top of its range judged without overflowing: an extent far past the end of its file is reported | Supported | 0.4.0 (#175) | #150 | `oracle_check_overflow.rs` |
| `fsck.bcachefs` on snapshots, subvolumes and reflinks: each subvolume judged as its snapshot sees it, entries naming subvolumes, reflink ranges and refcounts | Supported | 0.4.0 (#144) | #139 | `oracle_check.rs`, `oracle_refused_local.rs` |
| `fsck.bcachefs` on xattrs and inode back-references: an xattr whose inode is gone or that its name's hash slot cannot reach, an inode whose `bi_dir`/`bi_dir_offset` names no entry or another inode's, an inode whose has-options flag disagrees with its options | Supported | 0.4.2 | #163 | `oracle_check_namespace.rs` |
| `fsck.bcachefs` on the allocation btrees: a bucket whose generation in `bucket_gens` is not its alloc key's; a data extent, or a piece of an uncompressed checksummed region, with no backpointer at its device sector plus its offset into the region; a bucket holding written data whose alloc key gives it another data type than user; on one device, a partly filled bucket with no fragmentation lru entry, an lru entry no bucket's fill gives, a bucket waiting for discard with no need_discard key, a need_discard key no such bucket gives, and the device's accounting of a data type out of step with its alloc keys | Supported | 0.4.2 | #163 | `oracle_check_alloc.rs` |
| Repair | Not supported | | | |
| Differential damaged-image comparison with the reference checker | Partial: exact known defects tracked; kernel as second judge remains | 0.5.0 (#217) | #164 | `differential.yml`, `tests/scripts/differential-fuzz-classifies.sh` |
| Exact default seed 74 extent checksum disagreement | Correlated with digest-pinned independent reference FUSE reads; other physical images retain their own verdict | 0.5.0 (#224, #225) | #220, #221 | `tests/default74_native_proof.py`; native artifact 12011667570, retained patch 12020594852 |
| Digest-pinned missing-backpointer replay with unchanged-control checks and independent original/mutated backpointer and extent listings | Partial: listings corroborate the displaced key; why the reference checker accepts it remains unresolved | 0.5.0 (#233) | #230 | `fuzz/differential-replay-230.tsv`, `tests/scripts/differential-fuzz-classifies.sh`, `differential.yml` |
| Independent data-read validation of the pinned extent checksum disagreement: the reference checker accepts both images, while its mount reads the control and refuses the changed extent with EIO | Partial: one independently observed image/checksum tuple | 0.5.0 (#229) | #219 | `pinned_differential_default74.rs`, `scripts/pinned-default74-reference.sh`, `scripts/pinned-default74-read-controls.py` |
| `fsck.bcachefs` on a key's own size and snapshot: a size on an inode, dirent, subvolume, lru, backpointer, bucket_gens, snapshot_tree, inode allocation cursor or accounting key, and a snapshot on a subvolume, snapshot, lru, need_discard or freespace key, each where the reference was observed to refuse it | Supported | 0.5.0 (#226) | #219 | `oracle_check_key_fields.rs`, `differential.yml`; a snapshot key's snapshot (default seed 51, run 38749903964) and a bucket_gens key's size (kernel seed 1) also in `oracle_check_snapshots.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on a key's position and its value's lengths: a subvolume not at `0:id` with an id above 0, a snapshot_tree at offset 0, a `btree` accounting key with bits set below its btree id or at a snapshot, an xattr whose name and value lengths run past its value | Supported | 0.5.0 (#229) | #219 | `oracle_check_key_positions.rs`, `differential.yml` |
| `fsck.bcachefs` on snapshot links: a snapshot tree whose master subvolume is not in the subvolumes btree, a snapshot naming a tree that is not there or whose root is not the one its parents lead to (a parent cycle included), a skiplist entry that is neither the snapshot nor one of its ancestors | Supported | 0.5.0 (#224) | #220 | `oracle_check_snapshots.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on inode metadata: a directory whose size is not 0, an inode whose journal sequence is more than 128 past the newest the journal wrote, an inode whose sector count is not what its extents, reservations, reflink pointers and inline data add up to (judged where every key of its extents is at the inode's own snapshot) | Supported | 0.5.0 (#225) | #221 | `oracle_check_inode_metadata.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on dirent hash reachability: entries separated from their name's hash slot by an empty slot are reported; collisions and hash whiteouts remain traversable, folded names supply casefolded hashes, and unknown hash types remain unjudged | Supported | 0.5.0 (#225) | #221 | `oracle_check_dirent_hash.rs`, `check_oracle.rs`, `oracle_collisions.rs`, `oracle_casefold.rs` |
| A btree node whose bsets end before the sectors its parent's pointer counts as written (a torn or missing later bset), refused as corrupt by the reader and the checker | Refused | 0.5.0 (#223) | #222 | `oracle_node_written.rs`, `btree.rs` unit tests |
| Accounting counters whose merged totals are negative | Supported: the checker reports `accounting_underflow` after journal replay | 0.5.0 (#409) | #163 | `tests/check_oracle.rs` |
| Nonzero alloc_v4 stripe-sector counts on clean single-device filesystems | Supported: the checker reports `alloc_stripe_sectors_wrong` | 0.5.0 (#407) | #163, #380 | `tests/check_oracle.rs` |
| Btree-node allocation backpointer lengths | Supported: the checker reports `backpointer_to_missing_ptr` when an existing backpointer records the wrong node length | 0.5.0 (#413) | #163 | `tests/check_oracle.rs` |
| Reconcile work btrees | Supported: the checker reports `reconcile_work_incorrectly_set` and `reconcile_work_phys_incorrectly_set` for a `set` key with no reconciling extent behind it, on clean filesystems | 0.5.0 (#416) | #163 | `tests/check_oracle.rs` |
| Per-snapshot btree accounting counters | Supported: the checker reports `accounting_mismatch` when a btree's key count or unpacked bytes in a snapshot disagree with its keys, on clean filesystems; the btree is read as its 32-bit field, and a counter whose btree id is past a byte is held to zero | 0.5.0 (#414, #610) | #163 | `tests/check_oracle.rs`, `src/check.rs` unit tests |
| `nr_inodes`, `replicas` and `dev_data_type` accounting keys' own fields | Supported: the checker reports `accounting_key_junk_at_end` for a nonzero position byte after the kind's fields, `accounting_replicas_bad` for a replicas entry with no devices, more copies required than devices or devices not in increasing order, and `accounting_key_counters_bad` for more than three counters or none (`nr_inodes`, `replicas`) | 0.5.0 (#421) | #219 | `tests/check_oracle.rs`, `src/check.rs` unit tests |
| Backpointer key snapshot and level | Supported: the checker reports `bkey_snapshot_nonzero` for a backpointer at a nonzero snapshot and `backpointer_level_bad` for one whose level is above 4, as the reference refuses them on read | 0.5.0 (#425) | #219 | `tests/check_oracle.rs` |
| `inode_v3` keys' hash type and fields_start | Supported: the checker reports `inode_str_hash_invalid` for a string hash type of 4 or more and `inode_fields_start_bad` for a fields_start below 6 or past the value's length in u64s | 0.5.0 (#434) | #219 | `tests/check_oracle.rs`, `src/check.rs` unit tests |
| Snapshot subvol flag | Supported: the checker reports `snapshot_subvol_flag_wrong` when a snapshot's subvol flag disagrees with whether it names a subvolume | 0.5.0 (#417) | #219 | `tests/check_oracle.rs` |
| subvolume_children entries against their subvolumes | Supported: the checker reports `subvol_children_entry_wrong` for an entry at `parent:child` whose child is no subvolume or whose `fs_parent` is not `parent` | 0.5.0 (#418) | #219, #382 | `tests/check_oracle.rs` |
| Key types in all 29 documented btrees | Supported for the documented types, including 1.40's `inline_data_v2` (type 40) in extents; unnamed types remain unobserved | 0.5.0 (#387) | #163, #978 | `check_oracle_key_types.rs`, `judged_key_types_match_the_recorded_reference_verdicts` |
| An inode_alloc_cursor in logged_ops at a snapshot or off inode 1 | Supported: the checker reports the reference-refused snapshot and inode | 0.5.0 (#377) | #219 | `tests/oracle_check_key_fields.rs`, `src/check.rs` |
| `fsck.bcachefs` on a reconcile_work_phys key's size, an accounting key's snapshot field, a valued `set` key in accounting and type 50 there: each judged as the reference checker judges it | Supported | 0.5.0 (#735) | #700 | `check.rs` unit test, `oracle_check_measured_keys.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on a superblock, journal or btree bucket whose alloc key names another data type, or that has none: reported as the reference checker reports it | Supported | 0.5.0 (#738) | #701 | `bucket_sectors_tests.rs`, `oracle_check_alloc.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on the inode count: a cleanly shut down filesystem whose `nr_inodes` counter, or its absence, disagrees with the inodes btree is reported as `accounting_mismatch` | Supported | 0.5.0 (#732) | #701 | `check.rs` unit test, `oracle_check_inode_count.rs`, `check_oracle.rs` |
| `fsck.bcachefs` on a reconcile_scan cookie's position: a `cookie` key at a nonzero snapshot is reported as the reference checker reports it | Supported | 0.5.0 (#729) | #717 | `check.rs` unit test, the differential run |
| `fsck.bcachefs` on a backpointer moved within its extent's sector, on every btree's own accounting key against its nodes, and on the data sectors of a per-snapshot counter over inline_data and dirent keys | Partial: a missing accounting key is judged for logged_ops and snapshot_trees only, and data sectors of other key types are not judged | 0.5.0 (#746) | #741 | `oracle_check_nightly_accounting.rs`, `check.rs` unit tests |
| `fsck.bcachefs` on the has-access-ACL flag: an inode whose bi_flags bit 13 is set with no xattr outside the `user.` and `trusted.` namespaces is reported as `inode_has_access_acl_flag_wrong`; `has_default_acl` is not judged, its bit being unknown | Partial | 0.5.0 (#781) | #772 | `check.rs` unit test, `oracle_check_namespace.rs` |
| Alloc key dirty and cached sector counts against what the bucket holds, on clean single-device filesystems | Supported: the checker reports `alloc_key_dirty_sectors_wrong` and `alloc_key_cached_sectors_wrong`. A bucket holding a pointer with an unobserved flag is not judged | 0.5.0 (#560) | #380 | `tests/check_oracle.rs`, `tests/oracle_check_alloc.rs`, `tests/write_oracle.rs` |
| `alloc_v4` value-size fields | Supported: the checker reports `alloc_v4_val_size_bad` for a value shorter than 48 bytes or the start and backpointer count encoded in its flags, while accepting exact boundaries and trailing words | 0.5.0 (#482) | #452 | `tests/check_oracle.rs`, `tests/oracle_check_alloc_v4.rs`, `src/check.rs` unit tests |
| `fsck.bcachefs` on a data backpointer's generation: reported beside a backpointer of the same bucket at the pointer's generation, and passed in a bucket with none, as the reference checker does | Supported | 0.5.0 (#573) | #562 | `check_oracle.rs`, `src/check/backpointer_generation_tests.rs` |
| `fsck.bcachefs` on a moved btree-node backpointer: a displaced pointer to a reachable node is reported, while accepted header mutations at real node addresses stay clean | Supported | 0.5.0 (#670) | #654 | `check_oracle.rs` |
| Replicas accounting counters | Supported: on a clean single-device filesystem, a replicas key's sectors are compared with the allocation btree's sectors for its data type; entries with no required copy or only the no-device marker expect zero. Other replicas entries retain their existing read-time checks | 0.5.0 (#497) | #497 | `tests/check_oracle.rs`, `tests/oracle_check_replicas_accounting.rs` |
| An inode_v3 key in logged_ops | Supported: the checker reports the exact reference-refused key type | 0.5.0 (#263) | #163 | `tests/check_oracle_key_types.rs`, `fuzz/differential-baseline.tsv` |
| Snapshot reserved pad word | Supported: the checker reports `snapshot_pad_nonzero` for a nonzero bit in bytes 60..64 of a snapshot value, and for no other byte | 0.5.0 (#483) | #465 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| Subvolume state unset | Supported: the checker reports `subvol_state_bad` for a zero word at bytes 40..44 of a subvolume value, or a value of at least 16 bytes that ends before it, from format version 1.39. Other state words have a row of their own | 0.5.0 (#483) | #469 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| Dirent type byte | Supported: a dirent's type is the low five bits of its byte and bit 7 its casefolded layout. Bits 5 and 6 are not read | 0.5.0 (#483) | #473 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/inode.rs` unit test |
| Subvolume state against the filesystem | Supported: unlinked and deleted subvolumes cannot satisfy root or dirent references; deleted subvolumes cannot satisfy live snapshot, snapshot-tree-master or subvolume-children references. A consistent unreferenced deleted subvolume is accepted. Root, snapshot and dirent state checks apply to clean images from version 1.39 | 0.5.0 (#524) | #507 | `tests/check_oracle.rs`, `tests/oracle_subvolume_states.rs`, `src/check.rs` unit tests |
| Replicas accounting key at accounting read | Supported: a key holding sectors is reported for a device the filesystem lacks, for a data type up to btree that the superblock's replicas_v0 field does not list with its devices and one copy required, and for a data type of 12 or above. A key holding nothing is not judged. A superblock without replicas_v0 is not judged for the listing, and whether other replicas keys hold what the filesystem holds is not judged | 0.5.0 (#496) | #422, #423 | `tests/check_oracle.rs`, `tests/oracle_check_replicas_accounting.rs`, `src/check.rs` unit tests |
| Snapshot and subvolume fixed-field value sizes | Supported: snapshot values below 24 bytes and subvolume values below 16 bytes are reported as `bkey_val_size_too_small`, with the key's position and sizes | 0.5.0 (#522) | #506 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| `fsck.bcachefs` on snapshot key positions: a snapshot key in the snapshots btree with a nonzero inode position | Supported | 0.5.0 (#269) | #253 | `oracle_check_key_positions.rs`, `check_oracle.rs`, `check.rs` unit tests |
| Snapshot-tree keys with nonzero inode positions | Supported | 0.5.0 | #254 | `oracle_check_key_positions.rs`, `check_oracle.rs`, `check.rs` unit tests |
| Inode keys with nonzero inode positions | Supported for `inode_v3` in the inodes btree | 0.5.0 (#281) | #255 | `oracle_check_key_positions.rs`, `check_oracle.rs`, `check.rs` unit tests |
| Backpointer values that disagree with their extents | Supported for written data extents with observed backpointer locations | 0.5.0 (#290) | #256 | `oracle_check_alloc.rs`, `check_oracle.rs`, `check.rs` unit test, pinned `oracle_differential_default74.rs` cases |
| Logged-op-truncate keys in the freespace btree | Supported | 0.5.0 | #257 | `check_oracle_key_types.rs`, `differential.yml` report 39018152705 |
| Xattr keys with nonzero sizes | Supported for xattr keys in the xattrs btree | 0.5.0 (#291) | #258 | `oracle_check_key_positions.rs`, `check_oracle.rs`, `check.rs` unit test, pinned `oracle_differential_default74.rs` case |
| LRU keys in the xattrs btree | Supported | 0.5.0 | #259 | `check_oracle_key_types.rs`, `differential.yml` report 39018152705 |
| LRU keys in the freespace btree | Supported | 0.5.0 | #264 | `check_oracle_key_types.rs`, `differential.yml` report 39018152705 |
| Superblock-copy findings after superblock mutations the reference checker accepts | Unresolved disagreement | | #261 | `differential.yml` report 39018152705 |
| Journal entry versions the reference checker rejects | Not supported for one measured disagreement class | | #262 | `differential.yml` report 39018152705 |
| Inode keys in the logged-ops btree | Not supported for one measured disagreement class | | #263 | `differential.yml` report 39018152705 |
| Snapshot-tree subvolumes that do not point into their trees | Not supported for one measured disagreement class | | #265 | `differential.yml` report 39018152705 |
| Logged-op-truncate keys in the subvolume-children btree | Not supported for one measured disagreement class | | #266 | `differential.yml` report 39018152705 |
| Snapshot-tree roots that point to missing or incorrect snapshots | Not supported for one measured disagreement class | | #267 | `differential.yml` report 39018152705 |
| Inode keys in the backpointers btree | Not supported for one measured disagreement class | | #268 | `differential.yml` report 39018152705 |
| Snapshot state word | Supported: the checker reports a word at bytes 56..60 of a snapshot value one or two bits from a state as `snapshot_state_bitflip`, and from format version 1.39 any other that is not a state as `snapshot_state_bad` | 0.5.0 (#509) | #487 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| Snapshot state against the filesystem | Partial: `will_delete` on a snapshot with a live subvolume or two live children, and `no_keys` or `deleted` with keys accounted to it, are reported from version 1.39. Those states with nothing at odds are not judged | 0.5.0 (#509) | #487, #507 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| Subvolume state word | Supported: a nonzero word at bytes 40..44 of a subvolume value that is not a state is `subvol_state_bitflip` at one or two bits from one, `subvol_state_invalid` at more than six and, from format version 1.39, `subvol_state_bad` between. Contextual non-live checks are listed separately | 0.5.0 (#509) | #487 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| Subvolume reserved pad word | Supported: the checker reports `subvol_pad_nonzero` for a nonzero bit in bytes 44..48 of a subvolume value | 0.5.0 (#509) | #487 | `tests/check_oracle.rs`, `tests/oracle_check_key_field_bytes.rs`, `src/check.rs` unit tests |
| `fsck.bcachefs` on an extent's checksum type: a crc entry of type none, crc32c, crc64 or xxhash other than the `data_checksum` option in force (the inode's, else the filesystem's), on an extent with no reconcile entry, is reported as the reference checker reports it; an extent with no crc entry, and an unwritten, poisoned or nocow one, are not judged | Supported | 0.5.0 (#619) | #614 | `check_oracle_extent_checksum.rs`, `extent_checksum_tests.rs` |
| All eight extent pointer flag values are judged against the reference checker without treating flag 0b010 as cached | Supported | 0.5.0 (#596) | #575; #230 remains unresolved and its backpointer checks are preserved | `check_oracle.rs::both_checkers_agree_on_every_extent_pointer_flag_value` |
| A primary-only bucket-size change at an unchanged sequence follows the reference checker's verdict | Supported | 0.5.0 (#286) | #247 | `oracle_superblock_copies.rs`, `check_oracle.rs` |
| A partly filled bucket's fragmentation LRU entry stored under another LRU ID | Supported | 0.5.0 (#673) | #650 | `oracle_check_alloc.rs` |
| `fsck.bcachefs --help` names what is checked, allocation, accounting and backpointers included, and what is not | Supported | 0.5.0 (#592) | #590 | `src/cli/fsck.rs` |
| `fsck.bcachefs` on file inode_v3 values with bytes after the declared fields | Supported | 0.5.0 (#671) | #643 | `check_oracle.rs` |
| `fsck.bcachefs` rejects a `logged_op_truncate` key in `logged_ops` with a value shorter than 24 bytes | Supported | 0.5.0 (#665) | #662 | `check.rs`, `check_oracle_key_types.rs` |
| Images formatted and never started | Supported: an image at a version the formatter leaves to its first start is clean unless the superblock's header, layout, options or member say what the reference reports, under `invalid_sb_*` and `device_size_too_small`. Superblock bit 0 clear with a `journal` or `clean` field is read as the started filesystem it records, and reported where the reference starts it anew. An encrypted one is still refused | 0.5.0 (#532) | #505 | `tests/check_oracle_never_started.rs`, `src/check/never_started_tests.rs` |
| `fsck.bcachefs` on a reconcile_work key's size: a nonzero size on a `set` key is reported as the reference checker reports it | Supported | 0.5.0 (#593) | #589 | `check_oracle.rs`, `oracle_check_key_fields.rs` |
| A snapshot two subvolumes claim | Supported: on a clean image, at every format version, two subvolumes not read as deleted that name one snapshot are `snapshot_claimed_twice`, the reference's "is claimed by" | 0.5.0 (#536) | #521 | `tests/check_oracle_snapshot_claims.rs`, `src/check/snapshot_claims_tests.rs` |
| An extent key at a snapshot whose inode exists only in an ancestor snapshot | Supported: the checker reports the missing same-snapshot inode key | 0.5.0 (#726) | #724 | `src/check.rs` unit tests, nightly `differential.yml` (pending) |
| `fsck.bcachefs` on a stale backpointer, one naming an extent that does not point at its sector: reported on a filesystem shut down cleanly or not, in the buckets the reference checker judges | Supported | 0.5.0 (#582) | #563 | `check_oracle.rs`, `src/check/unclean_backpointer_tests.rs` |
| Superblock damage on a started filesystem | Supported: a superblock the reference refuses on a started filesystem is reported under `invalid_sb_*` and `device_size_too_small`, and nothing past it is read. What the reference finds only in a pass over the filesystem from a superblock it accepts is open: a layout that disagrees with the buckets (#553), the btree bitmap (#554), and `metadata_replicas` above what one device holds (#555) | 0.5.0 (#556) | #533 | `tests/check_oracle_started_superblock.rs`, `src/check/started_superblock_tests.rs` |
| Started superblock geometry: copy layout agrees with allocator bucket counts, metadata replicas fit available devices, and `journal_v2` is present | Supported | 0.5.0 (#663) | | `check_oracle_started_superblock.rs`, `started_superblock_tests.rs`, `bucket_sectors.rs` |
| An lru key filed under another lru id than its bucket's fragmentation lru (`default.img` seed 9) | Not supported for one measured disagreement class | | #451 | `differential.yml` report 40754536244 |
| An `alloc_v4` key the reference refuses for its value size (`lz4.img` seed 3) | Not supported for one measured disagreement class | | #452 | `differential.yml` report 40754536244 |
| A btree-node backpointer moved off the position its node gives (`kernel-rootsnap.img` seed 76) | Not supported for one measured disagreement class | | #453 | `differential.yml` report 40754536244 |
| `fsck.bcachefs` on a need_discard key whose type is not a set: a whiteout, an error key or the unnamed type 40 at a waiting bucket's position is accepted, as the reference checker accepts it; a deleted key, a cookie or any other type is still reported | Supported | 0.5.0 (#829) | #700 | `check_oracle.rs` (`both_checkers_agree_on_a_need_discard_key_gone_or_changed_type`, guest job `check-oracle-focused`) |
| A backpointer whose `reconcile_phys` field says pending when no extent waits on physical reconcile (`block4k.img` seed 24) | Not supported for one measured disagreement class | | #449 | `differential.yml` report 40708525651 |

## Writing (`--features write`)

Every image a write test makes passes the reference checker (`fsck -n`) and
reads back byte for byte through the reference implementation's mount
(`write_oracle.rs`, in the guest).

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| Create a file in an existing directory | Experimental | 0.4.0 (#29) | | `write_oracle.rs` |
| A create while the inode cursor's next number is in use: the next free number is taken | Experimental | 0.4.0 (#117) | how the reference picks one is unobserved (#107) | `oracle_write_local.rs`, `write_oracle.rs` |
| mkdir, unlink, rmdir, rename; the last link's removal takes the file's extended attributes with it | Experimental | 0.4.0 (#30, #178) | #161 | `write_oracle.rs`, `oracle_unlink_xattrs.rs` |
| rename over an existing file, and a directory moved to another directory | Experimental | 0.4.0 (#118) | renaming over a directory is refused (#104) | `oracle_write_local.rs`, `write_oracle.rs` |
| File data inline or in extents, as the reference lays it out | Experimental | 0.4.0 (#86) | | `oracle_inline_limit.rs`, `write_oracle.rs` |
| Writing at an offset, appending, truncating to any size (only the blocks a write covers are written; an extent it covers part of is cut, its other parts kept where they are, except a compressed, unchecksummed or encrypted one, rewritten whole); holes stay holes, and truncating up or writing past the end leaves the new range one | Experimental | 0.4.0 (#120); holes 0.4.2 (#156); holes kept 0.5.0 (#367); partial writes 0.5.0 (#444); cut extents 0.5.0 (#459) | | `oracle_write_local.rs`, `oracle_write_sparse.rs`, `oracle_write_partial.rs`, `oracle_write_pieces.rs`, `write_oracle.rs` |
| A write or truncate whose new size is larger than the device, written sparsely: nothing past what it touches is held or allocated | Experimental | refused 0.4.2 (#196); sparse 0.5.0 (#444) | | `oracle_write_large_offset.rs`, `write_oracle.rs` |
| Data in allocated buckets, freed on unlink and rewrite, pieces of uncompressed checksummed regions included (a piece of a compressed region is refused) | Experimental | 0.4.0 (#35, #36); pieces 0.4.2 (#169) | | `write_oracle.rs`, `oracle_write_pieces.rs` |
| A write refused for space leaves the file as it was: data leaves 32 buckets for the btree nodes a commit rewrites | Experimental | 0.4.1 (#179) | #168 | `oracle_failed_write.rs` |
| Buckets freed in a session used again by its later writes | Experimental | 0.4.0 (#133) | buckets of generation 16 or more wait (#132) | `oracle_write_local.rs`, `write_oracle.rs` |
| Data on blocks larger than 512 bytes | Experimental | 0.4.0 (#89) | | `oracle_write_local.rs`, `write_oracle.rs` |
| Commits through the journal | Experimental | 0.4.0 (#37) | | `write_oracle.rs` |
| Journal reclaim: a journal three quarters full is written into new nodes in free buckets, one superblock write ends it, and the session goes on; a reclaim that stops part way leaves the journal to replay | Experimental: reclaim also records a btree root created during the session | 0.5.0 (#489) | refused when a continued journal has no clean field or holds interior node keys (#113), or when too few buckets are free for its nodes | `oracle_write_local.rs`, `write_oracle.rs` |
| A journal left for replay is continued by the next writing session (`Writer::open_journalled`) | Experimental | 0.4.0 (#46) | | `oracle_write_local.rs`, `write_oracle.rs` |
| A session longer than its journal: the entry that does not fit is refused, so nothing a replay needs is overwritten | Refused | 0.4.0 (#112) | #113 (journal reclaim) | `oracle_write_local.rs` |
| Symlinks, hard links, mode and owner | Experimental | 0.4.0 (#43) | | `write_oracle.rs` |
| Extended attributes, any name length, at the slot the reference uses, on SipHash and crc32c inodes, colliding names in hash runs with whiteouts | Experimental | 0.4.0 (#43, #91, #119) | crc32c xattr slot observed (#106) | `oracle_xattr_slots.rs`, `oracle_write_local.rs`, `write_oracle.rs` |
| Colliding names (hash runs, whiteouts) | Experimental | 0.4.0 (#88) | | `oracle_write_local.rs`, `write_oracle.rs` |
| Names in crc32c directories | Experimental | 0.4.0 (#88) | | `oracle_write_local.rs`, `write_oracle.rs` |
| A new btree root, any btree id | Experimental: no write needs an id of 16 and above yet | 0.4.0 (#92) | #80 | `oracle_node_flags.rs` |
| A full btree node, rewritten or split; a root grows a level | Experimental | 0.4.0 (#45) | | `oracle_write_local.rs`, `write_oracle.rs` |
| Writes on 4096-byte blocks with 32 KiB nodes, and on nodes smaller than their buckets (one node per bucket) | Experimental | 0.4.0 (#124) | how the reference shares a bucket between nodes is recorded, not copied (#109) | `oracle_write_local.rs`, `write_oracle.rs` |
| Data on every data checksum, and compressed with lz4, gzip or zstd as the filesystem asks (stored as incompressible when that saves no block) | Experimental | 0.4.0 (#122, #146) | gzip extents are judged by the reference kernel module (#141) | `oracle_write_local.rs`, `write_oracle.rs`, `oracle_kernel.rs` |
| Per-inode options: a new inode takes its directory's, and data is checksummed and compressed as the file's options say (the filesystem's where it has none) | Experimental | 0.4.0 (#147) | #81, #142; more than one replica is refused (one device) | `oracle_write_local.rs`, `oracle_kernel.rs` |
| Names in casefolded directories | Refused | 0.4.0 (#98) | | `oracle_casefold.rs` |
| Encrypted, multi-device filesystems | Refused | | | |
| A filesystem whose root subvolume is snapshotted | Refused | 0.4.0 (#143) | #138; writing at the root's own snapshot is not implemented | `oracle_write_local.rs` |
| Files inside another subvolume or a snapshot | Not written: the writer's keys are at the root subvolume's snapshot only | | #138 | |
| `Writer::set_times`: access and modification times stored as nanosecond offsets from the filesystem's time base, with timestamps before that base refused | Experimental | 0.5.0 (#666) | #658 | `write_oracle.rs::cli_import_preserves_links_and_times_as_the_reference_does` |
| Legacy SipHash (`siphash_old`) directory entries for `rm`, `rmdir`, `mv`, and hard and symbolic `ln` | Refused | 0.5.0 (#870) | #867 | `write_oracle.rs::cli_names_legacy_siphash_when_refusing_namespace_mutations` |
| Importing a file larger than one journal entry holds, in runs that each fit one, and removing a staged file of any size when an import fails | Experimental | 0.5.0 (#489) | | `write_oracle.rs` |
| A commit larger than one journal bucket: `rm --journal`, `import --replace` over a large file and `put --journal` are refused before any metadata is written | Refused | 0.5.0 (#489) | #494 | `write_oracle.rs` |
| A journalled `put` or `rm` that cannot fit one journal entry is refused before changing the visible file | Refused: the old file remains readable after the refusal | 0.5.0 (#667) | #657 | `oracle_write_local.rs`, `write_oracle.rs`, `tests/cli/test-write-docs.sh` |
| Creating the next inode when the allocation cursor is `u64::MAX` | Refused without panic or partial publication | 0.5.0 (#674) | #674 | `oracle_write_cursor.rs`, `write.rs` |
| Writes from a newer backup superblock or a zeroed primary preserve the selected copy's metadata | Experimental | 0.5.0 (#250) | | `oracle_write_superblock.rs`, `write_oracle.rs` |
| A write or import refused for space exits 4 in the CLI, the volume's state refusing it, with the free-bucket shortfall in the error | Experimental | 0.5.0 (#484) | #456 | `write_oracle.rs`, `tests/cli/test-import.sh` |
| An import whose one journal entry does not fit a journal bucket, refused although the file fits the free space | Refused | 0.5.0 (#484) | #485 | `write_oracle.rs` (the out-of-space test fills the image first because of this limit) |
| A journalled import that fails part way through a sequence can leave the image failing the checker | Experimental | 0.5.0 (#484) | #486 | none yet |

## Oracles

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| The reference kernel module, in a VM of its own on the CI runner: an image it writes reads back here as its mount reported | Supported | 0.4.0 (#115) | | `oracle_kernel.rs` |
| Write-study supervisor cleanup: owned tool sessions stop without a second blocking wait; FUSE termination is bounded; lifecycle guards follow trace progress and reset inherited signal dispositions | Supported | 0.5.0 (#517) | #515 | `tests/scripts/guest-write-study-cleans-up.sh`, `tests/scripts/guest-write-study-guard-judges.sh`, `tests/scripts/guest-write-study-termination-is-bounded.sh`, `tests/scripts/supervisor-guard-follows-progress.sh` |

## Interfaces

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| C ABI: mount (path or fs_core device), volume info, stat, readdir, directory iterator, read, readlink, listxattr, getxattr | Supported | 0.4.0 (#34) | | `capi.rs`, `oracle_capi.rs` |
| `fs.bcachefs info`, `ls`, `cat`, `stat`, `tree` (`--features cli`) | Supported | 0.4.0 (#33) | | `tests/cli/` |
| `fs.bcachefs` write verbs: `put`, `mkdir`, `rm`, `rmdir`, `mv`, `ln`, `chmod`, `chown`, `setfattr`, `rmfattr` (experimental; the `cli` feature now includes `write`) | Experimental | 0.4.0 (#46) | | `tests/cli/test-write.sh`, `write_oracle.rs` |
| C ABI writes (`write` feature): read-write mount, create, mkdir, unlink, rmdir, rename, symlink, link, write_file, chmod, chown, setxattr, removexattr; negative errnos | Experimental | 0.4.0 (#123) | | `oracle_capi_write.rs`, `write_oracle.rs` |
| C ABI writes through an fs_core device (`fs_bcachefs_mount_rw_with_fs_core_device`): a file, a slice or host callbacks; a device that cannot be written refused at open with EROFS | Experimental | 0.4.0 (#188) | | `oracle_capi_write.rs`, `write_oracle.rs` |
| C ABI errnos: every failure, read or write, names its errno as the platform numbers it (`fs_bcachefs_last_errno`, and the writes' negative returns) | Supported | 0.4.0 (#188) | | `oracle_capi.rs`, `oracle_capi_write.rs` |
| Capacity and free space (`fs_bcachefs_statfs`, `Filesystem::usage`): the member's buckets and the freespace btree's runs | Supported | 0.4.0 (#188) | | `oracle_capi.rs` |
| Inode times through the C ABI (`fs_bcachefs_stat_times`): access, modification and change time since the epoch, including times before the superblock time base; the birth time is not read | Supported | 0.5.0 (#374) | #307 | `oracle_capi.rs`, `write_oracle.rs` |
| `fs.bcachefs export PATH DEST`: one regular file, or with `--recursive` a directory tree through the shared tree transfer, subvolumes and snapshots entered, each item reported; `--preserve=links,times` keeps hard links, symlink targets (never followed) and the stored access and modification times (`--features cli`) | Supported | 0.5.0 (#342); exit-status compatibility 0.5.0 (#714) | #706 | `tests/cli/test-export-tree.sh`, `tests/cli/test-export.sh`, `cli_export_tree_args.rs`, `cli::fs::tests::tree_export_preserves_its_status_and_report_contract` |
| `fs.bcachefs import SOURCE PATH`: one local file or stdin, staged beside PATH, committed through the journal and published by one rename; `--replace` replaces in the same transaction, `--verify` reads back through a fresh open (`--features cli`) | Supported | 0.5.0 (#439) | #283 | `tests/cli/test-import.sh`, `write_oracle.rs` (`cli_import*`) |
| `fs.bcachefs export --preserve=xattrs`: every file's and directory's extended attributes, name and value, carried to the host for a tree or a single file; an attribute the host cannot hold (`trusted.*` without privilege) refuses its item by name with a nonzero exit, never dropped (`--features cli`) | Supported | 0.5.0 (#457) | #285 (import, #443) | `tests/cli/test-export-xattrs.sh`, `cli_export_tree_args.rs` |
| `fs.bcachefs write --atomic PATH`: staged beside PATH through the journal and put in place by one rename in one journal entry, so a crash leaves the old file or the new one; keeps mode, owner and xattrs; refuses (exit 3, nothing written) a file with several names or one whose removal does not fit one journal entry (`--features cli`) | Supported | 0.5.0 (#777) | #777 | `tests/cli/test-write.sh`, `oracle_write_local.rs` (`an_atomic_write_*`) |
| The shared three layers (`fs_core::layers`, rust-fs-core 0.5): `volume::Volume` implements `VolumeAPI` and `OpenVolume` (every superblock copy, geometry in buckets, health, encrypted and multi-device volumes refused by name), `PrimitiveAPI` (superblock copies, the layout, journal buckets and btree roots as structures) and `FileAPI` over the strict reader, names by their bytes | Supported | 0.5.0 | #690 | `oracle_conformance.rs` |
| The shared `SalvageAdapter` (`salvage::adapter::BcachefsSalvage`): walks in file order with holes, unwritten and inline runs, compressed extents decoded by `read_encoded` with their checksums checked, named parent claims (one per hard link); cluster steps and geometry hypotheses are listed missing | Supported | 0.5.0 | #690 | `oracle_conformance.rs` |
| `fs.bcachefs import --recursive`: a local tree through the shared tree import, directories made or merged, each file staged and published as one import is, every item reported, a refused name or an existing file without `--replace` reported per item with a nonzero exit; `--preserve=links,times` retains hard links, symlink targets and stored access and modification times representable by the filesystem's time base, while `--preserve=sparse` refuses affected items; a long run of journalled commits on a freshly formatted image is limited by #490 (`--features cli`) | Supported | 0.5.0 (#488) | #283, #284, #490 | `tests/cli/test-import-tree.sh`, `write_oracle.rs` (`cli_tree_imports_are_read_by_the_reference`) |
| `fs.bcachefs import --preserve=xattrs`: every file's and directory's extended attributes, name and value, set from the host for one file or a tree; a namespace other than `user.*` or `trusted.*`, or a value one key cannot hold, refuses its item by name with a nonzero exit, never dropped (`--features cli`) | Supported | 0.5.0 (#488) | #285 | `tests/cli/test-import-xattrs.sh`, `write_oracle.rs` (`cli_imported_attributes_are_listed_by_the_reference`) |
| `fs.bcachefs ls --recursive` (`-R`) and `tree`: bounded, byte-sorted iterative walk, partial reports, snapshot-aware revisit detection | Supported | 0.5.0 (#304) | #260 | `tests/cli/test-ls-recursive.sh`, `write_oracle.rs` |
| Primitive evidence: every superblock copy with its own verdict, the layout at sector 7, the copy a reader chooses and where valid copies disagree (`primitive::survey_superblocks`) | Supported | 0.5.0 | | `oracle_primitive.rs` |
| Primitive evidence: a btree node read at any offset, every bset's checksum verdict, and every key that still decodes beside the damage (`primitive::inspect_node`) | Supported | 0.5.0 | | `oracle_primitive.rs` |
| Primitive evidence: every btree node on the device found by its magic, older versions the live tree no longer reaches included, resumable (`primitive::scan_nodes`), and the nodes the live tree reaches with where that walk breaks (`primitive::live_nodes`) | Supported | 0.5.0 | | `oracle_primitive.rs` |
| Primitive evidence: every journal entry in the journal buckets, a torn entry listed with its verdict and its bucket read past it, and the roots each entry records (`primitive::survey_journal`) | Supported | 0.5.0 | | `oracle_primitive.rs` |
| Salvage: find candidates, every inode in every inodes-btree node on the device, live or superseded by an older node version, with its node, bset and checksum verdict (`salvage::Salvage::find_candidates`) | Supported | 0.5.0 | | `oracle_salvage.rs` |
| Salvage: walk extents, a candidate's extent keys from every node version as file pieces, snapshots' ancestors and reflinked data followed, holes, conflicts and unreadable ranges named (`Salvage::walk_extents`) | Supported | 0.5.0 | | `oracle_salvage.rs` |
| Salvage: rebuild the tree from every directory entry found, orphans and conflicting parents named, hard links allowed up to the link count (`Salvage::rebuild_tree`) | Supported | 0.5.0 | | `oracle_salvage.rs` |
| Salvage: report damage to superblock copies, the layout, journal entries, btree nodes and live-tree pointers, and unreadable ranges (`Salvage::report_damage`) | Supported | 0.5.0 | | `oracle_salvage.rs` |
| Salvage: read by extent and materialize from a plan to a caller's writer, every output range named by its source, and data that does not decode reported missing, never passed off as zeros (`Salvage::read_extent`, `plan`, `materialize`) | Supported | 0.5.0 | | `oracle_salvage.rs` |
| Salvage of an encrypted or multi-device volume | Refused | 0.5.0 | #690 | `oracle_salvage.rs` |
| `fs.bcachefs export PATH DEST [--replace]`: bounded regular-file export, SHA-256 report, raw stdout and complete-file publication | Supported | 0.5.0 (#344) | #282; recursive trees blocked in #342 | `tests/cli/test-export.sh`, `tests/cli/test-export-kernel.sh`, `tests/cli/test-export-docs.sh` |
| `fs.bcachefs stat PATH`: the shared stat shape -- inode, type, mode, owner, links, size, allocated bytes and all four times as seconds plus nanoseconds, a symlink's target unfollowed, non-UTF-8 paths as bytes; snapshot, sectors, named flags, generation and options under `bcachefs`; device numbers null | Supported | 0.5.0 (#308) | #251 | `tests/cli/test-stat-tree.sh`, `write_oracle.rs` |
| `fs.bcachefs` namespace verbs (`mkdir`, `rm`, `rmdir`, `mv`, `ln`) refused by the volume's state (a directory that is not empty, a name already there, a missing target, a part of the path that is not a directory): exit 4, `refused`, as the CLI contract has it; `Error::is_state_refusal` tells those refusals from damage | Supported | 0.5.0 (#394) | #394 | `error::tests::a_state_refusal_is_told_apart_from_damage`, `tests/cli/test-write.sh` |
| `fs.bcachefs` reading verbs (`ls`, `ls -R`, `stat`, `read`, `export`, `export --recursive`) on a missing path: exit 1 with `"kind": "not_found"` in the JSON error, as the CLI contract has it | Supported | 0.5.0 (#404) | #404 | `cli::fs::tests::a_missing_path_is_the_not_found_kind`, `tests/cli/test-read.sh`, `test-stat-tree.sh`, `test-ls-recursive.sh` |
| Global `fs.bcachefs --offset BYTES` selects a filesystem inside a whole-disk image for every verb, including write preflight and journalled writes | Supported (writes experimental) | 0.5.0 (#302) | #295 | `tests/cli/test-offset.sh`, `tests/cli/test-write.sh`, `write_oracle.rs` |
| Per-test outcome lists preserve the names and verdicts of parallel tests whose output splits their libtest lines | Supported | 0.5.0 (#863) | #856, #707 | `tests/scripts/test-outcomes.sh` |
| Private test scratch cleanup and forwarded-signal child status | Supported | 0.5.0 (#538) | #531 | `tests/scripts/test-scratch-run-cleans-up.sh` |
| `fs.bcachefs get [KEY]` and identical `info [KEY]`: shared JSON/text properties, dotted selection and pre-open exit-3 `set`/`resize` refusals | Supported | 0.5.0 | #294 | `tests/cli/test-get.sh` against VM reference printer/lister reports |
| `fs.bcachefs read PATH [-o FILE]`, with `cat` as an identical alias: chunked regular-file reads, atomic extraction and symlink refusal naming the target | Supported | 0.5.0 (#296) | #292 | `tests/cli/test-read.sh`, `tests/cli/test-read-docs.sh` |
| `fs.bcachefs write PATH`, with `put` as an identical alias: stdin or `--from FILE`, creation mode, in-place or journalled commits, and read-only refusal checks | Experimental | 0.5.0 (#298) | #293 | `tests/cli/test-write.sh`, `tests/cli/test-write-docs.sh`, `write_oracle.rs` |
