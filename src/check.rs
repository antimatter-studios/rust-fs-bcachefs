//! A read-only checker: what a filesystem's own structures say about each
//! other, without repairing anything.
//!
//! Checked: the superblock and its checksum; every btree this reader knows,
//! node by node (magic, sequence, checksums, key order, keys inside each
//! node's range); a size, a snapshot, a position or value lengths a key's
//! btree does not allow; every directory entry against the inode it names (it
//! exists, its type agrees, its directory is a directory); every inode's
//! link count against the entries that name it; every extent against its
//! inode (it exists, the extent does not start past the end of the file,
//! it does not overlap the extent before it); every data extent's checksum;
//! that every key is at a snapshot the snapshots btree has; every snapshot
//! tree against its master subvolume, every snapshot against its tree's
//! root and its skiplist against its ancestors; every xattr
//! against its inode (it exists, the xattr is reachable from its name's
//! hash slot); every inode's back-reference to the entry naming it; every
//! inode's has-options flag against its option fields; every directory's
//! size (0), every inode's journal sequence against the journal's newest,
//! and every inode's sector count against what its extents add up to. Entries, inodes
//! and link counts are judged as each subvolume sees them through its
//! snapshot's chain, and an entry naming a subvolume against the
//! subvolumes btree. Every reflinked extent is followed into the reflink
//! btree: its range is covered, each indirect extent's refcount is the
//! number of pointers into it, and its data is checked as an extent's is.
//! A filesystem not shut down cleanly is checked through the replay of its
//! journal, as it would be read.
//!
//! Of the allocation btrees, each bucket's generation in bucket_gens is
//! checked against its alloc key, each data extent has its backpointer with
//! matching value (a piece of a compressed region aside), each backpointer
//! is in a bucket with an alloc key, each bucket holding data is a user
//! bucket in its alloc key, the freespace btree holds exactly the buckets
//! with no alloc key or a free one,
//! the fragmentation lru holds an entry for each partly filled bucket and
//! nothing else, the need_discard btree a key for each bucket waiting for
//! discard and nothing else, each btree's own accounting key holds its
//! nodes, and the device's accounting by data type is
//! what its alloc keys add up to. These are made on a filesystem shut down
//! cleanly only: after a crash the allocation btrees can lag the rest, as
//! the reference leaves them, and the reference rebuilds them in recovery.
//!
//! It is a subset of what the reference checker checks (the rest of
//! allocation, accounting, backpointers, freespace and lru are not), and
//! the tests hold it to that: wherever it reports a problem, so does the
//! reference (tests in the guest), and on every clean fixture it reports
//! none.

use std::collections::{BTreeMap, BTreeSet};

use crate::bkey::{key_type, Bkey, Bpos};
use crate::btree::{self, btree_id};
use crate::error::{Error, Result};
use crate::extent::DataExtent;
use crate::inode::{
    Dirent, Inode, InodeV3Raw, INODE_HAS_ACCESS_ACL, INODE_HAS_OPTIONS, OPTION_FIELDS, ROOT_INO,
};
use crate::journal::{self, Replay};
use crate::superblock::{Superblock, Version};
use crate::util::{le32, le64};
use fs_core::BlockRead;

/// The snapshots and subvolumes btrees (S1 11.3) and their key types (S1
/// 11.5), as the reader reads them (src/fs.rs).
const SUBVOLUMES: u8 = 8;
const SNAPSHOTS: u8 = 9;
const KEY_SUBVOLUME: u8 = 21;
const KEY_SNAPSHOT: u8 = 22;
/// The snapshot_trees btree and its key type, at `0:tree`: the master
/// subvolume in the low half of the value's word, the root snapshot in the
/// high half. In a snapshot's value, `tree` is the high half of the third
/// word, and the three skiplist entries follow the depth, from the high
/// half of the fourth word (S3 + S4: the lister beside the key bytes of
/// the kernel image, docs/clean-room.md).
const SNAPSHOT_TREES: u8 = 15;
const KEY_SNAPSHOT_TREE: u8 = 31;
const TREE_ROOT: usize = 4;
const SNAP_TREE: usize = 20;
const SNAP_SKIPLIST: usize = 28;
/// A snapshot's two child ids, its second word, and its depth, the low half
/// of its fourth word: how many parents it has (S3: the reference's lister
/// beside the key bytes, and its reports in #466, #468).
const SNAP_CHILDREN: usize = 8;
const SNAP_DEPTH: usize = 24;
/// A snapshot's subvolume, the low half of its third word, and its subvol
/// flag, bit 1 of its first word: set exactly when the subvolume is
/// nonzero (S3: one bit flipped at a time on the kernel image's snapshots,
/// docs/clean-room.md).
const SNAP_SUBVOL: usize = 16;
const SNAP_FLAG_SUBVOL: u32 = 1 << 1;
/// A subvolume's `fs_parent`, the high half of its value's third word
/// (`creation_parent` is the low half), and the subvolume_children btree,
/// a `set` key at `fs_parent:id` for each subvolume with a parent (S3).
const SUBVOL_FS_PARENT: usize = 20;
/// The snapshot a subvolume claims. Bytes 4..8 of its value, as the reference
/// printer's `snapshot id` shows on every fixture (S3, #521).
const SUBVOL_SNAPSHOT: usize = 4;
const SUBVOLUME_CHILDREN: u8 = 19;
/// A subvolume's state word, and a snapshot's reserved pad word, and the
/// shortest subvolume the reference does not refuse for its size (the guest
/// probe of 2026-11-02, docs/clean-room.md, #465, #469).
const SUBVOL_STATE: usize = 40;
const SUBVOL_MIN_BYTES: usize = 16;
const SNAP_PAD: usize = 60;
/// A subvolume's reserved pad word, a snapshot's state word, and the shortest
/// snapshot the reference does not refuse for its size (the guest probes of
/// 2026-11-03, docs/clean-room.md, #487).
const SUBVOL_PAD: usize = 44;
const SNAP_STATE: usize = 56;
const SNAP_MIN_BYTES: usize = 24;
/// The state words the reference key editor stores for each name it accepts.
const SUBVOL_LIVE: u32 = 0x4ad5_447e;
const SUBVOL_UNLINKED: u32 = 0x2d35_8e8f;
const SUBVOL_DELETED: u32 = 0x3c6b_2d4c;
const SUBVOL_STATES: [u32; 3] = [SUBVOL_LIVE, SUBVOL_UNLINKED, SUBVOL_DELETED];
const SNAP_LIVE: u32 = 0x757c_47a2;
const SNAP_WILL_DELETE: u32 = 0x3316_a8d2;
const SNAP_NO_KEYS: u32 = 0x372b_5a01;
const SNAP_DELETED: u32 = 0x7cd4_a225;
const SNAP_STATES: [u32; 4] = [SNAP_LIVE, SNAP_WILL_DELETE, SNAP_NO_KEYS, SNAP_DELETED];
/// The most bits a state word may be from one of those and still be counted
/// as a flip of it, and still be corrected to it.
const STATE_FLIP_BITS: u32 = 2;
const STATE_NEAR_BITS: u32 = 6;
/// Below this format version the reference says nothing of an unset word, and
/// nothing of a word that is no flip of a state, but a subvolume's near none.
const STATE_REQUIRED_FROM: Version = Version((1 << 10) | 39);
/// The bucket_gens btree, and its key type: 256 buckets' generations a
/// key, one byte each, at `dev:bucket >> 8` (S8).
const BUCKET_GENS: u8 = 14;
const KEY_BUCKET_GENS: u8 = 30;
/// The backpointers btree, and its key type: a data pointer's backpointer
/// sits at `dev:sector << 16` (S8).
const BACKPOINTERS: u8 = 13;
const KEY_BACKPOINTER: u8 = 28;
/// An alloc_v4 key's data type, byte 6 of its second word, and the type of
/// a bucket holding file data (docs/clean-room.md, "Allocating space").
const ALLOC_DATA_TYPE: usize = 14;
/// alloc_v4's stripe-sector count, observed at value bytes 56..58 by
/// changing one field at a time and reading the reference checker's verdict.
/// alloc_v4's dirty sectors: word 2's low half (docs/clean-room.md).
const ALLOC_DIRTY_SECTORS: usize = 16;
/// alloc_v4's flags, byte 0 of word 1, and bit 0 that says the bucket
/// waits for discard: a replay that already discarded it leaves the data
/// type set and clears this (aged.img's bucket 17:41).
const ALLOC_FLAGS: usize = 8;
const NEED_DISCARD_FLAG: u16 = 0x1;
const ALLOC_STRIPE_SECTORS: usize = 56;
/// alloc_v4's stripe refcount, the low half of word 5 (docs/clean-room.md),
/// and the data type of a stripe's bucket, the only one a nonzero refcount
/// is accepted on (#880).
const ALLOC_STRIPE_REFCOUNT: usize = 40;
const DATA_STRIPE: u8 = 7;
/// The data types the reference was seen to refuse a stripe refcount on:
/// sb, journal, btree, user and need_discard (#880), and free (#901).
const STRIPE_REFCOUNT_REFUSED_ON: [u8; 6] = [0, 1, 2, 3, 4, 9];
const DATA_SUPERBLOCK: u8 = 1;
const DATA_JOURNAL: u8 = 2;
const DATA_BTREE: u8 = 3;
const DATA_USER: u8 = 4;
/// The lru btree, and the key type of its entries: a partly filled bucket's
/// fragmentation entry sits at `(1 << 61 | dirty * 2^31 / bucket_size) :
/// bucket`, the top three bits of the inode field naming the lru (S8).
const LRU: u8 = 10;
const KEY_SET: u8 = 25;
const LRU_FRAGMENTATION: u64 = 1;
/// The need_discard btree, and the data type of a bucket waiting for
/// discard: its key sits at `journal_seq_empty : bucket`, the sequence
/// number word 6 of the bucket's alloc key (S8; every need_discard bucket
/// of the reference's fixtures has its key there).
const NEED_DISCARD: u8 = 12;
const DATA_NEED_DISCARD: u8 = 9;
/// The freespace btree: a run of free buckets is a `set` key at
/// `dev:end`, `size` buckets long (docs/clean-room.md, "Allocating
/// space"). Whether a run's position carries a bucket's generation once it
/// reaches 16 is unobserved, so free space is not judged past that.
const FREESPACE: u8 = 11;
const FREESPACE_GEN_UNOBSERVED: u8 = 16;
/// The accounting btree, its key type, and the kind of key that accounts
/// for a device's buckets of one data type: the position's first byte is
/// the kind, then the device and the data type, byte by byte; the value
/// is buckets, sectors, fragmented (S8).
const ACCOUNTING: u8 = 20;
const KEY_ACCOUNTING: u8 = 34;
const ACCT_DEV_DATA_TYPE: u64 = 3;
/// The kind of accounting key that counts what a btree holds in one
/// snapshot: the snapshot id at bits 24..56, its bytes little-endian in the
/// big-endian position (the reference kernel's snapshot 4294967294 is
/// 0xfeffffff there), the btree's id at bits 16..24;
/// its value is keys, bytes at the unpacked size, data sectors (S8).
const ACCT_SNAPSHOT_BTREE: u64 = 5;
const UNPACKED_KEY_BYTES: u64 = 40;
/// Keys the per-snapshot counters leave out: the kernel module's image
/// holds a whiteout in inodes and dirents and an extent whiteout in extents
/// at one snapshot, and each counter there is one key and 40 bytes short of
/// counting them.
const UNCOUNTED_KEY_TYPES: [u8; 3] = [
    key_type::DELETED,
    key_type::WHITEOUT,
    key_type::EXTENT_WHITEOUT,
];
/// The kind of accounting key that is a btree's own, which the lister
/// prints as `btree`: the btree's id in the byte below the kind, and its
/// value is node sectors, nodes and interior nodes (#381).
const ACCT_BTREE: u64 = 6;
/// The kind of a compression type's accounting key (S4, #105).
const ACCT_COMPRESSION: u64 = 4;
/// The kind of accounting key that counts one inode's usage, which the
/// lister prints as `inum` (S8: the reference's own journal carries
/// `inum -1 -14 -14`). The reference does not judge its total's sign:
/// counter 0 at -1099511627775 (#588, block4k) and counter 1 at
/// -2938438894180292487 (#701, default and block4k) were both clean
/// under its `fsck -n`.
const ACCT_INUM: u64 = 8;
/// The logged_ops, reconcile_work and reconcile_work_phys btrees.
const LOGGED_OPS: u8 = 17;
const RECONCILE_WORK: u8 = 18;
const RECONCILE_WORK_PHYS: u8 = 24;
const RECONCILE_SCAN: u8 = 23;
/// Every reconcile btree, in the documented order: reconcile_work,
/// reconcile_hipri, reconcile_pending, reconcile_scan, reconcile_work_phys and
/// reconcile_hipri_phys (S1 11.3).
const RECONCILE_TREES: [u8; 6] = [18, 21, 22, 23, 24, 25];
const KEY_COOKIE: u8 = 3;
/// Common type allowances from the complete, one-key-per-image reference
/// matrix (#305, docs/clean-room.md). Deleted keys do not survive merging
/// and keep their earlier allowance. Type 40 is 1.40's `inline_data_v2`,
/// allowed only in the extents btree, as type 17 is.
const KEY_TYPES_ANYWHERE: [u8; 5] = [
    key_type::DELETED,
    key_type::WHITEOUT,
    key_type::ERROR,
    KEY_COOKIE,
    KEY_SET,
];
/// Every documented btree's additional types, from the reference's
/// complete printed verdicts, not its implementation. Empty rows still
/// participate in checking: they permit only the common types above.
const KEY_TYPES_ALLOWED: &[(u8, &[u8])] = &[
    (
        btree_id::EXTENTS,
        &[6, 7, 15, 17, 36, key_type::INLINE_DATA_V2],
    ),
    (btree_id::INODES, &[8, 9, 23, 29]),
    (btree_id::DIRENTS, &[4, 10]),
    (btree_id::XATTRS, &[4, 11]),
    (btree_id::ALLOC, &[12, 20, 24, 27]),
    (5, &[13]), // quotas
    (6, &[14]), // stripes
    (btree_id::REFLINK, &[16, 19]),
    (SUBVOLUMES, &[KEY_SUBVOLUME]),
    (SNAPSHOTS, &[KEY_SNAPSHOT]),
    (LRU, &[]),
    (FREESPACE, &[]),
    (NEED_DISCARD, &[]),
    (BACKPOINTERS, &[KEY_BACKPOINTER]),
    (BUCKET_GENS, &[KEY_BUCKET_GENS]),
    (SNAPSHOT_TREES, &[KEY_SNAPSHOT_TREE]),
    (16, &[]), // deleted_inodes
    (LOGGED_OPS, &[32, 33, 35, 37, 39]),
    (RECONCILE_WORK, &[]),
    (19, &[]), // subvolume_children
    // Type 50 has no name: the reference passed a re-stamped node holding it
    // (nightly run 42475842401, #615).
    (ACCOUNTING, &[KEY_ACCOUNTING, 50]),
    (21, &[]),                // reconcile_hipri
    (22, &[]),                // reconcile_pending
    (23, &[KEY_BACKPOINTER]), // reconcile_scan
    (RECONCILE_WORK_PHYS, &[]),
    (25, &[]),                // reconcile_hipri_phys
    (26, &[]),                // bucket_to_stripe
    (27, &[KEY_BACKPOINTER]), // stripe_backpointers
    (28, &[38]),              // damage
];
/// A dirent's type when it names a subvolume (the lister's `type subvol`).
const DT_SUBVOL: u8 = 16;
/// Deeper than any snapshot tree; a parent cycle stops here.
const MAX_SNAPSHOT_DEPTH: usize = 1024;
/// The superblock's clean field: flags u32, two u16 clocks, then the
/// journal sequence of the clean shutdown (src/superblock.rs).
const FIELD_CLEAN: u32 = 6;
/// The key types of the extents btree whose size an inode's sector count
/// adds up: extent, reservation, reflink_p, inline_data and its 1.40 form,
/// inline_data_v2, and an `error` extent (S3: the lister's `bi_sectors`
/// against its extents, for every inode of every listed fixture, #221;
/// reference 1.40.2 reports `incorrect i_sectors` against an error
/// extent's size, #993).
const SECTOR_KEYS: [u8; 6] = [
    key_type::EXTENT,
    key_type::ERROR,
    key_type::RESERVATION,
    key_type::REFLINK_P,
    key_type::INLINE_DATA,
    key_type::INLINE_DATA_V2,
];
/// How far past the newest journal sequence written an inode's may be
/// before it is in the future. The reference compares with the sequence
/// its own journal is at while it checks: after an unclean shutdown it
/// skips 64 past the last entry read (S1 1.3), and its own run advanced at
/// most 6 more on any fixture (S3: each fixture's `fsck` record, from
/// "recovering from ... journal seq N" to "clean shutdown complete").
/// Beyond 128 past, no journal of the reference's is there yet.
const JOURNAL_SEQ_SLACK: u64 = 128;

/// One thing found wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// A short, stable name for the kind of problem.
    pub kind: &'static str,
    /// What and where.
    pub detail: String,
}

/// What the checker found.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub problems: Vec<Problem>,
    /// Inodes, directory entries and extents looked at.
    pub inodes: u64,
    pub dirents: u64,
    pub extents: u64,
    /// Whether the journal was replayed to check the filesystem.
    pub replayed: bool,
}

impl Report {
    pub fn clean(&self) -> bool {
        self.problems.is_empty()
    }

    fn add(&mut self, kind: &'static str, detail: impl Into<String>) {
        self.problems.push(Problem {
            kind,
            detail: detail.into(),
        });
    }
}

/// Check the filesystem on `dev`. An `Err` is a filesystem this checker
/// cannot check at all (not bcachefs, encrypted, several devices); every
/// problem it can name is in the report.
pub fn check(dev: &dyn BlockRead) -> Result<Report> {
    let mut r = Report::default();
    let (sb, sector) = match Superblock::read_selected(dev) {
        Ok((sb, sector, failed)) => {
            // A copy that does not read is damage even when another copy
            // does: the next torn write has one fewer to fall back on.
            for (sector, e) in failed {
                r.add("superblock_copy", format!("copy at sector {sector}: {e}"));
            }
            (sb, sector)
        }
        Err(e @ (Error::BadChecksum { .. } | Error::BadMagic { .. } | Error::Corrupt(_))) => {
            r.add("superblock", format!("no usable superblock: {e}"));
            return Ok(r);
        }
        Err(e) => return Err(e),
    };
    if sb.field(2).is_some() {
        return Err(Error::Unsupported("the filesystem is encrypted".into()));
    }
    if sb.nr_devices != 1 {
        return Err(Error::Unsupported(format!("{} devices", sb.nr_devices)));
    }
    // Nothing but superblocks yet: nothing else to read (#505).
    if sb.never_started() {
        never_started::judge(&sb, sector, dev, &mut r);
        return Ok(r);
    }
    // A superblock the reference refuses: it reads no further, and what the
    // superblock says cannot be taken to read the rest by (#533).
    let copies_failed = r.problems.len();
    started_superblock::judge(&sb, sector, dev, &mut r);
    if r.problems.len() > copies_failed {
        return Ok(r);
    }
    // Through the journal after an unclean shutdown, and after a clean one
    // whose superblock records a root that will not read (#166).
    let replay = match btree::journal_for(dev, &sb) {
        Ok(rp) => {
            r.replayed = rp.is_some();
            rp
        }
        Err(e) => {
            r.add("journal", e.to_string());
            return Ok(r);
        }
    };

    // Every node of every btree with a root.
    let roots: Vec<u8> = match &replay {
        Some(rp) => rp.roots.iter().map(|(id, _, _)| *id).collect(),
        None => sb.btree_roots()?.iter().map(|x| x.btree_id).collect(),
    };
    let mut trees: BTreeMap<u8, Vec<Bkey>> = BTreeMap::new();
    for &id in &roots {
        match walk_checked(dev, &sb, id, replay.as_ref(), &mut r) {
            Some(keys) => {
                trees.insert(id, keys);
            }
            None => continue,
        }
    }
    check_accounting_underflow(&trees, &mut r);
    check_replicas_entries(&trees, &sb, &mut r);
    if sb.is_clean() {
        check_replicas_counters(&trees, &sb, &mut r);
        check_inode_count(&trees, &mut r);
        check_compression_accounting(&trees, &mut r);
    }
    // A btree's own accounting key (#381, #741). Like the other allocation
    // figures, only on a filesystem shut down cleanly.
    if sb.is_clean() {
        check_btree_counters(
            &trees,
            u64::from(sb.btree_node_size()),
            |id| btree::node_counts(dev, &sb, id, replay.as_ref()),
            &mut r,
        );
    }
    // A btree's per-snapshot counters (#163). Clean only, as above.
    if sb.is_clean() {
        check_snapshot_accounting(&trees, &mut r);
    }
    // A snapshot two subvolumes claim (#521). Clean only, as above.
    if sb.is_clean() {
        snapshot_claims(&trees, &mut r);
    }
    // A snapshot's state against the rest of the filesystem (#487). Clean
    // only, as above.
    let unavailable_subvolumes = if sb.is_clean() && sb.version >= STATE_REQUIRED_FROM {
        snapshot_states(&trees, &mut r);
        subvolume_states(&trees, &mut r)
    } else {
        BTreeSet::new()
    };
    // The reconcile btrees' keys against the extents waiting on background
    // work (#163). Clean only, as above.
    if sb.is_clean() {
        check_reconcile_work(&trees, &mut r);
    }
    for (id, allowed) in KEY_TYPES_ALLOWED {
        for k in trees.get(id).into_iter().flatten() {
            if !KEY_TYPES_ANYWHERE.contains(&k.key_type) && !allowed.contains(&k.key_type) {
                let at = format!("btree {}: key {} ", journal::btree_name(*id), k.pos);
                // The key-field checks already recognized a few wrong-type
                // pairs. Keep one finding for that exact key, under the
                // same type code the complete reference matrix requires.
                if let Some(problem) = r
                    .problems
                    .iter_mut()
                    .find(|p| p.kind == "bkey_invalid_type_for_btree" && p.detail.starts_with(&at))
                {
                    problem.kind = "invalid_bkey";
                    continue;
                }
                r.add(
                    "invalid_bkey",
                    format!(
                        "btree {}: key {} is of type {}, which the btree does not hold",
                        journal::btree_name(*id),
                        k.pos,
                        k.key_type
                    ),
                );
            }
        }
    }

    // Snapshots (#139): each snapshot's parent, from the snapshots btree,
    // and each subvolume's root inode and snapshot. A key is seen by a
    // snapshot when it sits on that snapshot's chain, the nearest one
    // winning and a whiteout hiding; everything below is judged as each
    // subvolume sees it.
    let parents: BTreeMap<u32, u32> = trees
        .get(&SNAPSHOTS)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_SNAPSHOT && k.value.len() >= 8)
        .map(|k| (k.pos.offset as u32, (le64(&k.value, 0) >> 32) as u32))
        .collect();
    let subvolumes: BTreeMap<u32, (u64, u32)> = trees
        .get(&SUBVOLUMES)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_SUBVOLUME && k.value.len() >= 16)
        .map(|k| {
            (
                k.pos.offset as u32,
                (le64(&k.value, 8), (le64(&k.value, 0) >> 32) as u32),
            )
        })
        .collect();
    let root_snapshot = trees
        .get(&btree_id::INODES)
        .into_iter()
        .flatten()
        .find(|k| k.pos.inode == 0 && k.pos.offset == ROOT_INO && k.key_type == key_type::INODE_V3)
        .map(|k| k.pos.snapshot);
    // A key at a snapshot the snapshots btree does not have cannot be
    // placed; without a snapshots btree, every key is at the root's.
    let known = |snap: u32| {
        if parents.is_empty() {
            root_snapshot.is_none_or(|r| r == snap)
        } else {
            parents.contains_key(&snap)
        }
    };
    let unplaced = [
        btree_id::EXTENTS,
        btree_id::INODES,
        btree_id::DIRENTS,
        btree_id::XATTRS,
    ]
    .iter()
    .filter_map(|id| trees.get(id).map(|keys| (*id, keys)))
    .flat_map(|(id, keys)| keys.iter().map(move |k| (id, k)))
    .find(|(_, k)| !known(k.pos.snapshot));
    if let Some((id, k)) = unplaced {
        r.add(
            "snapshots",
            format!(
                "btree {}: key {} is at snapshot {}, which the snapshots btree does not have",
                journal::btree_name(id),
                k.pos,
                k.pos.snapshot
            ),
        );
    }
    let chain = |snap: u32| {
        let mut out = vec![snap];
        let mut at = snap;
        while let Some(&p) = parents.get(&at) {
            if p == 0 || out.len() >= MAX_SNAPSHOT_DEPTH || out.contains(&p) {
                break;
            }
            out.push(p);
            at = p;
        }
        out
    };
    snapshot_links(&trees, &parents, &subvolumes, &mut r);
    snapshot_subvol_flags(&trees, &mut r);
    subvolume_children(&trees, &mut r);
    // Each subvolume's snapshot, and the root directories it holds; with no
    // subvolumes btree, the root inode's snapshot alone.
    let mut views: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    for (root, snap) in subvolumes.values() {
        views.entry(*snap).or_default().push(*root);
    }
    if views.is_empty() {
        views.insert(root_snapshot.unwrap_or(u32::MAX), vec![ROOT_INO]);
    }

    // Every version of each inode and each dirent slot, by position.
    let mut inode_keys: BTreeMap<u64, Vec<&Bkey>> = BTreeMap::new();
    for k in trees.get(&btree_id::INODES).into_iter().flatten() {
        if k.pos.inode == 0 {
            inode_keys.entry(k.pos.offset).or_default().push(k);
        }
    }
    let mut dirent_keys: BTreeMap<(u64, u64), Vec<&Bkey>> = BTreeMap::new();
    for k in trees.get(&btree_id::DIRENTS).into_iter().flatten() {
        dirent_keys
            .entry((k.pos.inode, k.pos.offset))
            .or_default()
            .push(k);
    }
    let mut xattr_keys: BTreeMap<(u64, u64), Vec<&Bkey>> = BTreeMap::new();
    for k in trees.get(&btree_id::XATTRS).into_iter().flatten() {
        xattr_keys
            .entry((k.pos.inode, k.pos.offset))
            .or_default()
            .push(k);
    }
    // A subvolume's root is named by an entry in its parent that names
    // the subvolume, not the inode. Its first word's low half is the
    // subvolume and its high half the parent (S3 + S4), so the subvolume
    // this root inode is, at its own snapshot, says what points back.
    let subvolume_ids: BTreeMap<(u64, u32), u32> = subvolumes
        .iter()
        .map(|(id, (root, snapshot))| ((*root, *snapshot), *id))
        .collect();
    // Every inode key decoded once; a key that does not decode is named.
    let mut decoded: BTreeMap<Bpos, Inode> = BTreeMap::new();
    for k in trees.get(&btree_id::INODES).into_iter().flatten() {
        if k.key_type != key_type::INODE_V3 {
            continue;
        }
        match Inode::from_key(k) {
            Ok(i) => {
                decoded.insert(k.pos, i);
            }
            Err(e) => r.add("inode", format!("{}: {e}", k.pos)),
        }
    }
    r.inodes = decoded.len() as u64;
    // What the extents of each inode add up to (#221), and the newest
    // journal sequence written: the replayed journal's, or the clean
    // shutdown's.
    let extent_sums = ExtentSums::of(trees.get(&btree_id::EXTENTS).into_iter().flatten());
    let newest_seq = match &replay {
        Some(rp) => Some(rp.seq),
        None => sb
            .field(FIELD_CLEAN)
            .filter(|f| f.body.len() >= 16)
            .map(|f| le64(&f.body, 8)),
    };
    // The has-options flag (#163, #379): bit 12 of bi_flags is set exactly
    // when the inode carries an option, set on it or inherited (S3 + S4, #142).
    // The reference also counts `project`, `nocow` and `inodes_32bit`, and
    // `casefold` on a directory only (docs/clean-room.md).
    for k in trees.get(&btree_id::INODES).into_iter().flatten() {
        if k.key_type != key_type::INODE_V3 || !decoded.contains_key(&k.pos) {
            continue;
        }
        let Ok(raw) = InodeV3Raw::parse(&k.value) else {
            continue;
        };
        let set = |f: &str| raw.field(f).unwrap_or(0) != 0;
        let has = OPTION_FIELDS.iter().any(|f| set(f))
            || ["project", "nocow", "inodes_32bit"].iter().any(|f| set(f))
            || (raw.mode() & 0o170000 == 0o040000 && set("casefold"));
        let flagged = raw.flags & INODE_HAS_OPTIONS != 0;
        if has != flagged {
            r.add(
                "inode_has_inode_opts_flag_wrong",
                format!(
                    "inode {}: the has-options flag is {}, and it {} options",
                    k.pos,
                    if flagged { "set" } else { "clear" },
                    if has { "has" } else { "has no" }
                ),
            );
        }
        inode_metadata(k, &raw, &decoded[&k.pos], &extent_sums, newest_seq, &mut r);
    }
    access_acl_flags(
        trees.get(&btree_id::INODES).map_or(&[], Vec::as_slice),
        trees.get(&btree_id::XATTRS).map_or(&[], Vec::as_slice),
        &decoded,
        &mut r,
    );
    // The inode a snapshot sees at `ino`.
    let inode_seen = |chain: &[u32], ino: u64| -> Option<&Inode> {
        let k = nearest(chain, inode_keys.get(&ino)?)?;
        decoded.get(&k.pos)
    };
    if root_snapshot.is_none() {
        r.add("root_inode", "the root directory's inode is missing");
    }
    // A subvolume's root inode names that subvolume in bi_subvol (#834): the
    // reference's "subvol root has wrong bi_subvol field: got #, should be #".
    // Only a live subvolume: the reference handles an unlinked or deleted one
    // before it looks at the root.
    let live = |id: &u32| {
        trees.get(&SUBVOLUMES).into_iter().flatten().any(|k| {
            k.key_type == KEY_SUBVOLUME
                && k.pos.offset == u64::from(*id)
                && k.value.len() >= SUBVOL_STATE + 4
                && le32(&k.value, SUBVOL_STATE) == SUBVOL_LIVE
        })
    };
    for (id, (root, snap)) in subvolumes.iter().filter(|(id, _)| live(id)) {
        let Some(k) = inode_keys
            .get(root)
            .and_then(|ks| nearest(&chain(*snap), ks))
            .filter(|k| k.key_type == key_type::INODE_V3)
        else {
            continue;
        };
        let Ok(raw) = InodeV3Raw::parse(&k.value) else {
            continue;
        };
        let got = raw.field("subvol").unwrap_or(0);
        if got != u64::from(*id) {
            r.add(
                "subvol_root_wrong_bi_subvol",
                format!("subvolume {id}: root inode {root} has bi_subvol {got}, should be {id}"),
            );
        }
    }

    // Inodes, dirents and link counts, as each subvolume sees them.
    let both = trees.contains_key(&btree_id::INODES) && trees.contains_key(&btree_id::DIRENTS);
    let mut found: Vec<Problem> = Vec::new();
    let mut dirents_seen = std::collections::BTreeSet::new();
    for (snap, roots) in &views {
        let c = chain(*snap);
        let mut add = |kind: &'static str, detail: String| {
            let p = Problem { kind, detail };
            if !found.contains(&p) {
                found.push(p);
            }
        };
        let mut links: BTreeMap<u64, u32> = BTreeMap::new();
        let mut subdirs: BTreeMap<u64, u32> = BTreeMap::new();
        for (slot, keys) in &dirent_keys {
            let Some(k) = nearest(&c, keys) else { continue };
            if k.key_type != key_type::DIRENT {
                continue;
            }
            if dirents_seen.insert(k.pos) {
                r.dirents += 1;
            }
            let d = match Dirent::from_key(k) {
                Ok(d) => d,
                Err(e) => {
                    add("dirent", format!("{}: {e}", k.pos));
                    continue;
                }
            };
            let name = String::from_utf8_lossy(&d.name);
            match inode_seen(&c, slot.0) {
                Some(dir) if dir.is_dir() => {
                    // Reachable from its name's hash slot along a run of
                    // taken slots, as a lookup walks it (#221, src/fs.rs):
                    // a collision or a whiteout between is valid, an empty
                    // slot is not.
                    let key = match crate::inode::dirent_folded_name(k) {
                        Ok(Some(f)) => f,
                        _ => d.name.clone(),
                    };
                    if let Some(at) = crate::inode::name_hash(dir.hash_type(), dir.hash_seed, &key)
                    {
                        let off = slot.1;
                        let taken = |o: u64| {
                            dirent_keys
                                .get(&(slot.0, o))
                                .and_then(|ks| nearest(&c, ks))
                                .is_some_and(|k| {
                                    matches!(k.key_type, key_type::DIRENT | key_type::HASH_WHITEOUT)
                                })
                        };
                        let reachable = at <= off
                            && off - at <= dirent_keys.len() as u64
                            && (at..off).all(taken);
                        if !reachable {
                            add(
                                "hash_table_key_wrong_offset",
                                format!(
                                    "dirent {name:?} in {} is at offset {off}, and its name \
                                     hashes to {at} with an empty slot between",
                                    d.dir
                                ),
                            );
                        }
                    }
                }
                Some(_) => add(
                    "dirent_in_non_directory",
                    format!("{name:?} in inode {}", d.dir),
                ),
                None => add(
                    "dirent_in_missing_directory",
                    format!("{name:?} in inode {}", d.dir),
                ),
            }
            // An entry naming a subvolume: its id in the low half of the
            // target (S3 + S4: the kernel oracle's `sv` and `snap`).
            if d.d_type == DT_SUBVOL {
                let id = d.inum as u32;
                if !subvolumes.contains_key(&id) || unavailable_subvolumes.contains(&id) {
                    add(
                        "dirent_to_missing_subvolume",
                        format!("{name:?} in {} names subvolume {id}", d.dir),
                    );
                }
                continue;
            }
            match inode_seen(&c, d.inum) {
                None => add(
                    "dirent_to_missing_inode",
                    format!("{name:?} in {} names inode {}", d.dir, d.inum),
                ),
                Some(i) => {
                    let want = match i.mode & 0o170000 {
                        0o040000 => 4,
                        0o100000 => 8,
                        0o120000 => 10,
                        0o020000 => 2,
                        0o060000 => 6,
                        0o010000 => 1,
                        0o140000 => 12,
                        _ => 0,
                    };
                    if want != d.d_type {
                        add(
                            "dirent_type",
                            format!(
                                "{name:?} says type {}, inode {} is {:o}",
                                d.d_type, d.inum, i.mode
                            ),
                        );
                    }
                    *links.entry(d.inum).or_default() += 1;
                    if i.is_dir() {
                        *subdirs.entry(d.dir).or_default() += 1;
                    }
                }
            }
        }
        // Link counts and reachability only mean something when both
        // btrees were read whole; a btree that failed is already reported.
        for ino in inode_keys.keys().filter(|_| both) {
            let Some(i) = inode_seen(&c, *ino) else {
                continue;
            };
            let want = if i.is_dir() {
                subdirs.get(ino).copied().unwrap_or(0) + 2
            } else {
                links.get(ino).copied().unwrap_or(0)
            };
            let root = roots.contains(ino);
            if !root && links.get(ino).copied().unwrap_or(0) == 0 {
                add(
                    "unreachable_inode",
                    format!("inode {ino} has no directory entry"),
                );
            } else if i.link_count() != want {
                add(
                    "link_count",
                    format!("inode {ino} counts {} links; {want} found", i.link_count()),
                );
            }
        }

        // Back-references (#163): an inode one entry names says which, in
        // bi_dir and bi_dir_offset, and that entry names it back. A file
        // with several names and an inode with no back-reference at all
        // (both fields 0) are not judged; either field set is a
        // back-reference, as the reference judges it (#833). An entry of
        // type `subvol` holds the subvolume in its low half and the
        // parent in its high half (S3 + S4) instead of an inode number,
        // so it never points back at an inode that is not a subvolume's
        // root (#741), and it points back at a root when it names the
        // subvolume whose root this inode is, at the inode key's own
        // snapshot (#700). A root version an older view sees belongs to
        // another subvolume with the same inode number, so only the view's
        // own version is judged.
        for (ino, ks) in inode_keys.iter().filter(|_| both) {
            let Some(k) = nearest(&c, ks) else { continue };
            let Some(i) = decoded.get(&k.pos) else {
                continue;
            };
            if !i.is_dir() && i.link_count() != 1 {
                continue;
            }
            let Ok(raw) = InodeV3Raw::parse(&k.value) else {
                continue;
            };
            let dir = raw.field("dir").unwrap_or(0);
            let off = raw.field("dir_offset").unwrap_or(0);
            if dir == 0 && off == 0 {
                continue;
            }
            if roots.contains(ino) && k.pos.snapshot != *snap {
                continue;
            }
            // A subvolume root's naming entry sits in the parent subvolume,
            // whose snapshot need not be the root's own (#700). The entry
            // is taken from every snapshot at the slot then, the newest
            // version of it.
            let entry = if roots.contains(ino) {
                dirent_keys
                    .get(&(dir, off))
                    .and_then(|ks| {
                        ks.iter()
                            .filter(|d| d.key_type == key_type::DIRENT)
                            .max_by_key(|d| d.pos.snapshot)
                            .copied()
                    })
                    .and_then(|d| Dirent::from_key(d).ok())
            } else {
                dirent_keys
                    .get(&(dir, off))
                    .and_then(|ks| nearest(&c, ks))
                    .filter(|d| d.key_type == key_type::DIRENT)
                    .and_then(|d| Dirent::from_key(d).ok())
            };
            let points_back = |d: &Dirent| {
                if d.d_type == DT_SUBVOL {
                    subvolume_ids.get(&(*ino, k.pos.snapshot)) == Some(&(d.inum as u32))
                } else {
                    d.inum == *ino
                }
            };
            match entry {
                None => add(
                    "inode_points_to_missing_dirent",
                    format!("inode {ino} names entry {off} of directory {dir}, which is not there"),
                ),
                Some(d) if !points_back(&d) => add(
                    "inode_points_to_wrong_dirent",
                    format!(
                        "inode {ino} names entry {off} of directory {dir}, which names inode {}",
                        d.inum
                    ),
                ),
                Some(_) => {}
            }
        }

        // Xattrs (#163): each one's inode is there, and the xattr is
        // reachable from its name's hash slot along a run of taken slots,
        // as a lookup walks it (S8, src/xattr.rs).
        for ((owner_ino, off), ks) in &xattr_keys {
            let Some(k) = nearest(&c, ks) else { continue };
            if k.key_type != key_type::XATTR {
                continue;
            }
            let Some(owner) = inode_seen(&c, *owner_ino) else {
                add(
                    "key_in_missing_inode",
                    format!("xattr {} of inode {owner_ino}, which is not there", k.pos),
                );
                continue;
            };
            let v = &k.value;
            if v.len() < 4 + v.get(1).copied().unwrap_or(0) as usize {
                continue;
            }
            let short = &v[4..4 + v[1] as usize];
            let Some(slot) = crate::xattr::slot(owner.hash_type(), owner.hash_seed, v[0], short)
            else {
                continue;
            };
            let taken = |o: u64| {
                xattr_keys
                    .get(&(*owner_ino, o))
                    .and_then(|ks| nearest(&c, ks))
                    .is_some_and(|k| {
                        matches!(k.key_type, key_type::XATTR | key_type::HASH_WHITEOUT)
                    })
            };
            let reachable =
                slot <= *off && *off - slot <= xattr_keys.len() as u64 && (slot..*off).all(taken);
            if !reachable {
                add(
                    "hash_table_key_wrong_offset",
                    format!(
                        "xattr {} is at offset {off}, and its name hashes to {slot} with an \
                         empty slot between",
                        k.pos
                    ),
                );
            }
        }
    }
    r.problems.extend(found);

    // Pointers are judged against the allocator: the bucket's generation
    // from its alloc_v4 key, this device's index, and no flags.
    let bucket_size = sb
        .members()
        .ok()
        .and_then(|m| m.get(sb.dev_idx as usize).map(|d| u64::from(d.bucket_size)))
        .filter(|&b| b > 0);
    let gens: BTreeMap<u64, u8> = trees
        .get(&btree_id::ALLOC)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
        .filter_map(|k| crate::extent::alloc_v4_gen(&k.value).map(|g| (k.pos.offset, g)))
        .collect();
    let data_types: BTreeMap<u64, u8> = trees
        .get(&btree_id::ALLOC)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
        .filter_map(|k| k.value.get(ALLOC_DATA_TYPE).map(|&t| (k.pos.offset, t)))
        .collect();
    // The allocation btrees are derived data, which the reference rebuilds
    // in its recovery (S1 1.3.1): after an unclean shutdown they can lag the
    // rest, as the reference leaves them (its `aged-unclean` crash images in
    // CI runs 38505641616 and 38507148919: a bucket's bucket_gens one
    // generation ahead of its alloc key). So they are judged against the
    // rest only on a filesystem shut down cleanly (#163).
    let judge_alloc = sb.is_clean();
    // This checker supports one-device filesystems. A stripe spans devices,
    // so none of the alloc keys it can judge may claim stripe sectors (#163).
    if judge_alloc && sb.nr_devices == 1 {
        for k in trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
        {
            let Some(sectors) = k.value.get(ALLOC_STRIPE_SECTORS..ALLOC_STRIPE_SECTORS + 2) else {
                continue;
            };
            let sectors = u16::from_le_bytes(sectors.try_into().unwrap());
            if sectors != 0 {
                r.add(
                    "alloc_stripe_sectors_wrong",
                    format!(
                        "alloc key {} has {sectors} stripe sectors on a single-device filesystem",
                        k.pos
                    ),
                );
            }
        }
    }
    // A written extent's bucket is a user bucket in its alloc key; a bucket
    // with no alloc key is free (#163). An unwritten extent's is not judged:
    // no fixture shows what the reference gives it.
    let data_type_wrong = |what: String, ptr: &crate::extent::Ptr| -> Option<String> {
        let b = bucket_size.filter(|_| judge_alloc)?;
        if ptr.is_unwritten() {
            return None;
        }
        let bucket = ptr.offset / b;
        let t = data_types.get(&bucket).copied().unwrap_or(0);
        (t != DATA_USER).then(|| {
            format!(
                "{what}: bucket {bucket} holds its data, and its alloc key gives it data type {t}"
            )
        })
    };
    let have_alloc = trees.contains_key(&btree_id::ALLOC) && bucket_size.is_some();
    // Where the device's backpointers are, when the filesystem keeps them.
    let all_backpointers: Option<BTreeMap<u64, &Bkey>> = trees.get(&BACKPOINTERS).map(|keys| {
        keys.iter()
            .filter(|k| k.key_type == KEY_BACKPOINTER && k.pos.inode == u64::from(sb.dev_idx))
            .map(|k| (k.pos.offset, k))
            .collect()
    });
    // What is judged against the allocation btrees' clean-image gate.
    let backpointers = all_backpointers.as_ref().filter(|_| judge_alloc);

    // A backpointer's reconcile_phys, the low two bits of value byte 4,
    // says reconcile work waits on its data (#449). Setting bit 0 or bit 1
    // of a user-data backpointer on `default` and `lz4`, with every
    // reconcile btree empty, drew "backpointer reconcile phys should be none,
    // is hipri" and "... is normal"; every other bit of bytes 3..8 was clean
    // to the reference (docs/clean-room.md, "A backpointer's
    // reconcile_phys"). Where a reconcile btree holds a key, something may
    // wait, which no run has measured, so the image is not judged.
    let reconcile_waits = RECONCILE_TREES
        .iter()
        .any(|id| trees.get(id).is_some_and(|keys| !keys.is_empty()));
    if let Some(bps) = backpointers.filter(|_| !reconcile_waits) {
        for k in bps.values() {
            if let Some(phys) = k.value.get(4).map(|b| b & 0b11).filter(|&p| p != 0) {
                r.add(
                    "backpointer_reconcile_phys_wrong",
                    format!(
                        "backpointer {}: reconcile_phys {phys}, and no reconcile work waits",
                        k.pos
                    ),
                );
            }
        }
    }

    // A node's existing allocation backpointer must describe its pointer
    // key, not just reside in an allocated bucket (#163). Recovery rebuilds
    // allocation metadata, so this uses the same clean-image gate as data.
    if let Some(bps) = backpointers {
        let mut node_locations = BTreeMap::<(u8, Bpos), BTreeSet<u64>>::new();
        for &id in trees.keys() {
            match btree::node_pointers(dev, &sb, id, replay.as_ref()) {
                Ok(Some(nodes)) => {
                    for (_, key) in nodes {
                        let ptr = btree::NodePtr::from_key(&key)?;
                        for p in ptr.ptrs.iter().filter(|p| p.dev == sb.dev_idx) {
                            node_locations
                                .entry((id, key.pos))
                                .or_default()
                                .insert(p.offset << 16);
                            if let Some(bp) = bps.get(&(p.offset << 16)) {
                                btree_backpointer(id, key.pos, sb.btree_node_size(), bp, &mut r);
                            }
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => r.add(
                    "btree_node",
                    format!("btree {}: {e}", journal::btree_name(id)),
                ),
            }
        }
        for bp in bps.values() {
            if misplaced_btree_backpointer(bp, &node_locations) {
                r.add(
                    "backpointer_to_missing_ptr",
                    format!(
                        "backpointer {}: key is not at the physical position of btree {} node at {}",
                        bp.pos,
                        journal::btree_name(bp.value[0]),
                        Bpos::parse(&bp.value[12..32]).expect("validated btree backpointer position")
                    ),
                );
            }
        }
    }

    if judge_alloc && trees.contains_key(&btree_id::ALLOC) {
        bucket_gens_against_alloc(&trees, &gens, u64::from(sb.dev_idx), &mut r);
    }

    // Every partly filled user or btree bucket has its fragmentation lru
    // entry, and every fragmentation lru entry is one of those (#163: the
    // reference's "missing fragmentation lru entry" and "incorrect lru
    // entry"). Judged on one device only: where another device's entries
    // sit is unobserved.
    if let Some(b) = bucket_size
        .filter(|_| judge_alloc && trees.contains_key(&btree_id::ALLOC) && sb.nr_devices == 1)
    {
        let want: std::collections::BTreeMap<(u64, u64), u64> = trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
            .filter(|k| {
                matches!(
                    k.value.get(ALLOC_DATA_TYPE),
                    Some(&DATA_USER) | Some(&DATA_BTREE)
                )
            })
            .filter_map(|k| {
                let dirty = le64(k.value.get(16..24)?, 0) & 0xffff_ffff;
                (dirty > 0 && dirty < b).then_some((
                    (
                        (LRU_FRAGMENTATION << 61) | ((dirty << 31) / b),
                        k.pos.offset,
                    ),
                    dirty,
                ))
            })
            .collect();
        let lru_entries: Vec<(u64, u64)> = trees
            .get(&LRU)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == KEY_SET)
            .map(|k| (k.pos.inode, k.pos.offset))
            .collect();
        for (&(at, bucket), dirty) in &want {
            let has_expected = lru_entries.contains(&(at, bucket));
            let misplaced = if has_expected {
                None
            } else {
                lru_entries
                    .iter()
                    .find(|&&(inode, offset)| offset == bucket && inode != at)
            };
            if let Some(&(inode, offset)) = misplaced {
                r.add(
                    "incorrect_lru_entry",
                    format!(
                        "lru entry {inode}:{offset}: bucket {bucket}'s fragmentation fill gives \
                         expected entry at {at}:{bucket}"
                    ),
                );
            } else if !has_expected {
                r.add(
                    "missing_fragmentation_lru_entry",
                    format!(
                        "bucket {bucket}: {dirty} of {b} sectors in use and no fragmentation lru \
                         entry at {at}:{bucket}"
                    ),
                );
            }
        }
        for &(at, bucket) in lru_entries
            .iter()
            .filter(|&&(inode, _)| inode >> 61 == LRU_FRAGMENTATION)
        {
            if !want.contains_key(&(at, bucket)) {
                r.add(
                    "incorrect_lru_entry",
                    format!(
                        "lru entry {at}:{bucket}: bucket {bucket}'s fill gives it no entry there"
                    ),
                );
            }
        }
        // An entry under any other lru id for a partly filled bucket, beside
        // the bucket's own: the reference refused one under each of eleven
        // ids, reading it as a read lru entry where none is due ("lru read,
        // expected id 0 time 0") or, under id 0xffff, as a misplaced
        // fragmentation entry (#451; docs/clean-room.md, "An lru entry under
        // another id"). An entry at id 0 time 0 (inode 0) is itself the
        // "expected id 0 time 0", and the reference accepted it beside the
        // fragmentation entry on default and lz4 seed 1665272 (nightly run
        // 52306230769).
        let partly_filled: std::collections::BTreeSet<u64> =
            want.keys().map(|&(_, bucket)| bucket).collect();
        for &(at, bucket) in lru_entries.iter().filter(|&&(inode, bucket)| {
            inode != 0 && inode >> 61 != LRU_FRAGMENTATION && partly_filled.contains(&bucket)
        }) {
            r.add(
                "incorrect_lru_entry",
                format!(
                    "lru entry {at}:{bucket}: bucket {bucket} is partly filled, and its only lru \
                     entry is its fragmentation entry"
                ),
            );
        }
    }

    // A bucket waits for discard when its alloc key's data type names it and
    // its flags still give it the need_discard bit (#163): a replay that
    // already discarded the bucket keeps the data type and clears the flag
    // (aged.img's bucket 17:41). The need_discard btree then holds its set
    // key, or a whiteout saying the discard is done; any other key there is
    // a problem, and a whiteout never stands for a bucket still waiting. A
    // set key whose bucket's alloc key does not name need_discard at all is
    // a problem too (a stray key one sequence number off is what the
    // reference calls "incorrectly set" and fixes); one whose bucket still
    // names it, flag cleared, is left alone. A whiteout where no bucket
    // waits is what the reference leaves, so it is not judged. On one
    // device only, as the lru: where another device's keys sit is
    // unobserved.
    if judge_alloc && trees.contains_key(&btree_id::ALLOC) && sb.nr_devices == 1 {
        let named: BTreeSet<(u64, u64)> = trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
            .filter(|k| k.value.get(ALLOC_DATA_TYPE) == Some(&DATA_NEED_DISCARD))
            .filter_map(|k| Some((le64(k.value.get(48..56)?, 0), k.pos.offset)))
            .collect();
        let want: BTreeSet<(u64, u64)> = trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
            .filter(|k| k.value.get(ALLOC_DATA_TYPE) == Some(&DATA_NEED_DISCARD))
            .filter(|k| {
                k.value
                    .get(ALLOC_FLAGS..ALLOC_FLAGS + 2)
                    .is_some_and(|f| u16::from_le_bytes([f[0], f[1]]) & NEED_DISCARD_FLAG != 0)
            })
            .filter_map(|k| Some((le64(k.value.get(48..56)?, 0), k.pos.offset)))
            .collect();
        let have: BTreeSet<(u64, u64)> = trees
            .get(&NEED_DISCARD)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == KEY_SET)
            .map(|k| (k.pos.inode, k.pos.offset))
            .collect();
        for &(seq, bucket) in want.difference(&have) {
            r.add(
                "missing_need_discard_entry",
                format!("bucket {bucket}: waiting for discard and no need_discard key at {seq}:{bucket}"),
            );
        }
        for &(seq, bucket) in have.difference(&named) {
            r.add(
                "incorrect_need_discard_entry",
                format!(
                    "need_discard key {seq}:{bucket}: bucket {bucket}'s alloc key gives it no key there"
                ),
            );
        }
        for k in trees.get(&NEED_DISCARD).into_iter().flatten() {
            if k.key_type != KEY_SET && k.key_type != key_type::WHITEOUT {
                r.add(
                    "incorrect_need_discard_entry",
                    format!(
                        "need_discard key {}:{}: key type {} is neither a set nor a whiteout",
                        k.pos.inode, k.pos.offset, k.key_type
                    ),
                );
            }
        }
    }

    // The device's accounting by data type is what its alloc keys add up
    // to (#163: the reference's "accounting mismatch"): each data type's
    // buckets, their dirty sectors, and the unused part of each bucket with
    // any in use; free, every bucket from the first usable one with no
    // alloc key of another type. Every fixture the reference made agrees,
    // all 51 of them. On one device only, as the lru.
    let member = sb
        .members()
        .ok()
        .and_then(|m| m.get(sb.dev_idx as usize).cloned());
    if let (true, 1, Some(b), Some(m)) = (
        judge_alloc && trees.contains_key(&btree_id::ALLOC),
        sb.nr_devices,
        bucket_size,
        &member,
    ) {
        let mut want: BTreeMap<u8, [u64; 3]> = BTreeMap::new();
        for k in trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
            .filter(|k| k.pos.offset >= u64::from(m.first_bucket))
        {
            let (Some(&t), Some(d)) = (k.value.get(ALLOC_DATA_TYPE), k.value.get(16..24)) else {
                continue;
            };
            let dirty = le64(d, 0) & 0xffff_ffff;
            let e = want.entry(t).or_default();
            e[0] += 1;
            e[1] += dirty;
            if dirty > 0 {
                e[2] += b.saturating_sub(dirty);
            }
        }
        let used: u64 = want
            .iter()
            .filter(|(&t, _)| t != 0)
            .map(|(_, e)| e[0])
            .sum();
        let total = m.nbuckets.saturating_sub(u64::from(m.first_bucket));
        want.insert(0, [total.saturating_sub(used), 0, 0]);
        let have: BTreeMap<u8, [u64; 3]> = trees
            .get(&ACCOUNTING)
            .into_iter()
            .flatten()
            .filter(|k| {
                k.key_type == KEY_ACCOUNTING
                    && k.pos.inode >> 56 == ACCT_DEV_DATA_TYPE
                    && (k.pos.inode >> 48) & 0xff == u64::from(sb.dev_idx)
            })
            .map(|k| {
                let mut v = [0u64; 3];
                for (i, x) in v.iter_mut().enumerate() {
                    if let Some(w) = k.value.get(i * 8..i * 8 + 8) {
                        *x = le64(w, 0);
                    }
                }
                (((k.pos.inode >> 40) & 0xff) as u8, v)
            })
            .collect();
        let types: std::collections::BTreeSet<u8> =
            want.keys().chain(have.keys()).copied().collect();
        for t in types {
            let (w, h) = (
                want.get(&t).copied().unwrap_or_default(),
                have.get(&t).copied().unwrap_or_default(),
            );
            if w != h {
                r.add(
                    "accounting_mismatch",
                    format!(
                        "data type {t} on device {}: the alloc keys add up to {} buckets, {} \
                         sectors, {} fragmented; the accounting says {}, {}, {}",
                        sb.dev_idx, w[0], w[1], w[2], h[0], h[1], h[2]
                    ),
                );
            }
        }
    }

    // Each alloc key's dirty and cached sectors against what its bucket holds
    // (#380). On one device only, as the lru.
    if let (true, 1, Some(b), Some(m)) = (judge_alloc, sb.nr_devices, bucket_size, &member) {
        let first = u64::from(m.first_bucket);
        if let (Some(alloc), Some(held)) = (
            trees.get(&btree_id::ALLOC),
            bucket_sectors::of_filesystem(dev, &sb, &roots, &trees, replay.as_ref(), b, first),
        ) {
            held.judge(alloc, &mut r);
            held.judge_data_types(alloc, m.nbuckets, &mut r);
        }
    }

    // Every alloc key of this device, by bucket: its data type, or `None`
    // for a key this checker does not read.
    let alloc_keys: BTreeMap<u64, Option<u8>> = trees
        .get(&btree_id::ALLOC)
        .into_iter()
        .flatten()
        .filter(|k| k.pos.inode == u64::from(sb.dev_idx))
        .filter(|k| !matches!(k.key_type, key_type::DELETED | key_type::WHITEOUT))
        .map(|k| {
            let t = match k.key_type {
                key_type::ALLOC_V4 => k.value.get(ALLOC_DATA_TYPE).copied(),
                _ => None,
            };
            (k.pos.offset, t)
        })
        .collect();

    // Every backpointer sits in a bucket with an alloc key (#163: the
    // reference's "backpointer for nonexistent alloc key"): a bucket holding
    // data or a node has one.
    if let (Some(bps), Some(b), true) = (
        backpointers,
        bucket_size,
        trees.contains_key(&btree_id::ALLOC),
    ) {
        for (&at, bp) in bps {
            let bucket = (at >> 16) / b;
            if !alloc_keys.contains_key(&bucket) {
                r.add(
                    "backpointer_for_nonexistent_alloc_key",
                    format!("backpointer {}: bucket {bucket} has no alloc key", bp.pos),
                );
            }
        }
    }

    // Free space (#163): the freespace btree's runs hold exactly the
    // buckets from the first usable one to the last whose alloc key is
    // missing or of data type free (docs/clean-room.md, "Allocating
    // space"; the reference's "bucket incorrectly set in freespace btree",
    // "bucket incorrectly unset in freespace btree", "hole in alloc btree
    // missing in freespace btree" and "entry in freespace btree for
    // nonexistant dev:bucket"). On one device only, as the lru, and not at
    // all once a free bucket reaches the generation no run has been seen at.
    let high_gen = trees
        .get(&btree_id::ALLOC)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
        .filter(|k| k.value.get(ALLOC_DATA_TYPE) == Some(&0))
        .any(|k| crate::extent::alloc_v4_gen(&k.value).unwrap_or(0) >= FREESPACE_GEN_UNOBSERVED);
    if let (true, 1, Some(runs), Some(m)) = (
        judge_alloc && trees.contains_key(&btree_id::ALLOC) && !high_gen,
        sb.nr_devices,
        trees.get(&FREESPACE),
        &member,
    ) {
        free_space(runs, &alloc_keys, u64::from(sb.dev_idx), m, &mut r);
    }

    // Extents: their inode, their bounds, their neighbours, their data.
    let have_inodes = trees.contains_key(&btree_id::INODES);
    // (inode, snapshot, end sector) of the last extent-like key seen: an
    // extent that starts before it ends overlaps it (S1's check_extents,
    // "no overlaps"; issue #60).
    let mut prev: Option<(u64, u32, u64)> = None;
    // Every `reflink_p`: where it is, the reflink btree sectors
    // `idx..idx + size` it shows (#139), and the wider range its pads hold
    // a reference on (#567).
    let mut pointers: Vec<(Bpos, u64, u64, u64, u64)> = Vec::new();
    // Where each extent's pointers land, for the backpointers no extent claims
    // and those moved off their extent's position.
    let mut claims: BTreeMap<(u64, u64), Vec<Claim>> = BTreeMap::new();
    for k in trees
        .get(&btree_id::EXTENTS)
        .into_iter()
        .flatten()
        .filter(|_| have_inodes)
    {
        if k.key_type == key_type::ERROR {
            r.add(
                "data_lost",
                format!(
                    "extent {}: an `error` extent, its data permanently lost",
                    k.pos
                ),
            );
        }
        if k.key_type == key_type::REFLINK_P {
            match crate::extent::reflink_p_idx(&k.value) {
                Ok(idx) => {
                    let end = idx + u64::from(k.size);
                    let (front, back) = crate::extent::reflink_p_pads(&k.value);
                    pointers.push((
                        k.pos,
                        idx,
                        end,
                        idx.saturating_sub(u64::from(front)),
                        end.saturating_add(u64::from(back)),
                    ));
                }
                Err(e) => r.add("reflink", format!("extent {}: {e}", k.pos)),
            }
        }
        if matches!(
            k.key_type,
            key_type::EXTENT
                | key_type::INLINE_DATA
                | key_type::INLINE_DATA_V2
                | key_type::RESERVATION
                | key_type::ERROR
                | key_type::REFLINK_P
        ) {
            if let Some((inode, snap, end)) = prev {
                if inode == k.pos.inode && snap == k.pos.snapshot && k.start_offset() < end {
                    r.add(
                        "extent_overlap",
                        format!(
                            "extent {} starts at sector {} before the extent before it ends at {end}",
                            k.pos,
                            k.start_offset()
                        ),
                    );
                }
            }
            prev = Some((k.pos.inode, k.pos.snapshot, k.pos.offset));
        }
        match k.key_type {
            key_type::EXTENT | key_type::INLINE_DATA | key_type::INLINE_DATA_V2 => {}
            _ => continue,
        }
        r.extents += 1;
        if inode_keys
            .get(&k.pos.inode)
            .is_some_and(|keys| !inode_key_at_snapshot(keys, k.pos.snapshot))
        {
            r.add(
                "snapshot_key_missing_inode_snapshot",
                format!(
                    "extent {} has no inode key at snapshot {}",
                    k.pos, k.pos.snapshot
                ),
            );
        }
        let Some(i) = inode_seen(&chain(k.pos.snapshot), k.pos.inode) else {
            r.add("extent_without_inode", format!("extent {}", k.pos));
            continue;
        };
        // In sectors: in bytes an extent starting 2^55 sectors in overflows
        // (#150), and a wrapped product would judge it inside its file.
        // The size in sectors rounds up in wide arithmetic: reference 1.40
        // no longer wraps at 2^64 - 511 (#570, #978; docs/clean-room.md,
        // "An i_size whose rounding wraps"), so a huge i_size stays huge.
        if u128::from(k.start_offset()) >= (u128::from(i.size) + 511) >> 9 {
            r.add(
                "extent_past_end_of_inode",
                format!("extent {} of inode {} (size {})", k.pos, i.ino, i.size),
            );
        }
        // The inode's nocow field: an extent of a nocow inode is not judged.
        let nocow = inode_keys
            .get(&k.pos.inode)
            .and_then(|keys| nearest(&chain(k.pos.snapshot), keys))
            .and_then(|ik| InodeV3Raw::parse(&ik.value).ok())
            .is_some_and(|raw| raw.field("nocow").unwrap_or(0) != 0);
        if k.key_type == key_type::EXTENT && !nocow {
            let want =
                extent_checksum::option_in_force(i.options.data_checksum, sb.data_checksum_opt());
            extent_checksum::judge(k, want, &mut r);
        }
        if k.key_type == key_type::EXTENT {
            let e = match DataExtent::from_key(k) {
                Ok(e) => e,
                Err(e) => {
                    r.add("extent_data", format!("extent {}: {e}", k.pos));
                    continue;
                }
            };
            if have_alloc {
                let gen = bucket_size.and_then(|b| gens.get(&(e.ptr.offset / b)).copied());
                if let Err(err) = e.ptr.check(sb.dev_idx, gen) {
                    r.add("extent_pointer", format!("extent {}: {err}", k.pos));
                    continue;
                }
                if let Some(d) = data_type_wrong(format!("extent {}", k.pos), &e.ptr) {
                    r.add("alloc_key_data_type_wrong", d);
                }
            }
            if let Some(bps) = backpointers {
                data_backpointer(k, &e, bucket_size, bps, &mut r);
            }
            claims
                .entry((k.pos.inode, k.pos.offset))
                .or_default()
                .push((
                    e.ptr.offset,
                    backpointer_offset(&e).filter(|_| !e.ptr.is_unwritten()),
                ));
            // A poisoned extent's data is known to be bad, and the
            // filesystem says so: the reference checker passes an image
            // holding one (S8, the `poison` image), and so does this one.
            // An unwritten one has no data to check (#158).
            if matches!(crate::extent::poisoned(&k.value), Ok(true)) || e.ptr.is_unwritten() {
                continue;
            }
            if let Err(e) = verify_data(dev, &e) {
                r.add("extent_data", format!("extent {}: {e}", k.pos));
            }
        }
    }

    // One device only, as the lru: a replica's backpointer names an extent
    // whose first pointer is on another device.
    if let (Some(bps), Some(b), true, 1) = (
        &all_backpointers,
        bucket_size,
        trees.contains_key(&btree_id::ALLOC),
        sb.nr_devices,
    ) {
        let alloc: BTreeMap<u64, BucketAlloc> = trees
            .get(&btree_id::ALLOC)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == key_type::ALLOC_V4 && k.pos.inode == u64::from(sb.dev_idx))
            .filter(|k| k.value.len() >= ALLOC_DIRTY_SECTORS + 4)
            .map(|k| {
                let bucket = BucketAlloc {
                    gen: crate::extent::alloc_v4_gen(&k.value).unwrap_or(0),
                    data_type: k.value[ALLOC_DATA_TYPE],
                    dirty: le32(&k.value, ALLOC_DIRTY_SECTORS),
                };
                (k.pos.offset, bucket)
            })
            .collect();
        let extent_sectors: BTreeMap<(u64, u64), Vec<u64>> = claims
            .iter()
            .map(|(&at, c)| (at, c.iter().map(|&(sector, _)| sector).collect()))
            .collect();
        unclaimed_backpointers(bps, &extent_sectors, &alloc, b, &mut r);
        moved_backpointers(bps, &claims, &alloc, b, &mut r);
    }

    // Reflinks (#139): every `reflink_p` lands on indirect extents that
    // cover its whole range, and each indirect extent's refcount is the
    // number of pointers into it (S1 9.1.6: the count of references; the
    // kernel oracle's clone pair, two pointers each, passes the reference
    // checker). A pointer's front_pad and back_pad reach further than the
    // range it reads, and each indirect extent they reach counts it too
    // (#567: the reference's "reflink key has wrong refcount" after a pad
    // was set). Each indirect extent's data is checked as an extent's is.
    let indirect: Vec<&Bkey> = trees
        .get(&btree_id::REFLINK)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::REFLINK_V)
        .collect();
    let mut refs = vec![0u64; indirect.len()];
    for (pos, idx, end, held_from, held_to) in &pointers {
        let mut at = *idx;
        for (n, v) in indirect.iter().enumerate() {
            if v.start_offset() < *held_to && v.pos.offset > *held_from {
                refs[n] += 1;
            }
            if v.start_offset() < *end && v.pos.offset > *idx && v.start_offset() <= at {
                at = at.max(v.pos.offset);
            }
        }
        if at < *end {
            r.add(
                "reflink_missing",
                format!(
                    "extent {pos}: the reflink btree has nothing at sector {at}, which it points \
                     into"
                ),
            );
        }
    }
    for (v, n) in indirect.iter().zip(refs) {
        if v.value.len() < 8 {
            r.add("reflink", format!("reflink {}: no refcount", v.pos));
            continue;
        }
        let count = le64(&v.value, 0);
        if count != n {
            r.add(
                "reflink_refcount",
                format!(
                    "reflink {}: refcount {count}; {n} pointers into it found",
                    v.pos
                ),
            );
        }
        let e = match DataExtent::from_key(&Bkey {
            key_type: key_type::EXTENT,
            value: v.value[8..].to_vec(),
            ..(*v).clone()
        }) {
            Ok(e) => e,
            Err(e) => {
                r.add("reflink", format!("reflink {}: {e}", v.pos));
                continue;
            }
        };
        if have_alloc {
            let gen = bucket_size.and_then(|b| gens.get(&(e.ptr.offset / b)).copied());
            if let Err(err) = e.ptr.check(sb.dev_idx, gen) {
                r.add("extent_pointer", format!("reflink {}: {err}", v.pos));
                continue;
            }
            if let Some(d) = data_type_wrong(format!("reflink {}", v.pos), &e.ptr) {
                r.add("alloc_key_data_type_wrong", d);
            }
        }
        if let Err(e) = verify_data(dev, &e) {
            r.add("extent_data", format!("reflink {}: {e}", v.pos));
        }
    }
    Ok(r)
}

/// The freespace btree's runs against the alloc keys of device `dev`
/// (#163). A bucket in two runs is not judged. Every loop is over keys,
/// never over buckets, so a run's size or a member's bucket count, however
/// large, costs nothing.
fn free_space(
    runs: &[Bkey],
    alloc: &BTreeMap<u64, Option<u8>>,
    dev: u64,
    m: &crate::superblock::Member,
    r: &mut Report,
) {
    let first = u64::from(m.first_bucket);
    let mut held: Vec<(u64, u64)> = Vec::new();
    for k in runs.iter().filter(|k| k.key_type == KEY_SET) {
        let end = k.pos.offset;
        let start = end.checked_sub(u64::from(k.size));
        let (Some(start), true) = (start, k.pos.inode == dev && end <= m.nbuckets) else {
            r.add(
                "freespace_entry_for_nonexistent_bucket",
                format!(
                    "freespace run {} of {} buckets: device {dev} has buckets {first}..{}",
                    k.pos, k.size, m.nbuckets
                ),
            );
            continue;
        };
        let used: Vec<(u64, u8)> = alloc
            .range(start..end)
            .filter_map(|(&b, t)| t.filter(|&t| t != 0).map(|t| (b, t)))
            .collect();
        if start < first || !used.is_empty() {
            let (bucket, why) = match used.first() {
                Some((b, t)) if start >= first => {
                    (*b, format!("its alloc key gives it data type {t}"))
                }
                _ => (start, format!("the first usable bucket is {first}")),
            };
            r.add(
                "bucket_incorrectly_set_in_freespace_btree",
                format!(
                    "freespace run {} holds buckets {start}..{end}, {} of them not free: bucket \
                     {bucket}, {why}",
                    k.pos,
                    used.len() + usize::from(start < first)
                ),
            );
        }
        held.push((start.max(first), end));
    }
    held.sort_unstable();
    // The stretches no run holds, from the first usable bucket on.
    let mut gaps = Vec::new();
    let mut at = first;
    for (start, end) in held {
        if start > at {
            gaps.push((at, start));
        }
        at = at.max(end);
    }
    if at < m.nbuckets {
        gaps.push((at, m.nbuckets));
    }
    let hole = |a: u64, b: u64, r: &mut Report| {
        r.add(
            "hole_in_alloc_btree_missing_in_freespace_btree",
            format!("buckets {a}..{b}: no alloc key, and no freespace run holds them"),
        );
    };
    for (from, to) in gaps {
        let mut at = from;
        for (&b, t) in alloc.range(from..to) {
            if b > at {
                hole(at, b, r);
            }
            if *t == Some(0) {
                r.add(
                    "bucket_incorrectly_unset_in_freespace_btree",
                    format!("bucket {b}: free in its alloc key, and no freespace run holds it"),
                );
            }
            at = b + 1;
        }
        if at < to {
            hole(at, to, r);
        }
    }
}

/// Each snapshot's subvol flag against the subvolume it names (#219): the
/// reference reports a flag set with no subvolume, or clear with one, as
/// "has wrong subvol flag".
fn snapshot_subvol_flags(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    for k in trees.get(&SNAPSHOTS).into_iter().flatten() {
        if k.key_type != KEY_SNAPSHOT || k.value.len() < SNAP_SUBVOL + 4 {
            continue;
        }
        let flagged = le32(&k.value, 0) & SNAP_FLAG_SUBVOL != 0;
        let subvol = le32(&k.value, SNAP_SUBVOL);
        if flagged != (subvol != 0) {
            r.add(
                "snapshot_subvol_flag_wrong",
                format!(
                    "snapshot {}: the subvol flag is {}, and it names subvolume {subvol}",
                    k.pos.offset,
                    if flagged { "set" } else { "clear" },
                ),
            );
        }
    }
}

/// The subvolume_children btree (#219, #382): a `set` key at
/// `parent:child` for each subvolume with a parent. The entry's parent is
/// the child's `fs_parent`, the high half of the subvolume value's third
/// word, not its `creation_parent` in the low half: kernel.img's snapshot
/// `snap` (3), made from `sv` (2) inside subvolume 1, is at `1:3`, and the
/// reference reports it moved to `2:3` as an "incorrect entry in
/// subvolume_children btree" (S3, docs/clean-room.md).
fn subvolume_children(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    let fs_parents: BTreeMap<u64, u32> = trees
        .get(&SUBVOLUMES)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_SUBVOLUME && k.value.len() >= SUBVOL_FS_PARENT + 4)
        .filter(|key| {
            key.value.len() < SUBVOL_STATE + 4 || le32(&key.value, SUBVOL_STATE) != SUBVOL_DELETED
        })
        .map(|k| (k.pos.offset, le32(&k.value, SUBVOL_FS_PARENT)))
        .collect();
    let entries = trees.get(&SUBVOLUME_CHILDREN).into_iter().flatten();
    let live: BTreeSet<(u64, u64)> = entries
        .clone()
        .filter(|k| k.key_type == KEY_SET)
        .map(|k| (k.pos.inode, k.pos.offset))
        .collect();
    // A subvolume with a parent has its entry: the reference's "subvolume not
    // set in subvolume_children btree" (#419).
    for (&child, &parent) in fs_parents.iter().filter(|(_, &parent)| parent != 0) {
        if !live.contains(&(u64::from(parent), child)) {
            r.add(
                "subvol_children_entry_missing",
                format!("subvolume {child} has parent {parent} and no entry at {parent}:{child}"),
            );
        }
    }
    for k in entries.filter(|k| k.key_type == KEY_SET) {
        let (parent, child) = (k.pos.inode, k.pos.offset);
        match fs_parents.get(&child) {
            Some(&p) if u64::from(p) == parent => {}
            Some(&p) => r.add(
                "subvol_children_entry_wrong",
                format!(
                    "subvolume_children entry {parent}:{child}: subvolume {child}'s parent is {p}"
                ),
            ),
            None => r.add(
                "subvol_children_entry_wrong",
                format!(
                    "subvolume_children entry {parent}:{child}: the subvolumes btree has no subvolume {child}"
                ),
            ),
        }
    }
}

/// Every bucket's generation as bucket_gens records it, against its alloc
/// key's; a bucket with no alloc key is at generation 0 (#163: the reference's
/// "incorrect gen in bucket_gens"). So is a bucket no bucket_gens key covers,
/// as when that key's type was changed (#471).
fn bucket_gens_against_alloc(
    trees: &BTreeMap<u8, Vec<Bkey>>,
    gens: &BTreeMap<u64, u8>,
    dev: u64,
    r: &mut Report,
) {
    let mut covered = BTreeSet::new();
    for k in trees
        .get(&BUCKET_GENS)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_BUCKET_GENS && k.pos.inode == dev)
    {
        covered.insert(k.pos.offset);
        for (i, &recorded) in k.value.iter().take(256).enumerate() {
            let bucket = k.pos.offset << 8 | i as u64;
            let alloc = gens.get(&bucket).copied().unwrap_or(0);
            if recorded != alloc {
                r.add(
                    "incorrect_gen_in_bucket_gens",
                    format!(
                        "bucket {bucket}: bucket_gens says generation {recorded}, its alloc \
                         key {alloc}"
                    ),
                );
            }
        }
    }
    for (&bucket, &alloc) in gens {
        if alloc != 0 && !covered.contains(&(bucket >> 8)) {
            r.add(
                "incorrect_gen_in_bucket_gens",
                format!("bucket {bucket}: no bucket_gens key, its alloc key {alloc}"),
            );
        }
    }
}

/// The links between the snapshot btrees (#220): each snapshot tree names
/// a subvolume the subvolumes btree has; each snapshot names a tree the
/// snapshot_trees btree has, whose root is the root its parents lead to;
/// and each entry of a snapshot's skiplist is none (0), the snapshot, or
/// one of its ancestors (S1 9.4.4: entries at or above it). A parent cycle, or a parent the snapshots btree does not
/// have, leads to no root: the walk is bounded, and the snapshot is in no
/// tree.
fn snapshot_links(
    trees: &BTreeMap<u8, Vec<Bkey>>,
    parents: &BTreeMap<u32, u32>,
    subvolumes: &BTreeMap<u32, (u64, u32)>,
    r: &mut Report,
) {
    let Some(tree_keys) = trees.get(&SNAPSHOT_TREES) else {
        return;
    };
    // Each tree's master subvolume and root snapshot.
    let snapshot_trees: BTreeMap<u32, (u32, u32)> = tree_keys
        .iter()
        .filter(|k| k.key_type == KEY_SNAPSHOT_TREE && k.value.len() >= 8)
        .map(|k| {
            (
                k.pos.offset as u32,
                (le32(&k.value, 0), le32(&k.value, TREE_ROOT)),
            )
        })
        .collect();
    // The tree each snapshot names.
    let snapshot_tree_of: BTreeMap<u32, u32> = trees
        .get(&SNAPSHOTS)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_SNAPSHOT && k.value.len() >= SNAP_TREE + 4)
        .map(|k| (k.pos.offset as u32, le32(&k.value, SNAP_TREE)))
        .collect();
    for (id, (subvol, root)) in &snapshot_trees {
        // A tree's root snapshot is in the snapshots btree and names the
        // tree back; the reference refuses a tree whose root is missing or
        // in another tree as pointing "to missing/incorrect snapshot"
        // (#267).
        match snapshot_tree_of.get(root) {
            Some(t) if t == id => {}
            Some(other) => r.add(
                "snapshot_tree_to_bad_root_snapshot",
                format!("snapshot tree {id}'s root snapshot {root} is in tree {other}"),
            ),
            None => r.add(
                "snapshot_tree_to_bad_root_snapshot",
                format!("snapshot tree {id}'s root snapshot {root} is not in the snapshots btree"),
            ),
        }
        let Some(&(_, snap)) = subvolumes.get(subvol) else {
            r.add(
                "snapshot_tree_to_missing_subvol",
                format!(
                    "snapshot tree {id} names subvolume {subvol}, which the subvolumes btree does not have"
                ),
            );
            continue;
        };
        // The master subvolume exists, but its snapshot belongs to another
        // tree (#265). A snapshot the btree lacks is reported elsewhere.
        if let Some(&other) = snapshot_tree_of.get(&snap).filter(|&&t| t != *id) {
            r.add(
                "snapshot_tree_to_wrong_subvol",
                format!(
                    "snapshot tree {id} names subvolume {subvol}, whose snapshot {snap} is in tree {other}"
                ),
            );
        }
    }
    // A snapshot's parents, nearest first, and the root they end at: none
    // when they repeat, go deeper than any tree, or name a snapshot the
    // btree does not have.
    let ancestors = |snap: u32| -> (Vec<u32>, Option<u32>) {
        let mut out = Vec::new();
        let mut at = snap;
        loop {
            match parents.get(&at) {
                Some(0) => return (out, Some(at)),
                Some(&p) if p != snap && !out.contains(&p) && out.len() < MAX_SNAPSHOT_DEPTH => {
                    out.push(p);
                    at = p;
                }
                _ => return (out, None),
            }
        }
    };
    for k in trees.get(&SNAPSHOTS).into_iter().flatten() {
        if k.key_type != KEY_SNAPSHOT || k.value.len() < SNAP_SKIPLIST + 12 {
            continue;
        }
        let snap = k.pos.offset as u32;
        let (above, root) = ancestors(snap);
        let tree = le32(&k.value, SNAP_TREE);
        match (snapshot_trees.get(&tree), root) {
            (None, _) => r.add(
                "snapshot_to_bad_snapshot_tree",
                format!(
                    "snapshot {snap} names tree {tree}, which the snapshot_trees btree does not have"
                ),
            ),
            (Some(_), None) => r.add(
                "snapshot_to_bad_snapshot_tree",
                format!(
                    "snapshot {snap} names tree {tree}, but its parents lead to no root: a cycle, \
                     or a parent the snapshots btree does not have"
                ),
            ),
            (Some(&(_, want)), Some(root)) if want != root => r.add(
                "snapshot_to_bad_snapshot_tree",
                format!(
                    "snapshot {snap} names tree {tree}, whose root is {want}, but its own root is {root}"
                ),
            ),
            _ => {}
        }
        // A snapshot's depth is how many parents it has (#466); a chain
        // that reaches no root is reported above.
        let depth = le32(&k.value, SNAP_DEPTH);
        if root.is_some() && depth as usize != above.len() {
            r.add(
                "snapshot_bad_depth",
                format!(
                    "snapshot {snap} says its depth is {depth}, but it has {} parents",
                    above.len()
                ),
            );
        }
        // The subvolume a snapshot names names it back (#467).
        let subvol = le32(&k.value, SNAP_SUBVOL);
        if subvol != 0 {
            if let Some(&(_, back)) = subvolumes.get(&subvol).filter(|&&(_, back)| back != snap) {
                r.add(
                    "snapshot_subvol_backref_wrong",
                    format!("snapshot {snap} names subvolume {subvol}, whose snapshot is {back}"),
                );
            }
        }
        // Each child exists and names this snapshot as its parent (#468).
        for child in (0..2).map(|i| le32(&k.value, SNAP_CHILDREN + 4 * i)) {
            match parents.get(&child) {
                _ if child == 0 => {}
                None => r.add(
                    "snapshot_bad_child",
                    format!("snapshot {snap}'s child {child} does not exist"),
                ),
                Some(&p) if p != snap => r.add(
                    "snapshot_bad_child",
                    format!("snapshot {snap}'s child {child} has parent {p}"),
                ),
                Some(_) => {}
            }
        }
        let bad: Vec<u32> = (0..3)
            .map(|i| le32(&k.value, SNAP_SKIPLIST + 4 * i))
            .filter(|&s| s != 0 && s != snap && !above.contains(&s))
            .collect();
        if !bad.is_empty() {
            r.add(
                "snapshot_bad_skiplist",
                format!("snapshot {snap}: skiplist entries {bad:?} are not among its ancestors {above:?}"),
            );
        }
    }
}

/// The sizes of each inode's extents, by `(inode, snapshot)`, and the
/// snapshots each inode's extents btree keys are at.
#[derive(Default)]
struct ExtentSums {
    sectors: BTreeMap<(u64, u32), u64>,
    snapshots: BTreeMap<u64, std::collections::BTreeSet<u32>>,
}

impl ExtentSums {
    fn of<'a>(keys: impl Iterator<Item = &'a Bkey>) -> Self {
        let mut out = Self::default();
        for k in keys {
            out.snapshots
                .entry(k.pos.inode)
                .or_default()
                .insert(k.pos.snapshot);
            if SECTOR_KEYS.contains(&k.key_type) {
                let sum = out
                    .sectors
                    .entry((k.pos.inode, k.pos.snapshot))
                    .or_default();
                *sum = sum.saturating_add(u64::from(k.size));
            }
        }
        out
    }

    /// What the extents of the inode at `pos` add up to, when every key of
    /// its extents is at the inode's own snapshot. With keys at other
    /// snapshots too, which of them this version of the inode counts
    /// depends on what its snapshot sees, and it is not judged.
    fn of_inode(&self, pos: Bpos) -> Option<u64> {
        let alone = self
            .snapshots
            .get(&pos.offset)
            .is_none_or(|s| s.iter().all(|&x| x == pos.snapshot));
        alone.then(|| {
            self.sectors
                .get(&(pos.offset, pos.snapshot))
                .copied()
                .unwrap_or(0)
        })
    }
}

/// An inode's metadata against the rest (#221): a directory's size is 0;
/// its journal sequence is not past any the journal reaches; and its
/// sector count is what its extents add up to.
fn inode_metadata(
    k: &Bkey,
    raw: &InodeV3Raw,
    i: &Inode,
    extents: &ExtentSums,
    newest_seq: Option<u64>,
    r: &mut Report,
) {
    if i.is_dir() && i.size != 0 {
        r.add(
            "directory_nonzero_i_size",
            format!("directory {}: size {}", k.pos, i.size),
        );
    }
    if let Some(newest) = newest_seq {
        if raw.journal_seq > newest.saturating_add(JOURNAL_SEQ_SLACK) {
            r.add(
                "inode_journal_seq_in_future",
                format!(
                    "inode {}: journal sequence {}, and the newest written is {newest}",
                    k.pos, raw.journal_seq
                ),
            );
        }
    }
    if let Some(want) = extents.of_inode(k.pos) {
        if i.sectors != want {
            r.add(
                "inode_i_sectors_wrong",
                format!(
                    "inode {}: {} sectors, and its extents add up to {want}",
                    k.pos, i.sectors
                ),
            );
        }
    }
}

/// Of the versions of one key, the one a snapshot whose chain is `chain`
/// sees: the one at the snapshot nearest it, a whiteout included (the
/// caller reads a whiteout as nothing there).
fn nearest<'a>(chain: &[u32], keys: &[&'a Bkey]) -> Option<&'a Bkey> {
    keys.iter()
        .filter_map(|k| Some((chain.iter().position(|&s| s == k.pos.snapshot)?, *k)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, k)| k)
}

/// Whether this inode has its own key at the extent's snapshot. An
/// ancestor's inode version can be read by a snapshot, but does not account
/// for an extent key stored at that snapshot (#724).
fn inode_key_at_snapshot(keys: &[&Bkey], snapshot: u32) -> bool {
    keys.iter().any(|k| k.pos.snapshot == snapshot)
}

/// The node-length corruption refused by the reference (#163). Header and
/// target-position mutations were accepted, so no rule for them is inferred.
fn btree_backpointer(id: u8, pos: Bpos, sectors: u32, bp: &Bkey, r: &mut Report) {
    let v = &bp.value;
    let matches = v.len() >= 12 && le32(v, 8) == sectors;
    if !matches {
        r.add(
            "backpointer_to_missing_ptr",
            format!(
                "backpointer {}: value does not match btree {} node at {} \
                 (expected length {sectors})",
                bp.pos,
                journal::btree_name(id),
                pos
            ),
        );
    }
}

/// A DATA_BTREE backpointer moved away from every existing node's address
/// is judged when its target identifies a reachable node (#453). A changed
/// header at a real node address is not enough evidence: the reference
/// accepts those field mutations. Missing nodes are not inferred (#230).
fn misplaced_btree_backpointer(bp: &Bkey, nodes: &BTreeMap<(u8, Bpos), BTreeSet<u64>>) -> bool {
    let v = &bp.value;
    if v.len() < 32 || v.get(2) != Some(&DATA_BTREE) {
        return false;
    }
    let Ok(pos) = Bpos::parse(&v[12..32]) else {
        return false;
    };
    nodes
        .get(&(v[0], pos))
        .is_some_and(|locations| !locations.contains(&bp.pos.offset))
        && !nodes
            .values()
            .any(|locations| locations.contains(&bp.pos.offset))
}

/// What a bucket's alloc key decides about its backpointers.
struct BucketAlloc {
    gen: u8,
    data_type: u8,
    dirty: u32,
}

/// The user data backpointers of the extents btree in the buckets the
/// reference judges, each with its device sector and the extent it names.
fn judged_backpointers<'a>(
    bps: &'a BTreeMap<u64, &'a Bkey>,
    alloc: &'a BTreeMap<u64, BucketAlloc>,
    bucket_size: u64,
) -> impl Iterator<Item = (&'a Bkey, u64, Bpos)> {
    let mut held: BTreeMap<u64, u64> = BTreeMap::new();
    for (&at, bp) in bps {
        let bucket = (at >> 16) / bucket_size;
        let gen = alloc.get(&bucket).map_or(0, |a| a.gen);
        if bp.value.len() >= 12 && bp.value[3] == gen {
            *held.entry(bucket).or_default() += u64::from(le32(&bp.value, 8));
        }
    }
    bps.iter().filter_map(move |(&at, &bp)| {
        let v = &bp.value;
        let sector = at >> 16;
        let bucket = sector / bucket_size;
        let total = held.get(&bucket).copied().unwrap_or(0);
        let a = alloc.get(&bucket);
        if v.len() < 32
            || v[..3] != [btree_id::EXTENTS, 0, DATA_USER]
            || total == 0
            || total == a.map_or(0, |a| u64::from(a.dirty))
            || a.is_some_and(|a| matches!(a.data_type, DATA_SUPERBLOCK | DATA_JOURNAL))
        {
            return None;
        }
        Some((bp, sector, Bpos::parse(&v[12..32]).ok()?))
    })
}

/// A backpointer that names an extent none of whose pointers land on its
/// sector (#433). The reference judges a bucket's backpointers only where they
/// do not add up to its dirty sectors, adding only those at the bucket's
/// generation, and passes a bucket with none at it, a journal bucket and a
/// superblock bucket (docs/clean-room.md, "A stale backpointer"). A bucket with
/// no alloc key is at generation 0 and judged.
///
/// This one is judged after an unclean shutdown too (#563), where the
/// allocation btrees can lag (#214). They only choose which buckets are looked
/// at: what is reported is a backpointer against the extents, so a lagging
/// alloc key alone reports nothing.
fn unclaimed_backpointers(
    bps: &BTreeMap<u64, &Bkey>,
    extent_sectors: &BTreeMap<(u64, u64), Vec<u64>>,
    alloc: &BTreeMap<u64, BucketAlloc>,
    bucket_size: u64,
    r: &mut Report,
) {
    for (bp, sector, target) in judged_backpointers(bps, alloc, bucket_size) {
        let Some(sectors) = extent_sectors.get(&(target.inode, target.offset)) else {
            continue;
        };
        if !sectors.contains(&sector) {
            r.add(
                "backpointer_to_missing_ptr",
                format!(
                    "backpointer {}: extent {target} has no pointer at device sector {sector}",
                    bp.pos
                ),
            );
        }
    }
}

/// The sectors `sector`'s bucket's backpointers at generation `gen` cover.
fn sectors_at_generation(
    bps: &BTreeMap<u64, &Bkey>,
    sector: u64,
    bucket_size: u64,
    gen: u8,
) -> u64 {
    let start = sector - sector % bucket_size;
    bps.range(start << 16..(start + bucket_size) << 16)
        .filter(|(_, bp)| bp.value.len() >= 12 && bp.value[3] == gen)
        .map(|(_, bp)| u64::from(le32(&bp.value, 8)))
        .sum()
}

/// The offset within its sector that a data extent's backpointer position
/// carries. The aged image's piece at offset 136 of the region at sector
/// 26880 has its backpointer at 26880 << 16 | 136. Only uncompressed pieces
/// and whole compressed regions have an observed lookup rule.
fn backpointer_offset(e: &DataExtent) -> Option<u64> {
    let known = e.crc.is_none_or(|c| {
        c.compression_type == crate::extent::compression::NONE
            || (c.offset == 0 && u64::from(c.uncompressed_size) == e.len)
    });
    known.then(|| u64::from(e.crc.map_or(0, |c| c.offset)))
}

/// The observed backpointer lookup for a written data extent (#163).
fn data_backpointer(
    k: &Bkey,
    e: &DataExtent,
    bucket_size: Option<u64>,
    bps: &BTreeMap<u64, &Bkey>,
    r: &mut Report,
) {
    let Some(offset) = backpointer_offset(e).filter(|_| !e.ptr.is_unwritten()) else {
        return;
    };
    let at = e.ptr.offset << 16 | offset;
    let Some(bp) = bps.get(&at) else {
        r.add(
            "missing_backpointer",
            format!(
                "extent {}: no backpointer at device sector {} offset {}",
                k.pos,
                e.ptr.offset,
                at & 0xffff
            ),
        );
        return;
    };
    // S3/S4/S8: three header bytes, five uninterpreted bytes, length u32,
    // then the target bpos. #256's second-word mutation changes both the
    // length and snapshot without moving the backpointer key. The reference
    // accepts the target snapshot changed alone (run 39094186901, #348), so
    // only the target inode and offset are compared.
    let length = e.crc.map_or(e.len, |c| {
        if c.compression_type == crate::extent::compression::NONE {
            e.len
        } else {
            u64::from(c.compressed_size)
        }
    });
    let v = &bp.value;
    let matches = v.len() >= 32
        && v[..3] == [btree_id::EXTENTS, 0, DATA_USER]
        // Its generation is the pointer's (#427), where the bucket has a
        // backpointer at that generation. With none, the reference prints the
        // bucket under "buckets with no backpointers" and passes it (#562,
        // docs/clean-room.md). With no bucket size there is no bucket to total.
        && (v[3] == e.ptr.gen
            || bucket_size
                .is_some_and(|b| sectors_at_generation(bps, e.ptr.offset, b, e.ptr.gen) == 0))
        && u64::from(le32(v, 8)) == length
        && Bpos::parse(&v[12..32])
            .is_ok_and(|pos| pos.inode == k.pos.inode && pos.offset == k.pos.offset);
    if !matches {
        r.add(
            "backpointer_to_missing_ptr",
            format!(
                "backpointer {}: value does not match extent {} (expected btree extents, \
                 level 0, data type user, length {length})",
                bp.pos, k.pos
            ),
        );
    }
}

/// Read one extent's stored bytes and verify its checksum.
fn verify_data(dev: &dyn BlockRead, e: &DataExtent) -> Result<()> {
    let Some(crc) = e.crc else { return Ok(()) };
    if !crate::csum::is_known(crc.csum_type) {
        return Err(Error::Unsupported(format!(
            "data checksum type {}",
            crc.csum_type
        )));
    }
    let mut raw = vec![0u8; crc.compressed_size as usize * 512];
    dev.read_at(e.ptr.offset * 512, &mut raw)?;
    crate::csum::verify(crc.csum_type, &raw, crc.csum_lo).map_err(|computed| Error::BadChecksum {
        what: "extent data",
        stored: crc.csum_lo,
        computed,
    })
}

/// Where one extent's pointer lands: the device sector, and the offset
/// within it that its backpointer's position carries, where observed.
type Claim = (u64, Option<u64>);

/// A backpointer at an extent's sector but not at the position the extent
/// gives (#741). S3: the reference's "backpointer doesn't match extent it
/// points to", found at offset 1 of the sector and wanted at offset 0. Judged
/// in the same buckets as [`unclaimed_backpointers`], and only where every
/// claim on that sector has an observed position.
fn moved_backpointers(
    bps: &BTreeMap<u64, &Bkey>,
    claims: &BTreeMap<(u64, u64), Vec<Claim>>,
    alloc: &BTreeMap<u64, BucketAlloc>,
    bucket_size: u64,
    r: &mut Report,
) {
    for (bp, sector, target) in judged_backpointers(bps, alloc, bucket_size) {
        let Some(claims) = claims.get(&(target.inode, target.offset)) else {
            continue;
        };
        let here = || claims.iter().filter(|c| c.0 == sector).map(|c| c.1);
        let offset = bp.pos.offset & 0xffff;
        if here().next().is_some() && here().all(|o| o.is_some_and(|o| o != offset)) {
            r.add(
                "backpointer_to_missing_ptr",
                format!(
                    "backpointer {}: extent {target} has no backpointer position at device \
                     sector {sector} offset {offset}",
                    bp.pos
                ),
            );
        }
    }
}

/// Every btree's own accounting key against its nodes (#381, #741). A btree
/// with no key at its position is judged for logged_ops and snapshot_trees
/// only, the two the reference has been seen to report with none.
fn check_btree_counters(
    trees: &BTreeMap<u8, Vec<Bkey>>,
    node_sectors: u64,
    mut nodes: impl FnMut(u8) -> Result<Option<(u64, u64)>>,
    r: &mut Report,
) {
    for &id in trees.keys() {
        let at = (ACCT_BTREE << 56) | (u64::from(id) << 48);
        let key = trees
            .get(&ACCOUNTING)
            .into_iter()
            .flatten()
            .find(|k| k.pos.inode == at && k.pos.offset == 0 && k.pos.snapshot == 0);
        if key.is_none() && ![LOGGED_OPS, SNAPSHOT_TREES].contains(&id) {
            continue;
        }
        // A key of another type there counts nothing.
        let have = key
            .filter(|k| k.key_type == KEY_ACCOUNTING)
            .map(|k| [0, 1, 2].map(|i| k.value.get(i * 8..i * 8 + 8).map_or(0, |w| le64(w, 0))));
        match nodes(id) {
            Ok(Some(nodes)) => check_btree_accounting(id, node_sectors, nodes, have, r),
            Ok(None) => {}
            Err(e) => r.add(
                "btree_node",
                format!("btree {}: {e}", journal::btree_name(id)),
            ),
        }
    }
}

/// Btree `id`'s own accounting key, `have` (`None` when there is none),
/// against what its `nodes` add up to: nodes times `node_sectors` sectors,
/// the nodes, and the interior nodes. S3: the reference's "accounting
/// mismatch for btree btree=logged_ops: got 281474976710720 1 0 should be
/// 64 1 0" (#381), and "btree btree=inodes ... should be 256 4 1" after a
/// root split (docs/clean-room.md).
fn check_btree_accounting(
    id: u8,
    node_sectors: u64,
    (nodes, interior): (u64, u64),
    have: Option<[u64; 3]>,
    r: &mut Report,
) {
    let want = [nodes * node_sectors, nodes, interior];
    let got = have.unwrap_or_default();
    if got != want {
        r.add(
            "accounting_mismatch",
            format!(
                "btree {}: its nodes add up to {} sectors, {} nodes, {} interior; the \
                 accounting says {}, {}, {}",
                journal::btree_name(id),
                want[0],
                want[1],
                want[2],
                got[0],
                got[1],
                got[2]
            ),
        );
    }
}

/// A btree's per-snapshot counters are the keys it holds in that snapshot
/// and their unpacked bytes (#163: the reference's "accounting mismatch for
/// snapshot id=4294967295 btree=dirents"). Data sectors are judged only
/// where every key counted is of a type measured to hold none, inline_data
/// and dirent (#741): no measurement says what the others count.
fn check_snapshot_accounting(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    for k in trees
        .get(&ACCOUNTING)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_ACCOUNTING && k.pos.inode >> 56 == ACCT_SNAPSHOT_BTREE)
    {
        let snapshot = (((k.pos.inode >> 24) & 0xffff_ffff) as u32).swap_bytes();
        // The btree is 32 bits, little-endian after the snapshot id: the
        // position's bytes 5 to 8, the last of them the offset's top byte.
        let pos = accounting_position_bytes(k);
        let btree = u32::from_le_bytes([pos[5], pos[6], pos[7], pos[8]]);
        // An id past a byte names no btree, so the btree holds nothing: the
        // reference wants 0 for "(unknown btree 65536)" (run 42217255346).
        // A smaller id this check has no keys of is not judged.
        let (name, keys) = match u8::try_from(btree) {
            Ok(id) => match trees.get(&id) {
                Some(keys) => (journal::btree_name(id), keys.as_slice()),
                None => continue,
            },
            Err(_) => (format!("(unknown btree {btree})"), &[][..]),
        };
        let held = || {
            keys.iter().filter(|x| {
                x.pos.snapshot == snapshot && !UNCOUNTED_KEY_TYPES.contains(&x.key_type)
            })
        };
        let want = held().fold([0u64; 2], |[n, bytes], x| {
            [n + 1, bytes + UNPACKED_KEY_BYTES + x.value.len() as u64]
        });
        let [n, bytes, sectors] =
            [0, 1, 2].map(|i| k.value.get(i * 8..i * 8 + 8).map_or(0, |w| le64(w, 0)));
        let have = [n, bytes];
        let no_data = want[0] != 0
            && held().all(|x| {
                matches!(
                    x.key_type,
                    key_type::INLINE_DATA | key_type::INLINE_DATA_V2 | key_type::DIRENT
                )
            });
        if no_data && sectors != 0 {
            r.add(
                "accounting_mismatch",
                format!(
                    "snapshot {snapshot} btree {name}: its keys hold no data sectors; the \
                     accounting says {sectors}"
                ),
            );
        } else if want != have {
            r.add(
                "accounting_mismatch",
                format!(
                    "snapshot {snapshot} btree {name}: it holds {} keys, {} bytes; the \
                     accounting says {}, {}",
                    want[0], want[1], have[0], have[1]
                ),
            );
        }
    }
}

/// A `set` key in reconcile_work or reconcile_work_phys with no extent
/// waiting on background work behind it (#163). The bgcompress and kernel
/// images give every extent with a reconcile entry a key at its own
/// position in reconcile_work, and one in reconcile_work_phys at each of
/// its pointers' backpointer positions, `device:sector << 16` plus the crc
/// offset at snapshot 0; the reference reports a key in either with no such
/// extent. Where an indirect extent is reconciling, its reconcile_work
/// position has not been observed, and that btree is not judged.
fn check_reconcile_work(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    let mut work = std::collections::BTreeSet::new();
    let mut phys = std::collections::BTreeSet::new();
    let mut indirect = false;
    for (btree, skip) in [(btree_id::EXTENTS, 0), (btree_id::REFLINK, 8)] {
        for k in trees.get(&btree).into_iter().flatten() {
            if !matches!(k.key_type, key_type::EXTENT | key_type::REFLINK_V) {
                continue;
            }
            let Some(v) = k.value.get(skip..) else {
                continue;
            };
            if !matches!(crate::extent::reconciling(v), Ok(true)) {
                continue;
            }
            if btree == btree_id::EXTENTS {
                work.insert(k.pos);
            } else {
                indirect = true;
            }
            let mut crc_offset = 0;
            for e in crate::extent::parse_entries(v).unwrap_or_default() {
                match e {
                    crate::extent::ExtentEntry::Crc(c) => crc_offset = u64::from(c.offset),
                    crate::extent::ExtentEntry::Ptr(p) => {
                        phys.insert((u64::from(p.dev), p.offset << 16 | crc_offset));
                    }
                }
            }
        }
    }
    let stray = |id: u8| {
        trees
            .get(&id)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == KEY_SET)
    };
    if !indirect {
        for k in stray(RECONCILE_WORK).filter(|k| !work.contains(&k.pos)) {
            r.add(
                "reconcile_work_incorrectly_set",
                format!(
                    "reconcile_work key {}: no extent there waits on reconcile",
                    k.pos
                ),
            );
        }
    }
    for k in stray(RECONCILE_WORK_PHYS)
        .filter(|k| k.pos.snapshot != 0 || !phys.contains(&(k.pos.inode, k.pos.offset)))
    {
        r.add(
            "reconcile_work_phys_incorrectly_set",
            format!(
                "reconcile_work_phys key {}: no pointer of an extent waiting on reconcile has \
                 its backpointer there",
                k.pos
            ),
        );
    }
}

/// Walk btree `id`, recording each node that cannot be read instead of
/// stopping, and the order of the keys found. `None` when not even its root
/// can be read.
fn walk_checked(
    dev: &dyn BlockRead,
    sb: &Superblock,
    id: u8,
    replay: Option<&Replay>,
    r: &mut Report,
) -> Option<Vec<Bkey>> {
    let name = journal::btree_name(id);
    let recorded = replay.is_none().then(|| recorded_key_version(sb)).flatten();
    match btree::walk_replayed(dev, sb, id, replay) {
        Ok(keys) => {
            let mut last: Option<Bpos> = None;
            for k in &keys {
                if last.is_some_and(|l| k.pos <= l) {
                    r.add(
                        "key_order",
                        format!("btree {name}: {} after {}", k.pos, last.unwrap()),
                    );
                }
                last = Some(k.pos);
                // check_key_fields covers the bucket_gens size refusal from
                // differential run 38814891184 ("size != 0") with the same
                // code and message, so it is reported once. It also reports
                // an xattr key in dirents (differential runs 38753768243 and
                // 38814891184) as bkey_invalid_type_for_btree, the one code
                // for that offender (#219).
                check_key_fields(id, k, r);
                check_state_words(sb.version, id, k, r);
                check_key_device(id, k, u64::from(sb.dev_idx), r);
                check_key_version(id, k, recorded, r);
            }
            Some(keys)
        }
        Err(e) => {
            r.add("btree_node", format!("btree {name}: {e}"));
            None
        }
    }
}

/// The largest key version a cleanly shut down filesystem recorded: the
/// clean section's `usage` entry, journal entry type 5 ("Maximum key version
/// for encryption nonce derivation", S1 11.2), one u64 behind an entry
/// header whose third byte is 2 on every fixture (S4: 0 unencrypted, and at
/// or above every extent's version on the three encrypted fixtures). `None`
/// when there is no clean section or no such entry: after an unclean
/// shutdown the maximum is in the journal, which no run has measured (#624).
fn recorded_key_version(sb: &Superblock) -> Option<u64> {
    let f = sb.field(FIELD_CLEAN)?;
    let b = &f.body;
    let mut p = 16;
    while p + 8 <= b.len() {
        let u64s = usize::from(u16::from_le_bytes([b[p], b[p + 1]]));
        let end = p + 8 + u64s * 8;
        if end > b.len() {
            return None;
        }
        if b[p + 4] == 5 && b[p + 2] == 2 && u64s == 1 {
            return Some(le64(b, p + 8));
        }
        p = end;
    }
    None
}

/// A key whose version is past the recorded maximum (#624): the reference
/// refused one at version 1 and at 2^46 in extents, inodes, dirents and
/// alloc, "key version number higher than recorded 0"
/// (`bkey_version_in_future`), and accepted any version on an accounting
/// key, whose versions come from journal positions (S1 9.2.5;
/// docs/clean-room.md, "A key version past the recorded maximum").
/// The reference compares only the low 64 bits (`version_lo`) with the
/// recorded maximum: it accepted a nonzero `version_hi` alone on `lz4.img`
/// (seed 59 of #1014) while still naming `version_lo` past the maximum.
fn check_key_version(id: u8, k: &Bkey, recorded: Option<u64>, r: &mut Report) {
    let Some(max) = recorded else { return };
    if id == ACCOUNTING {
        return;
    }
    if k.version_lo > max {
        r.add(
            "bkey_version_in_future",
            format!(
                "btree {}: {} at version {}, past the recorded maximum {max}",
                journal::btree_name(id),
                k.pos,
                k.version_lo
            ),
        );
    }
}

/// A key of a btree filed by device, at `device:bucket` (alloc and
/// bucket_gens), on a device other than `dev`, the filesystem's one device:
/// the reference's "pointer to nonexistent device" (#163). Nightly
/// differential run 38878947701 moved an alloc key (seed 1659438) and a
/// bucket_gens key (seed 1659387) from device 0 to device 1 on one-device
/// fixtures, and the reference stopped on each, in check_allocations and in
/// alloc_read. A backpointer, at `device:sector << 16`, on another device
/// is the reference's "backpointer for missing device" (#383). A deleted
/// key or a whiteout holds no bucket and is not judged; no other btree is,
/// as no run has moved one of its keys to another device
/// (docs/clean-room.md). `check` judges one device only.
fn check_key_device(id: u8, k: &Bkey, dev: u64, r: &mut Report) {
    if k.pos.inode == dev || matches!(k.key_type, key_type::DELETED | key_type::WHITEOUT) {
        return;
    }
    let kind = match id {
        btree_id::ALLOC | BUCKET_GENS => "pointer_to_nonexistent_device",
        // Nightly differential run 39756419740, re-run as 39764355709
        // (kernel-rootsnap seed 1659851): a backpointer moved to device
        // U64_MAX was "backpointer for missing device" (#383).
        BACKPOINTERS => "backpointer_for_missing_device",
        _ => return,
    };
    r.add(
        kind,
        format!(
            "btree {}: key {} is on device {}, and the filesystem has only device {dev}",
            journal::btree_name(id),
            k.pos,
            k.pos.inode
        ),
    );
}

/// What the reference refuses in a key's own fields (#219): a size on a
/// key of a btree whose keys have none ("size != 0", `bkey_size_nonzero`),
/// a snapshot on a key of a btree that is not snapshotted ("nonzero
/// snapshot", `bkey_snapshot_nonzero`), an inode, subvolume, snapshot,
/// snapshot_tree or inode allocation cursor at a position it cannot have,
/// an accounting key holding more than its kind and btree, a backpointer
/// whose level is above 4, an inode whose hash type or fields_start is out
/// of range, and an xattr whose lengths run past its value. Each pair of btree and key type below
/// is one differential run 38579070302, nightly-seed run 39018152705 or
/// nightly runs 38878947701 and 39756419740 saw the reference refuse; a pair
/// nobody observed is not judged (docs/clean-room.md).
fn check_key_fields(id: u8, k: &Bkey, r: &mut Report) {
    const SNAPSHOT_TREES: u8 = 15;
    const LOGGED_OPS: u8 = 17;
    const SUBVOLUME_CHILDREN: u8 = 19;
    const KEY_SNAPSHOT_TREE: u8 = 31;
    const KEY_LOGGED_OP_TRUNCATE: u8 = 32;
    const KEY_LOGGED_OP_FINSERT: u8 = 33;
    const KEY_INODE_ALLOC_CURSOR: u8 = 35;
    const SIZE_ZERO: &[(u8, u8)] = &[
        (btree_id::INODES, key_type::INODE_V3),
        (btree_id::DIRENTS, key_type::DIRENT),
        (btree_id::XATTRS, key_type::XATTR),
        (SUBVOLUMES, KEY_SUBVOLUME),
        (LRU, KEY_SET),
        (BACKPOINTERS, KEY_BACKPOINTER),
        (BUCKET_GENS, KEY_BUCKET_GENS),
        (SNAPSHOT_TREES, KEY_SNAPSHOT_TREE),
        (LOGGED_OPS, KEY_INODE_ALLOC_CURSOR),
        (ACCOUNTING, KEY_ACCOUNTING),
        // Nightly run 38878947701 (#219).
        (SNAPSHOTS, KEY_SNAPSHOT),
        (SUBVOLUME_CHILDREN, KEY_SET),
        // Nightly differential runs (#462).
        (NEED_DISCARD, KEY_SET),
        (btree_id::ALLOC, key_type::ALLOC_V4),
        // Differential run 41822822138 (#589).
        (RECONCILE_WORK, KEY_SET),
        // Nightly differential run 46765366924 (#774).
        (RECONCILE_SCAN, KEY_COOKIE),
        // Nightly differential run 41633956585 (#568).
        (RECONCILE_WORK_PHYS, KEY_SET),
    ];
    const SNAPSHOT_ZERO: &[(u8, u8)] = &[
        (SUBVOLUMES, KEY_SUBVOLUME),
        (SNAPSHOTS, KEY_SNAPSHOT),
        (LRU, KEY_SET),
        (NEED_DISCARD, KEY_SET),
        (FREESPACE, KEY_SET),
        (LOGGED_OPS, KEY_INODE_ALLOC_CURSOR),
        // Nightly run 38878947701 (#219).
        (SNAPSHOT_TREES, KEY_SNAPSHOT_TREE),
        // Differential replay kernel-53 and the guest probe of 2026-10-27
        // (#219).
        (BACKPOINTERS, KEY_BACKPOINTER),
        // Nightly differential runs (#462).
        (BUCKET_GENS, KEY_BUCKET_GENS),
        (SUBVOLUME_CHILDREN, KEY_SET),
        (btree_id::REFLINK, key_type::REFLINK_V),
        // Nightly differential run 45422331618 (#717).
        (RECONCILE_SCAN, KEY_COOKIE),
        // Differential run of 2026-12-01, kernel.img seed 31 (#773).
        (btree_id::ALLOC, key_type::ALLOC_V4),
    ];
    let name = journal::btree_name(id);
    if k.size != 0 && SIZE_ZERO.contains(&(id, k.key_type)) {
        r.add(
            "bkey_size_nonzero",
            format!("btree {name}: key {} has size {}", k.pos, k.size),
        );
    }
    if k.pos.snapshot != 0 && SNAPSHOT_ZERO.contains(&(id, k.key_type)) {
        r.add(
            "bkey_snapshot_nonzero",
            format!(
                "btree {name}: key {} is at snapshot {}",
                k.pos, k.pos.snapshot
            ),
        );
    }
    // "bad val size (24 < 32)", seen on user data and on a btree node (#426).
    let minimum_value = match (id, k.key_type) {
        (BACKPOINTERS, KEY_BACKPOINTER) => Some(("backpointer", 32)),
        (SNAPSHOTS, KEY_SNAPSHOT) => Some(("snapshot", SNAP_MIN_BYTES)),
        (SUBVOLUMES, KEY_SUBVOLUME) => Some(("subvolume", SUBVOL_MIN_BYTES)),
        // Nightly differential run 43591206493: the reference rejects a
        // logged_op_truncate value shorter than 24 bytes.
        (LOGGED_OPS, KEY_LOGGED_OP_TRUNCATE) => Some(("logged_op_truncate", 24)),
        _ => None,
    };
    if let Some((kind, minimum)) = minimum_value.filter(|(_, minimum)| k.value.len() < *minimum) {
        r.add(
            "bkey_val_size_too_small",
            format!(
                "btree {name}: {kind} {} has {} bytes, not {minimum}",
                k.pos,
                k.value.len()
            ),
        );
    }
    // An extent key's position is its end, so its size cannot exceed its
    // offset: the reference refuses "size greater than offset" (#835,
    // measured on an inline_data key of the aged fixture with 1.39.7). Only
    // this pair is judged, and a value longer than the size is accepted by
    // the reference, so the value's length is not part of the rule.
    if id == btree_id::EXTENTS
        && matches!(k.key_type, key_type::INLINE_DATA | key_type::INLINE_DATA_V2)
        && u64::from(k.size) > k.pos.offset
    {
        r.add(
            "bkey_size_exceeds_offset",
            format!(
                "btree {name}: inline_data {} has size {} greater than its offset",
                k.pos, k.size
            ),
        );
    }
    if (id, k.key_type) == (ACCOUNTING, KEY_ACCOUNTING) {
        check_accounting_key(&name, k, r);
    }
    if (id, k.key_type) == (btree_id::INODES, key_type::INODE_V3) {
        check_inode_v3_word(&name, k, r);
    }
    if (id, k.key_type) == (SNAPSHOTS, KEY_SNAPSHOT) {
        check_snapshot_pad(&name, k, r);
    }
    if (id, k.key_type) == (btree_id::ALLOC, key_type::ALLOC_V4) {
        check_alloc_v4_value(&name, k, r);
    }
    let v = &k.value;
    match (id, k.key_type) {
        // Run 39018152705 rejects inode_v3 at inode U64_MAX as
        // "nonzero k.p.inode"; its inode number belongs in the offset (#255).
        (btree_id::INODES, key_type::INODE_V3) if k.pos.inode != 0 => r.add(
            "inode_pos_inode_nonzero",
            format!("btree {name}: inode_v3 at {}, not at inode 0", k.pos),
        ),
        // A subvolume is at `0:id` ("Snapshots and subvolumes"): one at
        // offset 0, or at another inode, is "invalid pos". So is one at
        // offset U64_MAX: an id is 32 bits (#463).
        (SUBVOLUMES, KEY_SUBVOLUME)
            if k.pos.offset == 0 || k.pos.offset > u64::from(u32::MAX) || k.pos.inode != 0 =>
        {
            r.add(
                "subvol_pos_bad",
                format!("btree {name}: subvolume at {}, not at 0:id", k.pos),
            )
        }
        // Nightly-seed run 39018152705: the root snapshot moved to
        // inode U64_MAX is "bad pos"; run 38878947701 also saw inode 1. So
        // are offsets 0 and U64_MAX: an id is nonzero and 32 bits (#463).
        (SNAPSHOTS, KEY_SNAPSHOT)
            if k.pos.offset == 0 || k.pos.offset > u64::from(u32::MAX) || k.pos.inode != 0 =>
        {
            r.add(
                "snapshot_pos_bad",
                format!("btree {name}: snapshot at {}, not at 0:id", k.pos),
            )
        }
        // "indirect extent above maximum position", seen moved to inode
        // U64_MAX (#463).
        (btree_id::REFLINK, key_type::REFLINK_V) if k.pos.inode != 0 => r.add(
            "reflink_v_pos_bad",
            format!("btree {name}: reflink_v at {}, not at inode 0", k.pos),
        ),
        // "idx < front_pad" (#470). A value too short to hold them is named
        // where the pointer is followed.
        (btree_id::EXTENTS, key_type::REFLINK_P)
            if v.len() >= 12
                && crate::extent::reflink_p_idx(v).is_ok_and(|idx| {
                    idx < u64::from(u32::from_le_bytes([v[8], v[9], v[10], v[11]]))
                }) =>
        {
            r.add(
                "reflink_p_front_pad_bad",
                format!(
                    "btree {name}: reflink_p {} has an index below its front_pad",
                    k.pos
                ),
            )
        }
        // The inode allocation cursor is at 1:1:0 (S8). Nightly run
        // 39756419740 rejects it moved to inode U64_MAX and to inode 0 as
        // "k.p.inode bad" (#376).
        (LOGGED_OPS, KEY_INODE_ALLOC_CURSOR) if k.pos.inode != 1 => r.add(
            "inode_alloc_cursor_inode_bad",
            format!(
                "btree {name}: inode_alloc_cursor at {}, not at inode 1",
                k.pos
            ),
        ),
        // Run 39018152705 also rejects tree 1 moved to inode 1 as
        // "bad pos"; the tree id remains in the offset (#254). Nightly run
        // 38878947701 rejects one moved to offset U64_MAX the same way: a
        // tree id is 32 bits, so an offset above U32_MAX names no tree (#219).
        (SNAPSHOT_TREES, KEY_SNAPSHOT_TREE)
            if k.pos.offset == 0 || k.pos.offset > u64::from(u32::MAX) || k.pos.inode != 0 =>
        {
            r.add(
                "snapshot_tree_pos_bad",
                format!("btree {name}: snapshot_tree at {}, not at 0:tree", k.pos),
            )
        }
        // A `btree` accounting key is its kind and the btree's id in the
        // top two bytes of its inode; a bit below them, an offset or a
        // snapshot is "junk at end of accounting key" (#464). So is an offset
        // on a per-snapshot one, whose fields end inside its inode.
        (ACCOUNTING, KEY_ACCOUNTING)
            if (k.pos.inode >> 56 == ACCT_BTREE
                && (k.pos.inode & ((1 << 48) - 1) != 0
                    || k.pos.offset != 0
                    || k.pos.snapshot != 0))
                || (k.pos.inode >> 56 == ACCT_SNAPSHOT_BTREE
                    && (k.pos.offset != 0 || k.pos.snapshot != 0))
                || (k.pos.inode >> 56 == ACCT_COMPRESSION && k.pos.snapshot != 0) =>
        {
            r.add(
                "accounting_key_junk_at_end",
                format!(
                    "btree {name}: accounting key {} holds more than its btree",
                    k.pos
                ),
            )
        }
        // A `set` key has no value. Nightly run 42819634457 saw the reference
        // delete an accounting key changed into one as "incorrect value size
        // (24 != 0)" (#623).
        (ACCOUNTING, KEY_SET) if !v.is_empty() => r.add(
            "bkey_val_size_nonzero",
            format!(
                "btree {name}: set key {} has a {}-byte value",
                k.pos,
                v.len()
            ),
        ),
        // A backpointer's level is its value's byte 1. The guest probe of
        // 2026-10-27 saw the reference refuse 5 and 255 as "backpointer level
        // bad: 5 >= 4" and accept 3 and 4, on user data and on a btree node
        // (#219): above 4 is judged, whatever the wording.
        (BACKPOINTERS, KEY_BACKPOINTER) if v.get(1).is_some_and(|&level| level > 4) => r.add(
            "backpointer_level_bad",
            format!("btree {name}: backpointer {} is at level {}", k.pos, v[1]),
        ),
        // An xattr's header gives its name's and its value's lengths
        // (src/xattr.rs); together they must fit the key's value.
        (btree_id::XATTRS, key_type::XATTR)
            if v.len() >= 4
                && 4 + usize::from(v[1]) + usize::from(u16::from_le_bytes([v[2], v[3]]))
                    > v.len() =>
        {
            r.add(
                "xattr_val_size_too_small",
                format!(
                    "btree {name}: xattr {} has a {}-byte name and a {}-byte value in {} bytes",
                    k.pos,
                    v[1],
                    u16::from_le_bytes([v[2], v[3]]),
                    v.len()
                ),
            )
        }
        // An xattr belongs in the xattrs btree; differential run
        // 38753768243 saw the reference delete one found in dirents as
        // "invalid key type for btree dirents (xattr)".
        (btree_id::DIRENTS, key_type::XATTR) => r.add(
            "bkey_invalid_type_for_btree",
            format!("btree {name}: key {} is an xattr", k.pos),
        ),
        // Nightly-seed run 39018152705 (kernel-rootsnap seed 1659445) and
        // nightly run 38878947701 (seed 1659394) saw the reference delete a
        // subvolume_children key changed into a logged_op_truncate and into a
        // logged_op_finsert, as "invalid key type for btree
        // subvolume_children" (#266). The general type table also judges
        // the remaining documented types (#305).
        (SUBVOLUME_CHILDREN, KEY_LOGGED_OP_TRUNCATE | KEY_LOGGED_OP_FINSERT) => r.add(
            "bkey_invalid_type_for_btree",
            format!(
                "btree {name}: key {} is a logged operation (type {})",
                k.pos, k.key_type
            ),
        ),
        // Nightly-seed run 39018152705 (kernel-rootsnap seed 1659466) saw the
        // reference delete a backpointer changed into an inode_v3 as
        // "invalid key type for btree backpointers (inode_v3)" (#268).
        // The general type table covers the remaining types too (#305).
        (BACKPOINTERS, key_type::INODE_V3) => r.add(
            "bkey_invalid_type_for_btree",
            format!("btree {name}: key {} is an inode", k.pos),
        ),
        // Nightly differential run 39756419740, re-run as 39764355709
        // (kernel-rootsnap seed 1659883), saw the reference refuse a
        // backpointer changed into a snapshot as "invalid bkey in btree_node
        // btree=backpointers ... type snapshot" (#378).
        (BACKPOINTERS, KEY_SNAPSHOT) => r.add(
            "bkey_invalid_type_for_btree",
            format!("btree {name}: key {} is a snapshot", k.pos),
        ),
        // A `set` key has no value. Differential run 46765366924
        // (kernel-rootsnap seed 1663113) saw the reference delete a dirent
        // changed into one, its 16-byte value kept, as "incorrect value size
        // (16 != 0)" (#775).
        (btree_id::DIRENTS, KEY_SET) if !v.is_empty() => r.add(
            "bkey_val_size_nonzero",
            format!(
                "btree {name}: set key {} has a {}-byte value",
                k.pos,
                v.len()
            ),
        ),
        _ => {}
    }
}

/// "reserved pad field nonzero": any bit of a snapshot value's bytes 60..64,
/// and no other byte of it. A value that ends before them holds nothing to
/// refuse, and words after them are not read (#465).
fn check_snapshot_pad(name: &str, k: &Bkey, r: &mut Report) {
    let Some(pad) = k.value.get(SNAP_PAD..SNAP_PAD + 4) else {
        return;
    };
    if pad != [0; 4] {
        r.add(
            "snapshot_pad_nonzero",
            format!(
                "btree {name}: snapshot {} has reserved pad {:02x?}",
                k.pos, pad
            ),
        );
    }
}

/// "subvolume state unset": a state word of zero, which a value that ends
/// before the word also reads as. Below 16 bytes the reference refuses the
/// value's size instead; other nonzero words have verdicts of their own,
/// which this rule does not judge (#469).
fn check_subvolume_state(name: &str, k: &Bkey, r: &mut Report) {
    let state = k.value.get(SUBVOL_STATE..SUBVOL_STATE + 4);
    if k.value.len() >= SUBVOL_MIN_BYTES && state.is_none_or(|word| word == [0; 4]) {
        r.add(
            "subvol_state_bad",
            format!("btree {name}: subvolume {} has no state set", k.pos),
        );
    }
}

/// The bits a state word is from the nearest of these.
fn state_distance(word: u32, states: &[u32]) -> u32 {
    states
        .iter()
        .map(|state| (word ^ state).count_ones())
        .min()
        .unwrap_or(u32::BITS)
}

/// A snapshot's state word and a subvolume's state and pad words, as the
/// guest probes of 2026-11-03 measured them (docs/clean-room.md, #487). A flip
/// of a state, a subvolume's word near none and its pad are judged at every
/// format version, and the rest only from `STATE_REQUIRED_FROM`.
fn check_state_words(version: Version, id: u8, k: &Bkey, r: &mut Report) {
    let name = journal::btree_name(id);
    let required = version >= STATE_REQUIRED_FROM;
    if (id, k.key_type) == (SNAPSHOTS, KEY_SNAPSHOT) && k.value.len() >= SNAP_MIN_BYTES {
        // A value that ends before the word reads as unset.
        let word = k
            .value
            .get(SNAP_STATE..SNAP_STATE + 4)
            .map_or(0, |_| le32(&k.value, SNAP_STATE));
        let kind = match state_distance(word, &SNAP_STATES) {
            0 => return,
            1..=STATE_FLIP_BITS => "snapshot_state_bitflip",
            _ if required => "snapshot_state_bad",
            _ => return,
        };
        r.add(
            kind,
            format!("btree {name}: snapshot {} has state {word:#x}", k.pos),
        );
    }
    if (id, k.key_type) == (SUBVOLUMES, KEY_SUBVOLUME) {
        if required {
            check_subvolume_state(&name, k, r);
        }
        if let Some(word) = k.value.get(SUBVOL_STATE..SUBVOL_STATE + 4) {
            let word = u32::from_le_bytes(word.try_into().unwrap());
            let kind = match state_distance(word, &SUBVOL_STATES) {
                0 => None,
                _ if word == 0 => None,
                1..=STATE_FLIP_BITS => Some("subvol_state_bitflip"),
                d if d > STATE_NEAR_BITS => Some("subvol_state_invalid"),
                _ if required => Some("subvol_state_bad"),
                _ => None,
            };
            if let Some(kind) = kind {
                r.add(
                    kind,
                    format!("btree {name}: subvolume {} has state {word:#x}", k.pos),
                );
            }
        }
        if let Some(pad) = k.value.get(SUBVOL_PAD..SUBVOL_PAD + 4) {
            if pad != [0; 4] {
                r.add(
                    "subvol_pad_nonzero",
                    format!(
                        "btree {name}: subvolume {} has reserved pad {pad:02x?}",
                        k.pos
                    ),
                );
            }
        }
    }
}

fn subvolume_states(trees: &BTreeMap<u8, Vec<Bkey>>, report: &mut Report) -> BTreeSet<u32> {
    let mut unavailable = BTreeSet::new();
    for subvolume in trees
        .get(&SUBVOLUMES)
        .into_iter()
        .flatten()
        .filter(|key| key.key_type == KEY_SUBVOLUME && key.value.len() >= SUBVOL_STATE + 4)
    {
        let state = le32(&subvolume.value, SUBVOL_STATE);
        if !matches!(state, SUBVOL_UNLINKED | SUBVOL_DELETED) {
            continue;
        }
        let Ok(id) = u32::try_from(subvolume.pos.offset) else {
            continue;
        };
        unavailable.insert(id);
        if id == 1 {
            report.add(
                "root_subvol_missing",
                format!("root subvolume {} is not live", subvolume.pos),
            );
        }
        if state != SUBVOL_DELETED {
            continue;
        }
        for snapshot in trees.get(&SNAPSHOTS).into_iter().flatten().filter(|key| {
            key.key_type == KEY_SNAPSHOT
                && key.value.len() >= SNAP_STATE + 4
                && le32(&key.value, SNAP_SUBVOL) == id
                && le32(&key.value, SNAP_STATE) == SNAP_LIVE
        }) {
            report.add(
                "snapshot_subvol_state_mismatch",
                format!(
                    "snapshot {} is live but its subvolume {id} is deleted",
                    snapshot.pos
                ),
            );
        }
        for tree in trees
            .get(&SNAPSHOT_TREES)
            .into_iter()
            .flatten()
            .filter(|key| {
                key.key_type == KEY_SNAPSHOT_TREE
                    && key.value.len() >= 8
                    && le32(&key.value, 0) == id
            })
        {
            report.add(
                "snapshot_tree_to_missing_subvol",
                format!("snapshot tree {} names deleted subvolume {id}", tree.pos),
            );
        }
    }
    unavailable
}

/// A snapshot in a state other than live, against the rest of the filesystem
/// (the guest probes of 2026-11-03, #487): `will_delete` on one whose subvolume
/// is live, or with two live children, and `no_keys` or `deleted` on one with
/// keys accounted to it. Those are all the probes could reach: every snapshot
/// of every reference-made fixture is one of these, so the same states on a
/// snapshot with nothing left are not judged. Measured on clean images at
/// `STATE_REQUIRED_FROM`.
/// A snapshot claimed by two subvolumes the reference does not read as deleted
/// (#521).
fn snapshot_claims(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    let mut claims: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    for k in trees.get(&SUBVOLUMES).into_iter().flatten() {
        if k.key_type != KEY_SUBVOLUME || k.value.len() < SUBVOL_SNAPSHOT + 4 {
            continue;
        }
        // No word, or a zero one, is read as live. A word a bit or two from
        // deleted is read as deleted, as `check_state_words` reports.
        let state = k.value.get(SUBVOL_STATE..SUBVOL_STATE + 4);
        if state.is_some_and(|word| {
            let word = u32::from_le_bytes(word.try_into().unwrap());
            (word ^ SUBVOL_STATES[2]).count_ones() <= STATE_FLIP_BITS
        }) {
            continue;
        }
        claims
            .entry(le32(&k.value, SUBVOL_SNAPSHOT))
            .or_default()
            .push(k.pos.offset);
    }
    for (snapshot, subvolumes) in claims {
        if subvolumes.len() > 1 {
            let named: Vec<String> = subvolumes.iter().map(u64::to_string).collect();
            r.add(
                "snapshot_claimed_twice",
                format!(
                    "snapshot {snapshot} is claimed by subvolumes {}",
                    named.join(", ")
                ),
            );
        }
    }
}

fn snapshot_states(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    let snapshots = || {
        trees
            .get(&SNAPSHOTS)
            .into_iter()
            .flatten()
            .filter(|k| k.key_type == KEY_SNAPSHOT && k.value.len() >= SNAP_STATE + 4)
    };
    let live_snapshot = |id: u32| {
        snapshots()
            .any(|k| k.pos.offset == u64::from(id) && le32(&k.value, SNAP_STATE) == SNAP_LIVE)
    };
    let live_subvolume = |id: u32| {
        trees.get(&SUBVOLUMES).into_iter().flatten().any(|k| {
            k.key_type == KEY_SUBVOLUME
                && k.pos.offset == u64::from(id)
                && k.value.len() >= SUBVOL_STATE + 4
                && le32(&k.value, SUBVOL_STATE) == SUBVOL_LIVE
        })
    };
    let accounted = |id: u32| {
        trees.get(&ACCOUNTING).into_iter().flatten().any(|k| {
            k.key_type == KEY_ACCOUNTING
                && k.pos.inode >> 56 == ACCT_SNAPSHOT_BTREE
                && ((k.pos.inode >> 24) & 0xffff_ffff) as u32 == id.swap_bytes()
                && k.value.get(..8).is_some_and(|keys| keys != [0; 8])
        })
    };
    for k in snapshots() {
        let Ok(id) = u32::try_from(k.pos.offset) else {
            continue;
        };
        let state = le32(&k.value, SNAP_STATE);
        let children = [
            le32(&k.value, SNAP_CHILDREN),
            le32(&k.value, SNAP_CHILDREN + 4),
        ];
        if state == SNAP_WILL_DELETE {
            if live_subvolume(le32(&k.value, SNAP_SUBVOL)) {
                r.add(
                    "snapshot_deleted_but_subvol_live",
                    format!("snapshot {}: will_delete, and its subvolume is live", k.pos),
                );
            } else if children.iter().all(|child| live_snapshot(*child)) {
                r.add(
                    "snapshot_deleted_has_live_children",
                    format!("snapshot {}: will_delete, and has two live children", k.pos),
                );
            }
        }
        if matches!(state, SNAP_NO_KEYS | SNAP_DELETED) && accounted(id) {
            r.add(
                "snapshot_deleted_but_has_data",
                format!(
                    "snapshot {}: state {state:#x}, and keys accounted to it",
                    k.pos
                ),
            );
        }
    }
}

/// What the reference refuses in an inode_v3 key's third value word, the
/// one holding its flags, hash type, field count and mode (#219), each seen
/// one value at a time on default.img's file and root and on kernel.img's
/// root (docs/clean-room.md, "An inode key's hash type and fields_start"):
/// a string hash type (bits 20..24) of 4 or more ("invalid str hash type"),
/// and bits 32..36, read as fields_start at twice their value, below 6 or
/// past the value's length in u64s ("invalid fields_start"). A value
/// shorter than its 48-byte fixed part is named by the inode decoder.
fn check_inode_v3_word(name: &str, k: &Bkey, r: &mut Report) {
    // The reference refuses a value shorter than the 48-byte fixed part
    // as "bad val size" before either rule; the decoder names that.
    if k.value.len() < 48 {
        return;
    }
    let word = u64::from_le_bytes(k.value[16..24].try_into().unwrap());
    let hash = (word >> 20) & 0xf;
    if hash >= 4 {
        r.add(
            "inode_str_hash_invalid",
            format!("btree {name}: inode {} has string hash type {hash}", k.pos),
        );
    }
    let fields_start = 2 * ((word >> 32) & 0xf);
    let max = (k.value.len() / 8) as u64;
    if !(6..=max).contains(&fields_start) {
        r.add(
            "inode_fields_start_bad",
            format!(
                "btree {name}: inode {} has fields_start {fields_start}, outside 6..={max}",
                k.pos
            ),
        );
    }
}

fn check_alloc_v4_value(name: &str, k: &Bkey, r: &mut Report) {
    let bytes = k.value.len();
    let mut inline_backpointers = 0;
    let required = if bytes < 48 {
        48
    } else {
        let flags = u32::from_le_bytes(k.value[8..12].try_into().unwrap());
        let start = (flags >> 2) & 0x3f;
        let start = if start == 0 { 6 } else { start };
        inline_backpointers = (flags >> 8) & 0x3f;
        ((start + 4 * inline_backpointers) * 8) as usize
    };
    // A stripe refcount is only for a stripe's bucket (#880): with any
    // other data type the reference refuses the key as
    // `alloc_key_data_type_bad`, "invalid data type (got D should be 7)",
    // observed for D = 0, 1, 2, 3, 4 and 9 (docs/clean-room.md, "A stripe
    // refcount names a stripe bucket"). Other data types are not judged:
    // no run has measured them.
    if let (Some(&data_type), Some(refcount)) = (
        k.value.get(ALLOC_DATA_TYPE),
        k.value
            .get(ALLOC_STRIPE_REFCOUNT..ALLOC_STRIPE_REFCOUNT + 4),
    ) {
        let refcount = u32::from_le_bytes(refcount.try_into().unwrap());
        if refcount != 0 && STRIPE_REFCOUNT_REFUSED_ON.contains(&data_type) {
            r.add(
                "alloc_key_data_type_bad",
                format!(
                    "btree {name}: alloc_v4 {}: stripe refcount {refcount} with data type \
                     {data_type}, not {DATA_STRIPE} (stripe)",
                    k.pos
                ),
            );
        }
    }
    if bytes < required {
        r.add(
            "alloc_v4_val_size_bad",
            format!(
                "btree {name}: alloc_v4 {} has {bytes} bytes, needs at least {required}",
                k.pos
            ),
        );
    } else if inline_backpointers != 0 {
        // Backpointers live in a btree of their own; every 1.40 reference
        // reports a key that still carries them, at any recorded version, and
        // deletes it (docs/clean-room.md, "Inline backpointers in an alloc
        // key"). A value too short for its count is a size finding alone.
        r.add(
            "alloc_v4_inline_backpointers",
            format!(
                "btree {name}: alloc_v4 {} carries {inline_backpointers} inline backpointers",
                k.pos
            ),
        );
    }
}

/// Accounting keys are totals after journal replay: negative deltas are
/// valid in the journal, but a total below zero is an underflow (#163).
/// An `inum` key's total is left out, as the reference leaves it (#701).
fn check_accounting_underflow(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    for k in trees
        .get(&ACCOUNTING)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_ACCOUNTING && k.pos.inode >> 56 != ACCT_INUM)
    {
        for (i, word) in k.value.chunks_exact(8).enumerate() {
            let total = i64::from_le_bytes(word.try_into().unwrap());
            if total < 0 {
                r.add(
                    "accounting_underflow",
                    format!(
                        "accounting key {} counter {i} has negative total {total}",
                        k.pos
                    ),
                );
            }
        }
    }
}

/// The kinds of accounting key whose own fields the reference was seen to
/// judge on read (#219): `nr_inodes`, `replicas` and `dev_data_type`.
const ACCT_NR_INODES: u64 = 0;
const ACCT_REPLICAS: u64 = 2;
/// The key types that are an inode: `inode`, `inode_v2` and `inode_v3`.
const INODE_KEY_TYPES: [u8; 3] = [key_type::INODE, 23, key_type::INODE_V3];
/// The superblock field listing replicas entries, its one form any fixture
/// has (S3: `03 01 00`, btree on device 0).
const FIELD_REPLICAS_V0: u32 = 3;
/// In a replicas entry, what the reference does not count as a missing device.
const REPLICAS_NO_DEVICE: u8 = 255;
/// Data types: the highest the superblock must list, the one a missing device
/// does not stop the filesystem for, and the lowest with no name (S3).
const REPLICAS_LISTED_UP_TO: u8 = 3;
const REPLICAS_CACHED: u8 = 5;
const REPLICAS_UNKNOWN_FROM: u8 = 12;

/// What the reference refuses in an `nr_inodes`, `replicas` or
/// `dev_data_type` accounting key, each seen one field at a time on
/// default.img and kernel.img (docs/clean-room.md, "An accounting key's
/// own fields"): a nonzero byte of the position after the kind's fields
/// ("junk at end of accounting key"), a replicas entry with no devices,
/// with more copies required than devices or with devices not in
/// increasing order, no counter at all (`nr_inodes` and `replicas`), or
/// more than three counters. The `btree` kind's junk is judged above.
fn check_accounting_key(name: &str, k: &Bkey, r: &mut Report) {
    let kind = k.pos.inode >> 56;
    if ![ACCT_NR_INODES, ACCT_REPLICAS, ACCT_DEV_DATA_TYPE].contains(&kind) {
        return;
    }
    let bytes = accounting_position_bytes(k);
    let fields = match kind {
        ACCT_NR_INODES => 1,
        // Kind, data type, nr_devs, nr_required, then the devices.
        ACCT_REPLICAS => (4 + usize::from(bytes[2])).min(bytes.len()),
        // Kind, device, data type.
        _ => 3,
    };
    if bytes[fields..].iter().any(|&b| b != 0) {
        r.add(
            "accounting_key_junk_at_end",
            format!(
                "btree {name}: accounting key {} holds more than its fields",
                k.pos
            ),
        );
    }
    if kind == ACCT_REPLICAS {
        if let Some(why) = replicas_entry_refused(&bytes) {
            r.add(
                "accounting_replicas_bad",
                format!("btree {name}: replicas accounting key {}: {why}", k.pos),
            );
        }
    }
    let counters = k.value.len() / 8;
    if counters > 3 || (counters == 0 && kind != ACCT_DEV_DATA_TYPE) {
        r.add(
            "accounting_key_counters_bad",
            format!(
                "btree {name}: accounting key {} has {counters} counters",
                k.pos
            ),
        );
    }
}

/// An accounting key's position as the byte string it encodes: inode, offset
/// and snapshot, each big-endian.
fn accounting_position_bytes(k: &Bkey) -> [u8; 20] {
    let mut bytes = [0u8; 20];
    bytes[..8].copy_from_slice(&k.pos.inode.to_be_bytes());
    bytes[8..16].copy_from_slice(&k.pos.offset.to_be_bytes());
    bytes[16..].copy_from_slice(&k.pos.snapshot.to_be_bytes());
    bytes
}

/// A replicas entry's devices: after its kind, data type, nr_devs and
/// nr_required, as many as the position holds.
fn replicas_entry_devs(bytes: &[u8; 20]) -> &[u8] {
    &bytes[4..(4 + usize::from(bytes[2])).min(bytes.len())]
}

/// Why the reference refuses a replicas entry as an invalid key, or `None`:
/// no devices, unsorted devices, or a `nr_required` above one that is not
/// below `nr_devs` (2/1, 2/2 and 4/4, and not 1/1 or 3/4).
fn replicas_entry_refused(bytes: &[u8; 20]) -> Option<String> {
    let (nr_devs, nr_required) = (bytes[2], bytes[3]);
    let devs = replicas_entry_devs(bytes);
    if nr_devs == 0 {
        Some("no devices".to_string())
    } else if nr_required > 1 && nr_required >= nr_devs {
        Some(format!(
            "{nr_required} copies required of {nr_devs} devices"
        ))
    } else if devs.windows(2).any(|w| w[0] >= w[1]) {
        Some(format!("devices {devs:?} not in increasing order"))
    } else {
        None
    }
}

/// The superblock's replicas_v0 field as `(data type, devices)` entries, each
/// requiring one copy. `None` when the superblock has no such field: no
/// fixture has the newer replicas field alone, so what that holds is unread.
fn replicas_v0_entries(sb: &Superblock) -> Option<Vec<(u8, &[u8])>> {
    let body = &sb.field(FIELD_REPLICAS_V0)?.body;
    let mut entries = Vec::new();
    let mut at = 0;
    while let Some(&[data_type, nr_devs]) = body.get(at..at + 2).and_then(|b| b.first_chunk()) {
        let end = at + 2 + usize::from(nr_devs);
        match body.get(at + 2..end) {
            Some(devs) if data_type != 0 => entries.push((data_type, devs)),
            _ => break,
        }
        at = end;
    }
    Some(entries)
}

/// What the reference says of a well-formed replicas key that holds anything,
/// measured one entry at a time on default.img and kernel.img
/// (docs/clean-room.md, "A replicas accounting key at accounting read"). A
/// device other than this one and other than `REPLICAS_NO_DEVICE` is missing.
/// In the order the reference judges them:
///
/// - Fewer of its devices here than it requires, with one missing, and not
///   cached: "insufficient devices online", on any counter.
/// - One missing: "accounting entry points to invalid device".
/// - A data type up to btree the superblock does not list with these devices,
///   one copy required: "accounting not marked in superblock replicas".
/// - A data type the reference has no name for: "accounting mismatch" (#423).
///
/// The last three are judged on the first counter only. `check` refuses
/// anything but one device before this, so this device is the only one.
fn check_replicas_entries(trees: &BTreeMap<u8, Vec<Bkey>>, sb: &Superblock, r: &mut Report) {
    let listed = replicas_v0_entries(sb);
    for k in trees
        .get(&ACCOUNTING)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == KEY_ACCOUNTING && k.pos.inode >> 56 == ACCT_REPLICAS)
    {
        let bytes = accounting_position_bytes(k);
        if replicas_entry_refused(&bytes).is_some() {
            continue;
        }
        let (data_type, nr_required) = (bytes[1], bytes[3]);
        let devs = replicas_entry_devs(&bytes);
        let holds = |word: &[u8]| word.iter().any(|&b| b != 0);
        let first_holds = k.value.get(..8).is_some_and(holds);
        let online = devs.iter().filter(|&&d| d == sb.dev_idx).count();
        let missing = devs
            .iter()
            .find(|&&d| d != sb.dev_idx && d != REPLICAS_NO_DEVICE);
        let at = k.pos;
        if missing.is_some()
            && data_type != REPLICAS_CACHED
            && online < usize::from(nr_required)
            && k.value.chunks_exact(8).any(holds)
        {
            r.add(
                "insufficient_devices_to_start",
                format!(
                    "replicas accounting key {at}: {online} of its devices {devs:?} here, \
                     {nr_required} required"
                ),
            );
        } else if !first_holds {
            continue;
        } else if let Some(device) = missing {
            r.add(
                "accounting_to_invalid_device",
                format!("replicas accounting key {at} names device {device}"),
            );
        } else if data_type <= REPLICAS_LISTED_UP_TO
            && listed
                .as_ref()
                .is_some_and(|entries| nr_required != 1 || !entries.contains(&(data_type, devs)))
        {
            r.add(
                "accounting_replicas_not_marked",
                format!(
                    "replicas accounting key {at}: data type {data_type}, {nr_required} of \
                     {devs:?}, is not in the superblock's replicas"
                ),
            );
        } else if data_type >= REPLICAS_UNKNOWN_FROM {
            r.add(
                "accounting_mismatch",
                format!("replicas accounting key {at} holds data of unknown type {data_type}"),
            );
        }
    }
}

/// The `nr_inodes` accounting key, at POS_MIN, counts the inode keys the
/// inodes btree holds, in every snapshot; with no key there it counts none
/// (#564: the reference's "accounting mismatch for nr_inodes : got 1 should be
/// 316" after a change to the key's position). Recovery can leave accounting
/// stale, so compare only a clean filesystem.
fn check_inode_count(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    let (Some(inodes), Some(accounting)) = (trees.get(&btree_id::INODES), trees.get(&ACCOUNTING))
    else {
        return;
    };
    let held = inodes
        .iter()
        .filter(|k| INODE_KEY_TYPES.contains(&k.key_type))
        .count() as u64;
    let said = accounting
        .iter()
        .find(|k| {
            k.key_type == KEY_ACCOUNTING
                && k.pos.inode == ACCT_NR_INODES
                && k.pos.offset == 0
                && k.pos.snapshot == 0
        })
        .and_then(|k| k.value.get(..8))
        .map_or(0, |word| le64(word, 0));
    if said != held {
        r.add(
            "accounting_mismatch",
            format!("nr_inodes: the btree holds {held} inodes; the accounting says {said}"),
        );
    }
}

/// A compression type's accounting key (kind 4, the type in the next byte)
/// counts the extents stored with that type, their sectors before and their
/// sectors after (S4: the lz4 fixture's [404, 6585, 6585] for its 404
/// incompressible extents; S3: the reference's "accounting mismatch for
/// compression incompressible: got 501 12730 12730 should be 500 12666
/// 12666", #616). Each extent counts once, from its crc entry. Measured only
/// for extents with one pointer, so where an extent has more, or an indirect
/// extent is compressed, nothing is judged. A type with no key counts none.
/// Clean only, like the other allocation figures.
fn check_compression_accounting(trees: &BTreeMap<u8, Vec<Bkey>>, r: &mut Report) {
    use crate::extent::{compression, parse_entries, ExtentEntry};
    let entries_of = |v: &[u8]| parse_entries(v).unwrap_or_default();
    let compressed = |e: &ExtentEntry| matches!(e, ExtentEntry::Crc(c) if c.compression_type != compression::NONE);
    // An indirect extent's share has not been measured.
    if trees
        .get(&btree_id::REFLINK)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::REFLINK_V)
        .any(|k| {
            k.value
                .get(8..)
                .is_some_and(|v| entries_of(v).iter().any(compressed))
        })
    {
        return;
    }
    let mut want: BTreeMap<u8, [u64; 3]> = BTreeMap::new();
    for k in trees
        .get(&btree_id::EXTENTS)
        .into_iter()
        .flatten()
        .filter(|k| k.key_type == key_type::EXTENT)
    {
        let entries = entries_of(&k.value);
        let ptrs = entries
            .iter()
            .filter(|e| matches!(e, ExtentEntry::Ptr(_)))
            .count();
        let crc = entries.iter().find_map(|e| match e {
            ExtentEntry::Crc(c) if c.compression_type != compression::NONE => Some(*c),
            _ => None,
        });
        let Some(c) = crc else { continue };
        if ptrs != 1 {
            return;
        }
        let t = want.entry(c.compression_type).or_default();
        t[0] += 1;
        t[1] += u64::from(c.uncompressed_size);
        t[2] += u64::from(c.compressed_size);
    }
    let mut have: BTreeMap<u8, [u64; 3]> = BTreeMap::new();
    for k in trees.get(&ACCOUNTING).into_iter().flatten().filter(|k| {
        k.key_type == KEY_ACCOUNTING
            && k.pos.inode >> 56 == ACCT_COMPRESSION
            && k.pos.inode & 0x0000_ffff_ffff_ffff == 0
            && k.pos.offset == 0
            && k.pos.snapshot == 0
    }) {
        let ty = (k.pos.inode >> 48) as u8;
        have.insert(
            ty,
            [0, 1, 2].map(|i| k.value.get(i * 8..i * 8 + 8).map_or(0, |w| le64(w, 0))),
        );
    }
    let types: BTreeSet<u8> = want.keys().chain(have.keys()).copied().collect();
    for ty in types {
        let (w, h) = (
            want.get(&ty).copied().unwrap_or_default(),
            have.get(&ty).copied().unwrap_or_default(),
        );
        if w != h {
            let name = match ty {
                compression::GZIP => "gzip".to_string(),
                compression::LZ4 => "lz4".to_string(),
                compression::ZSTD => "zstd".to_string(),
                compression::INCOMPRESSIBLE => "incompressible".to_string(),
                other => format!("type {other}"),
            };
            r.add(
                "accounting_mismatch",
                format!(
                    "compression {name}: the extents hold {} extents, {} sectors before, {} \
                     after; the accounting says {}, {}, {}",
                    w[0], w[1], w[2], h[0], h[1], h[2]
                ),
            );
        }
    }
}

/// For a clean one-device filesystem, alloc_v4 keys independently record the
/// occupied sectors by data type. The reference's black-box verdicts for
/// changed replicas counters (#497) agree with these totals. Recovery can
/// leave allocation metadata stale, so compare only a clean filesystem.
fn check_replicas_counters(trees: &BTreeMap<u8, Vec<Bkey>>, sb: &Superblock, r: &mut Report) {
    if sb.nr_devices != 1 {
        return;
    }
    let (Some(alloc), Some(accounting)) = (trees.get(&btree_id::ALLOC), trees.get(&ACCOUNTING))
    else {
        return;
    };
    let Some(first_bucket) = sb
        .members()
        .ok()
        .and_then(|members| members.get(sb.dev_idx as usize).map(|m| m.first_bucket))
    else {
        return;
    };
    let mut expected: BTreeMap<u8, u64> = BTreeMap::new();
    for k in alloc.iter().filter(|k| {
        k.key_type == key_type::ALLOC_V4
            && k.pos.inode == u64::from(sb.dev_idx)
            && k.pos.offset >= u64::from(first_bucket)
    }) {
        if let (Some(&data_type), Some(word)) = (
            k.value.get(ALLOC_DATA_TYPE),
            k.value.get(ALLOC_DIRTY_SECTORS..ALLOC_DIRTY_SECTORS + 8),
        ) {
            *expected.entry(data_type).or_default() += le64(word, 0) & 0xffff_ffff;
        }
    }
    for k in accounting
        .iter()
        .filter(|k| k.key_type == KEY_ACCOUNTING && k.pos.inode >> 56 == ACCT_REPLICAS)
    {
        let bytes = accounting_position_bytes(k);
        if replicas_entry_refused(&bytes).is_some() {
            continue;
        }
        let (data_type, nr_required) = (bytes[1], bytes[3]);
        let devs = replicas_entry_devs(&bytes);
        // The read-time checks own missing devices and unmarked entries.
        // An unknown data type already receives the same mismatch kind there.
        if data_type >= REPLICAS_UNKNOWN_FROM
            || devs
                .iter()
                .any(|&d| d != sb.dev_idx && d != REPLICAS_NO_DEVICE)
            || (data_type <= REPLICAS_LISTED_UP_TO
                && !replicas_v0_entries(sb).is_some_and(|entries| {
                    nr_required == 1 && entries.contains(&(data_type, devs))
                }))
        {
            continue;
        }
        let got = k.value.get(..8).map(|word| le64(word, 0)).unwrap_or(0);
        let want = if nr_required == 1 && devs == [sb.dev_idx] {
            expected.get(&data_type).copied().unwrap_or(0)
        } else {
            0
        };
        if got != want {
            r.add(
                "accounting_mismatch",
                format!(
                    "replicas accounting key {}: counter says {got} sectors, allocations hold {want}",
                    k.pos
                ),
            );
        }
    }
}

#[cfg(test)]
mod backpointer_generation_tests;
mod bucket_sectors;
mod extent_checksum;
#[cfg(test)]
mod extent_checksum_tests;
mod never_started;
#[cfg(test)]
mod never_started_tests;
mod started_superblock;
#[cfg(test)]
mod started_superblock_tests;
mod superblock_rules;
#[cfg(test)]
mod unclean_backpointer_tests;

#[cfg(test)]
mod snapshot_claims_tests;

/// The has-access-ACL flag (#772): an inode with bit 13 of bi_flags set
/// and no access-ACL xattr is the reference checker's
/// `inode_has_access_acl_flag_wrong` (S3, src/inode.rs). The ACL
/// namespace's number has not been seen (src/xattr.rs), so an inode counts
/// as having one when any of its xattrs, in any snapshot, is in a namespace
/// other than `user.` (0) or `trusted.` (3): the flag is named only when no
/// xattr could be the ACL. The reverse, an ACL xattr with the flag clear,
/// is not judged, nor `has_default_acl`, whose bit is open.
fn access_acl_flags(
    inodes: &[Bkey],
    xattrs: &[Bkey],
    decoded: &BTreeMap<Bpos, Inode>,
    r: &mut Report,
) {
    // A value too short for its namespace byte could be anything.
    let may_hold_acl: BTreeSet<u64> = xattrs
        .iter()
        .filter(|k| k.key_type == key_type::XATTR)
        .filter(|k| !matches!(k.value.first(), Some(0 | 3)))
        .map(|k| k.pos.inode)
        .collect();
    for k in inodes {
        if k.key_type != key_type::INODE_V3 || !decoded.contains_key(&k.pos) {
            continue;
        }
        let Ok(raw) = InodeV3Raw::parse(&k.value) else {
            continue;
        };
        if raw.flags & INODE_HAS_ACCESS_ACL != 0 && !may_hold_acl.contains(&k.pos.offset) {
            r.add(
                "inode_has_access_acl_flag_wrong",
                format!(
                    "inode {}: the has-access-ACL flag is set, and it has no ACL xattr",
                    k.pos
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bkey::Bpos;

    #[test]
    fn extent_snapshot_requires_inode_key_at_the_same_snapshot() {
        let mut ancestor = key(key_type::INODE_V3, 7, vec![]);
        ancestor.pos.snapshot = 3;
        let ancestor_ref = [&ancestor];
        assert!(!inode_key_at_snapshot(&ancestor_ref, 9));

        let mut child = ancestor.clone();
        child.pos.snapshot = 9;
        let both = [&ancestor, &child];
        assert!(inode_key_at_snapshot(&both, 9));
    }

    #[test]
    fn judged_key_types_match_the_recorded_reference_verdicts() {
        // Complete local guest matrix, 2026-10-26: no unresolved types,
        // failed plantings or reference crashes. These are type verdicts,
        // not value validation (docs/clean-room.md, #305).
        let recorded: &[(u8, &[u8])] = &[
            (0, &[0, 1, 2, 3, 6, 7, 15, 17, 25, 36, 40]),
            (1, &[0, 1, 2, 3, 8, 9, 23, 25, 29]),
            (2, &[0, 1, 2, 3, 4, 10, 25]),
            (3, &[0, 1, 2, 3, 4, 11, 25]),
            (4, &[0, 1, 2, 3, 12, 20, 24, 25, 27]),
            (5, &[0, 1, 2, 3, 13, 25]),
            (6, &[0, 1, 2, 3, 14, 25]),
            (7, &[0, 1, 2, 3, 16, 19, 25]),
            (8, &[0, 1, 2, 3, 21, 25]),
            (9, &[0, 1, 2, 3, 22, 25]),
            (10, &[0, 1, 2, 3, 25]),
            (11, &[0, 1, 2, 3, 25]),
            (12, &[0, 1, 2, 3, 25]),
            (13, &[0, 1, 2, 3, 25, 28]),
            (14, &[0, 1, 2, 3, 25, 30]),
            (15, &[0, 1, 2, 3, 25, 31]),
            (16, &[0, 1, 2, 3, 25]),
            (17, &[0, 1, 2, 3, 25, 32, 33, 35, 37, 39]),
            (18, &[0, 1, 2, 3, 25]),
            (19, &[0, 1, 2, 3, 25]),
            (20, &[0, 1, 2, 3, 25, 34]),
            (21, &[0, 1, 2, 3, 25]),
            (22, &[0, 1, 2, 3, 25]),
            (23, &[0, 1, 2, 3, 25, 28]),
            (24, &[0, 1, 2, 3, 25]),
            (25, &[0, 1, 2, 3, 25]),
            (26, &[0, 1, 2, 3, 25]),
            (27, &[0, 1, 2, 3, 25, 28]),
            (28, &[0, 1, 2, 3, 25, 38]),
        ];
        assert_eq!(KEY_TYPES_ALLOWED.len(), recorded.len());
        for (id, accepted) in recorded {
            let allowed = KEY_TYPES_ALLOWED
                .iter()
                .find(|(tree, _)| tree == id)
                .unwrap()
                .1;
            for t in 0..=40 {
                assert_eq!(
                    KEY_TYPES_ANYWHERE.contains(&t) || allowed.contains(&t),
                    accepted.contains(&t),
                    "btree {id}, key type {t}: recorded reference verdict differs"
                );
            }
        }
        let xattrs = KEY_TYPES_ALLOWED
            .iter()
            .find(|(tree, _)| *tree == btree_id::XATTRS)
            .unwrap()
            .1;
        assert_eq!(xattrs, &[key_type::HASH_WHITEOUT, key_type::XATTR]);
        let freespace = KEY_TYPES_ALLOWED
            .iter()
            .find(|(tree, _)| *tree == FREESPACE)
            .unwrap()
            .1;
        assert!(
            freespace.is_empty(),
            "set keys are permitted by the common table"
        );
    }

    #[test]
    fn the_reconcile_tree_name_matches_the_reference_diagnostic() {
        // Run 39037096192 prints this name when refusing the exact dirent.
        assert_eq!(journal::btree_name(24), "reconcile_work_phys");
        // The complete #305 matrix prints these four names in its type
        // refusals; numeric fallbacks hide the corresponding findings.
        for (id, name) in [
            (25, "reconcile_hipri_phys"),
            (26, "bucket_to_stripe"),
            (27, "stripe_backpointers"),
            (28, "damage"),
        ] {
            assert_eq!(journal::btree_name(id), name);
        }
        assert_eq!(journal::btree_name(255), "btree255");
    }

    /// An inode_v3 key of a regular file at `0:ino:snapshot`, with `flags`
    /// in bi_flags, that the inode decoder takes.
    fn file_inode(ino: u64, flags: u64) -> Bkey {
        let raw = InodeV3Raw {
            journal_seq: 0,
            hash_seed: 0x1234,
            flags: flags | (21 << 24) | (3 << 20) | (0o100644 << 36),
            sectors: 0,
            size: 0,
            version: 0,
            varints: vec![0; 25],
        };
        Bkey {
            key_type: key_type::INODE_V3,
            size: 0,
            version_hi: 0,
            version_lo: 0,
            pos: Bpos {
                inode: 0,
                offset: ino,
                snapshot: u32::MAX,
            },
            value: raw.encode(),
        }
    }

    /// An xattr key of inode `ino` in namespace `ns`.
    fn xattr(ino: u64, ns: u8) -> Bkey {
        let mut value = vec![ns, 1, 1, 0, b'a', b'v'];
        value.resize(8, 0);
        Bkey {
            key_type: key_type::XATTR,
            size: 0,
            version_hi: 0,
            version_lo: 0,
            pos: Bpos {
                inode: ino,
                offset: 99,
                snapshot: u32::MAX,
            },
            value,
        }
    }

    fn acl_flag_report(inodes: &[Bkey], xattrs: &[Bkey]) -> Report {
        let decoded = inodes
            .iter()
            .map(|k| (k.pos, Inode::from_key(k).expect("the inode decodes")))
            .collect();
        let mut r = Report::default();
        access_acl_flags(inodes, xattrs, &decoded, &mut r);
        r
    }

    #[test]
    fn an_inode_flagged_with_an_access_acl_and_no_acl_xattr_is_named() {
        // #772: the reference checker 1.39.7 reported "inode has
        // BCH_INODE_has_access_acl set but no acl xattr" for a file whose
        // flags word was 0x15302000.
        let flagged = file_inode(4096, INODE_HAS_ACCESS_ACL);
        for xattrs in [
            vec![],
            vec![xattr(4096, 0)],
            vec![xattr(4096, 3)],
            vec![xattr(4097, 7)],
        ] {
            let r = acl_flag_report(std::slice::from_ref(&flagged), &xattrs);
            assert_eq!(
                r.problems,
                vec![Problem {
                    kind: "inode_has_access_acl_flag_wrong",
                    detail: format!(
                        "inode {}: the has-access-ACL flag is set, and it has no ACL xattr",
                        flagged.pos
                    ),
                }],
                "xattrs {xattrs:?}"
            );
        }
        // Controls: the flag clear, and the flag set beside an xattr in a
        // namespace that could be the ACL's.
        assert!(acl_flag_report(&[file_inode(4096, 0)], &[]).clean());
        assert!(acl_flag_report(&[flagged], &[xattr(4096, 7)]).clean());
    }

    /// A key at `0:offset`, as the snapshot btrees file theirs.
    fn key(key_type: u8, offset: u64, value: Vec<u8>) -> Bkey {
        Bkey {
            key_type,
            size: 0,
            version_hi: 0,
            version_lo: 0,
            pos: Bpos {
                inode: 0,
                offset,
                snapshot: 0,
            },
            value,
        }
    }

    #[test]
    fn a_btree_backpointer_must_agree_with_its_node() {
        let pos = Bpos {
            inode: u64::MAX,
            offset: u64::MAX,
            snapshot: u32::MAX,
        };
        let mut value = vec![btree_id::INODES, 2, DATA_BTREE, 0, 0, 0, 0, 0];
        value.extend_from_slice(&64u32.to_le_bytes());
        value.extend_from_slice(&pos.snapshot.to_le_bytes());
        value.extend_from_slice(&pos.offset.to_le_bytes());
        value.extend_from_slice(&pos.inode.to_le_bytes());
        let bp = key(KEY_BACKPOINTER, 400 << 16, value);
        let check = |bp: &Bkey| {
            let mut r = Report::default();
            btree_backpointer(btree_id::INODES, pos, 64, bp, &mut r);
            r
        };
        assert!(check(&bp).clean());
        for length in [0u32, 63, 65, u32::MAX] {
            let mut changed = bp.clone();
            changed.value[8..12].copy_from_slice(&length.to_le_bytes());
            let r = check(&changed);
            assert_eq!(r.problems.len(), 1);
            assert_eq!(r.problems[0].kind, "backpointer_to_missing_ptr");
        }
        for len in 0..12 {
            let mut changed = bp.clone();
            changed.value.truncate(len);
            assert!(!check(&changed).clean());
        }
        // Reference-accepted field mutations must not create new findings.
        let mut unjudged = bp.clone();
        unjudged.value[..8].fill(255);
        unjudged.value[12..16].fill(0);
        unjudged.value[16..32].fill(0);
        assert!(check(&unjudged).clean());
    }

    #[test]
    fn a_btree_backpointer_for_an_existing_node_must_be_at_its_pointer() {
        let pos = Bpos {
            inode: 7,
            offset: 11,
            snapshot: 0,
        };
        let nodes = BTreeMap::from([
            ((btree_id::INODES, pos), BTreeSet::from([400 << 16])),
            ((btree_id::EXTENTS, pos), BTreeSet::from([500 << 16])),
        ]);
        let mut value = vec![btree_id::INODES, 2, DATA_BTREE, 0, 0, 0, 0, 0];
        value.extend_from_slice(&64u32.to_le_bytes());
        value.extend_from_slice(&pos.snapshot.to_le_bytes());
        value.extend_from_slice(&pos.offset.to_le_bytes());
        value.extend_from_slice(&pos.inode.to_le_bytes());

        let correctly_placed = key(KEY_BACKPOINTER, 400 << 16, value.clone());
        assert!(!misplaced_btree_backpointer(&correctly_placed, &nodes));

        let moved = key(KEY_BACKPOINTER, (400 << 16) - 1, value.clone());
        assert!(misplaced_btree_backpointer(&moved, &nodes));

        // The independent field-mutation oracle accepts a changed tree id
        // at a real node address, even when another tree has the same bound.
        let mut header_changed = correctly_placed.clone();
        header_changed.value[0] = btree_id::EXTENTS;
        assert!(!misplaced_btree_backpointer(&header_changed, &nodes));

        // An absent target is not enough evidence to judge a backpointer;
        // this is the reference-accepted missing-node case from #230.
        value[12..32].fill(0);
        let unknown_target = key(KEY_BACKPOINTER, (400 << 16) - 1, value);
        assert!(!misplaced_btree_backpointer(&unknown_target, &nodes));
    }

    /// Backpointer fields observed by the reference tools, checked against
    /// the extent they are supposed to describe.
    #[test]
    fn an_unclaimed_backpointer_is_reported_only_where_its_bucket_disagrees() {
        // The value of a backpointer to the extent at 2147483766:8, eight
        // sectors long, at device sector 1000 (bucket 15 of 64 sectors).
        let mut value = vec![btree_id::EXTENTS, 0, DATA_USER, 0, 0, 0, 0, 0];
        value.extend_from_slice(&8u32.to_le_bytes());
        value.extend_from_slice(&u32::MAX.to_le_bytes());
        value.extend_from_slice(&8u64.to_le_bytes());
        value.extend_from_slice(&2147483766u64.to_le_bytes());
        let at = 1000u64 << 16;
        let bp = key(KEY_BACKPOINTER, at, value);
        let bps = BTreeMap::from([(at, &bp)]);
        let run = |pointers: Vec<u64>, dirty: u32| {
            let extents = BTreeMap::from([((2147483766u64, 8u64), pointers)]);
            let mut r = Report::default();
            unclaimed_backpointers(
                &bps,
                &extents,
                &BTreeMap::from([(
                    15u64,
                    BucketAlloc {
                        gen: 0,
                        data_type: DATA_USER,
                        dirty,
                    },
                )]),
                64,
                &mut r,
            );
            r.problems
        };
        // Elsewhere, and the bucket holds other than its backpointers say.
        let problems = run(vec![2000], 16);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, "backpointer_to_missing_ptr");
        // Elsewhere, with the bucket's sectors adding up: left alone.
        assert!(run(vec![2000], 8).is_empty());
        // The extent does point there.
        assert!(run(vec![1000], 16).is_empty());
    }

    /// The buckets the reference passes (#563): none of their backpointers is
    /// reported, whichever extent it names.
    #[test]
    fn an_unclaimed_backpointer_is_left_alone_in_a_bucket_the_reference_passes() {
        let mut value = vec![btree_id::EXTENTS, 0, DATA_USER, 0, 0, 0, 0, 0];
        value.extend_from_slice(&8u32.to_le_bytes());
        value.extend_from_slice(&u32::MAX.to_le_bytes());
        value.extend_from_slice(&8u64.to_le_bytes());
        value.extend_from_slice(&2147483766u64.to_le_bytes());
        let at = 1000u64 << 16;
        let bp = key(KEY_BACKPOINTER, at, value);
        let bps = BTreeMap::from([(at, &bp)]);
        let extents = BTreeMap::from([((2147483766u64, 8u64), vec![2000u64])]);
        let run = |alloc: Option<BucketAlloc>| {
            let alloc = alloc.into_iter().map(|a| (15u64, a)).collect();
            let mut r = Report::default();
            unclaimed_backpointers(&bps, &extents, &alloc, 64, &mut r);
            r.problems
        };
        let bucket = |gen, data_type, dirty| {
            Some(BucketAlloc {
                gen,
                data_type,
                dirty,
            })
        };
        // At another generation than its bucket's: no sectors to total.
        assert!(run(bucket(1, 0, 0)).is_empty());
        assert!(run(bucket(1, DATA_USER, 64)).is_empty());
        // In a bucket that holds no extents' data.
        assert!(run(bucket(0, DATA_JOURNAL, 64)).is_empty());
        assert!(run(bucket(0, DATA_SUPERBLOCK, 64)).is_empty());
        // At its bucket's generation, those are judged, in a bucket with no
        // alloc key too.
        assert_eq!(run(bucket(0, 0, 0)).len(), 1);
        assert_eq!(run(bucket(0, DATA_BTREE, 64)).len(), 1);
        assert_eq!(run(None).len(), 1);
    }

    /// #214's reason, against this judgement: a lagging alloc key chooses which
    /// buckets are looked at, and reports nothing by itself. Every backpointer
    /// names an extent that points at it, and no dirty count makes it stale.
    #[test]
    fn a_lagging_alloc_key_alone_reports_no_backpointer() {
        let mut value = vec![btree_id::EXTENTS, 0, DATA_USER, 0, 0, 0, 0, 0];
        value.extend_from_slice(&8u32.to_le_bytes());
        value.extend_from_slice(&u32::MAX.to_le_bytes());
        value.extend_from_slice(&8u64.to_le_bytes());
        value.extend_from_slice(&2147483766u64.to_le_bytes());
        let at = 1000u64 << 16;
        let bp = key(KEY_BACKPOINTER, at, value);
        let bps = BTreeMap::from([(at, &bp)]);
        let extents = BTreeMap::from([((2147483766u64, 8u64), vec![1000u64])]);
        for dirty in [0, 1, 8, 64] {
            for gen in [0, 1] {
                let alloc = BTreeMap::from([(
                    15u64,
                    BucketAlloc {
                        gen,
                        data_type: DATA_USER,
                        dirty,
                    },
                )]);
                let mut r = Report::default();
                unclaimed_backpointers(&bps, &extents, &alloc, 64, &mut r);
                assert!(r.problems.is_empty(), "{:?}", r.problems);
            }
        }
    }

    #[test]
    fn a_backpointer_value_must_agree_with_its_extent() {
        // #256, reference run 39018152705, block4k seed 1659443.
        let mut extent = key(key_type::EXTENT, 8, Vec::new());
        extent.pos.inode = 2147483766;
        extent.pos.snapshot = u32::MAX;
        extent.size = 8;
        let e = DataExtent {
            file_start: 0,
            len: 8,
            ptr: crate::extent::Ptr {
                dev: 0,
                offset: 17040,
                gen: 0,
                flags: 0,
            },
            crc: None,
            skip: 0,
        };
        let mut value = vec![0, 0, DATA_USER, 0, 0, 0, 0, 0];
        value.extend_from_slice(&8u32.to_le_bytes());
        value.extend_from_slice(&u32::MAX.to_le_bytes());
        value.extend_from_slice(&8u64.to_le_bytes());
        value.extend_from_slice(&2147483766u64.to_le_bytes());
        let bp = key(KEY_BACKPOINTER, 1116733440, value);
        let findings = |bp: &Bkey, e: &DataExtent| {
            let mut r = Report::default();
            data_backpointer(
                &extent,
                e,
                None,
                &BTreeMap::from([(bp.pos.offset, bp)]),
                &mut r,
            );
            r.problems
        };
        assert!(findings(&bp, &e).is_empty());
        // The exact mutation changes length and snapshot in one word.
        let mut bad = bp.clone();
        bad.value[8..16].copy_from_slice(&1u64.to_le_bytes());
        let problems = findings(&bad, &e);
        assert!(problems
            .iter()
            .any(|p| p.kind == "backpointer_to_missing_ptr"
                && p.detail.contains(&extent.pos.to_string())));
        // A generation other than the pointer's (#427).
        let mut gen = bp.clone();
        gen.value[3] = 0xff;
        assert!(findings(&gen, &e)
            .iter()
            .any(|p| p.kind == "backpointer_to_missing_ptr"));
        // The target snapshot alone is not compared: the reference judged
        // that change clean (run 39094186901, #348).
        let mut snapshot = bp.clone();
        snapshot.value[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert!(findings(&snapshot, &e).is_empty());
        // Each documented field, and every short value, is checked safely.
        for at in [0, 1, 2, 8, 16, 24] {
            let mut bad = bp.clone();
            bad.value[at] ^= 1;
            assert_eq!(
                findings(&bad, &e)[0].kind,
                "backpointer_to_missing_ptr",
                "byte {at}"
            );
        }
        for len in 0..32 {
            let mut bad = bp.clone();
            bad.value.truncate(len);
            assert_eq!(
                findings(&bad, &e)[0].kind,
                "backpointer_to_missing_ptr",
                "length {len}"
            );
        }
        let mut missing = Report::default();
        data_backpointer(&extent, &e, None, &BTreeMap::new(), &mut missing);
        assert_eq!(missing.problems[0].kind, "missing_backpointer");

        // Whole compressed regions use their physical length; an
        // uncompressed piece uses its live length and offset in the region.
        let mut e = e;
        e.crc = Some(crate::extent::Crc {
            compressed_size: 2,
            uncompressed_size: 8,
            offset: 0,
            nonce: 0,
            csum_type: 5,
            compression_type: crate::extent::compression::LZ4,
            csum_hi: 0,
            csum_lo: 0,
        });
        let mut compressed = bp.clone();
        compressed.value[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert!(findings(&compressed, &e).is_empty());
        let c = e.crc.as_mut().unwrap();
        c.compression_type = crate::extent::compression::NONE;
        c.offset = 136;
        c.uncompressed_size = 256;
        let mut piece = bp.clone();
        piece.pos.offset |= 136;
        assert!(findings(&piece, &e).is_empty());
        // The existing exclusions stay excluded.
        e.crc.as_mut().unwrap().compression_type = crate::extent::compression::LZ4;
        assert!(findings(&bad, &e).is_empty());
        e.crc = None;
        e.ptr.flags = crate::extent::PTR_UNWRITTEN;
        assert!(findings(&bad, &e).is_empty());
    }

    /// A snapshot tree's value: master subvolume, then root snapshot.
    fn tree(subvol: u32, root: u32) -> Vec<u8> {
        [subvol.to_le_bytes(), root.to_le_bytes()].concat()
    }

    /// A snapshot's value naming `tree`, with `skiplist`.
    fn snapshot(tree: u32, skiplist: [u32; 3]) -> Vec<u8> {
        let mut v = vec![0u8; SNAP_SKIPLIST + 12];
        v[SNAP_TREE..SNAP_TREE + 4].copy_from_slice(&tree.to_le_bytes());
        for (i, s) in skiplist.iter().enumerate() {
            let at = SNAP_SKIPLIST + 4 * i;
            v[at..at + 4].copy_from_slice(&s.to_le_bytes());
        }
        v
    }

    /// [`snapshot`], `depth` parents below its root.
    fn snapshot_at(tree: u32, skiplist: [u32; 3], depth: u32) -> Vec<u8> {
        let mut v = snapshot(tree, skiplist);
        v[SNAP_DEPTH..SNAP_DEPTH + 4].copy_from_slice(&depth.to_le_bytes());
        v
    }

    /// The kinds `snapshot_links` reports for these btrees.
    fn kinds(
        trees: &[(u32, Vec<u8>)],
        snapshots: &[(u32, Vec<u8>)],
        parents: &[(u32, u32)],
        subvolumes: &[u32],
    ) -> Vec<&'static str> {
        let mut btrees = BTreeMap::new();
        btrees.insert(
            SNAPSHOT_TREES,
            trees
                .iter()
                .map(|(id, v)| key(KEY_SNAPSHOT_TREE, u64::from(*id), v.clone()))
                .collect(),
        );
        btrees.insert(
            SNAPSHOTS,
            snapshots
                .iter()
                .map(|(id, v)| key(KEY_SNAPSHOT, u64::from(*id), v.clone()))
                .collect(),
        );
        let parents = parents.iter().copied().collect();
        let subvolumes = subvolumes.iter().map(|&s| (s, (0, 0))).collect();
        let mut r = Report::default();
        snapshot_links(&btrees, &parents, &subvolumes, &mut r);
        r.problems.iter().map(|p| p.kind).collect()
    }

    /// Tree 1 of subvolume 1, rooted at 100, with 99 under it; 99's
    /// skiplist names its parent.
    #[test]
    fn consistent_snapshot_links_are_clean() {
        let clean = kinds(
            &[(1, tree(1, 100))],
            &[
                (100, snapshot(1, [0; 3])),
                (99, snapshot_at(1, [100, 0, 0], 1)),
            ],
            &[(100, 0), (99, 100)],
            &[1],
        );
        assert!(clean.is_empty(), "{clean:?}");
        // Without a snapshot_trees btree there is nothing to link.
        let mut r = Report::default();
        snapshot_links(&BTreeMap::new(), &BTreeMap::new(), &BTreeMap::new(), &mut r);
        assert!(r.problems.is_empty());
    }

    /// The reference's verdicts on negative totals: `nr_inodes` at -1 is
    /// "Accounting underflow" (S8, run 40462927967); the two `inum` keys the
    /// differential runs changed were clean (#588, #701).
    #[test]
    fn a_negative_total_is_an_underflow_except_on_an_inum_key() {
        let kinds = |inode: u64, counters: &[i64]| {
            let mut k = key(
                KEY_ACCOUNTING,
                0,
                counters.iter().flat_map(|c| c.to_le_bytes()).collect(),
            );
            k.pos.inode = inode;
            let mut btrees = BTreeMap::new();
            btrees.insert(ACCOUNTING, vec![k]);
            let mut r = Report::default();
            check_accounting_underflow(&btrees, &mut r);
            r.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds(ACCT_NR_INODES, &[-1]), ["accounting_underflow"]);
        assert_eq!(kinds(ACCT_NR_INODES, &[3]), Vec::<&str>::new());
        // #701: default.img and block4k.img, seed 1661384, counter 1.
        assert_eq!(
            kinds(577305179381039104, &[14, -2938438894180292487, 14]),
            Vec::<&str>::new()
        );
        // #588: block4k.img, seed 1659499, counter 0.
        assert_eq!(
            kinds(609393326726053888, &[-1099511627775, 0, 0]),
            Vec::<&str>::new()
        );
        assert_eq!(577305179381039104u64 >> 56, ACCT_INUM);
        assert_eq!(609393326726053888u64 >> 56, ACCT_INUM);
        // Every other kind is still judged.
        assert_eq!(
            kinds(ACCT_SNAPSHOT_BTREE << 56, &[-1, 0, 0]),
            ["accounting_underflow"]
        );
    }

    #[test]
    fn accounting_keys_the_reference_refuses_are_named() {
        // The guest probes of #219 on default.img: each change below was
        // refused, and the unchanged keys and the three-counter and
        // one-counter values were accepted.
        let acct = |inode: u64, offset: u64, snapshot: u32, counters: usize| {
            let mut k = key(KEY_ACCOUNTING, offset, vec![0; counters * 8]);
            k.pos.inode = inode;
            k.pos.snapshot = snapshot;
            let mut report = Report::default();
            check_key_fields(ACCOUNTING, &k, &mut report);
            report.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        let nr_inodes = 0;
        let replicas = 0x0203_0101_0000_0000;
        let dev_data_type = 0x0300_0000_0000_0000;
        for clean in [
            acct(nr_inodes, 0, 0, 1),
            acct(nr_inodes, 0, 0, 3),
            acct(replicas, 0, 0, 1),
            acct(0x0203_0201_0001_0000, 0, 0, 1), // 1/2 [0 1]
            acct(dev_data_type, 0, 0, 3),
            acct(dev_data_type, 0, 0, 1),
            acct(0x0305_0900_0000_0000, 0, 0, 3),
        ] {
            assert!(clean.is_empty(), "{clean:?}");
        }
        let junk = ["accounting_key_junk_at_end"];
        assert_eq!(acct(nr_inodes, 0, 1, 1), junk);
        assert_eq!(acct(nr_inodes, 1, 0, 1), junk);
        assert_eq!(acct(nr_inodes, 1 << 63, 0, 1), junk);
        assert_eq!(acct(nr_inodes | 0xff, 0, 0, 1), junk);
        assert_eq!(acct(nr_inodes | 1 << 48, 0, 0, 1), junk);
        assert_eq!(acct(replicas, 0, 1, 1), junk);
        assert_eq!(acct(replicas, 1, 0, 1), junk);
        assert_eq!(acct(replicas | 0xff, 0, 0, 1), junk);
        assert_eq!(acct(replicas | 1 << 16, 0, 0, 1), junk);
        assert_eq!(acct(dev_data_type, 0, 1, 3), junk);
        assert_eq!(acct(dev_data_type, 1, 0, 3), junk);
        assert_eq!(acct(dev_data_type | 0xff, 0, 0, 3), junk);
        assert_eq!(acct(dev_data_type | 1 << 32, 0, 0, 3), junk);
        let bad = ["accounting_replicas_bad"];
        assert_eq!(acct(0x0203_0001_0000_0000, 0, 0, 1), bad); // 1/0 []
        assert_eq!(acct(0x0203_0102_0000_0000, 0, 0, 1), bad); // 2/1 [0]
        assert_eq!(acct(0x0203_0105_0000_0000, 0, 0, 1), bad); // 5/1 [0]
        assert_eq!(acct(0x0203_0201_0000_0000, 0, 0, 1), bad); // 1/2 [0 0]
        let counters = ["accounting_key_counters_bad"];
        assert_eq!(acct(nr_inodes, 0, 0, 0), counters);
        assert_eq!(acct(nr_inodes, 0, 0, 4), counters);
        assert_eq!(acct(replicas, 0, 0, 0), counters);
        assert_eq!(acct(replicas, 0, 0, 4), counters);
        assert_eq!(acct(dev_data_type, 0, 0, 4), counters);
        assert_eq!(acct(dev_data_type, 0, 0, 5), counters);
    }

    #[test]
    fn a_replicas_key_requiring_all_of_several_devices_is_named() {
        // The guest probe of 2026-11-03 (#422): "bad nr_required" for 2/2,
        // 3/3 and 4/4, and not for 1/1 or for fewer than all of several.
        let replicas = |inode: u64| {
            let mut k = key(KEY_ACCOUNTING, 0, vec![1; 8]);
            k.pos.inode = inode;
            field_kinds(ACCOUNTING, &k)
        };
        let bad = ["accounting_replicas_bad"];
        assert_eq!(replicas(0x0203_0202_0001_0000), bad); // 2/2 [0 1]
        assert_eq!(replicas(0x0203_0303_0001_0200), bad); // 3/3 [0 1 2]
        assert_eq!(replicas(0x0204_0404_0001_0203), bad); // 4/4 [0 1 2 3]
        let none = Vec::<&str>::new();
        assert_eq!(replicas(0x0203_0101_0000_0000), none); // 1/1 [0]
        assert_eq!(replicas(0x0203_0201_0001_0000), none); // 1/2 [0 1]
        assert_eq!(replicas(0x0203_0302_0001_0200), none); // 2/3 [0 1 2]
        assert_eq!(replicas(0x0203_0403_0001_0203), none); // 3/4 [0 1 2 3]
    }

    /// The problems `check_key_fields` names for one key.
    fn field_kinds(id: u8, k: &Bkey) -> Vec<&'static str> {
        let mut report = Report::default();
        check_key_fields(id, k, &mut report);
        report.problems.iter().map(|p| p.kind).collect()
    }

    #[test]
    fn an_inline_data_key_with_a_size_past_its_offset_is_named() {
        // Differential runs 47861176217 and 48635154765 (#835): the
        // reference refuses an inline_data key whose size was changed to
        // more than its offset ("size greater than offset (2 > 1)").
        let mut k = key(key_type::INLINE_DATA, 8, vec![1; 104]);
        k.pos.offset = 1;
        k.size = 1;
        assert_eq!(field_kinds(btree_id::EXTENTS, &k), Vec::<&str>::new());
        k.size = 2;
        assert_eq!(
            field_kinds(btree_id::EXTENTS, &k),
            ["bkey_size_exceeds_offset"]
        );
        // A value longer than the size is not what the reference refuses.
        k.size = 1;
        k.value = vec![1; 1024];
        assert_eq!(field_kinds(btree_id::EXTENTS, &k), Vec::<&str>::new());
    }

    #[test]
    fn a_backpointer_value_shorter_than_its_fields_is_named() {
        // The guest probe of 2026-10-27 (#426): "bad val size (24 < 32)".
        assert_eq!(
            field_kinds(BACKPOINTERS, &key(KEY_BACKPOINTER, 1, vec![0; 32])),
            Vec::<&str>::new()
        );
        assert_eq!(
            field_kinds(BACKPOINTERS, &key(KEY_BACKPOINTER, 1, vec![0; 24])),
            ["bkey_val_size_too_small"]
        );
    }

    #[test]
    fn a_subvolume_with_a_parent_and_no_children_entry_is_named() {
        // The guest cases of #418 (#419): "subvolume not set in
        // subvolume_children btree".
        let subvolume = |id: u64, fs_parent: u32| {
            let mut value = vec![0; SUBVOL_FS_PARENT + 4];
            value[SUBVOL_FS_PARENT..].copy_from_slice(&fs_parent.to_le_bytes());
            key(KEY_SUBVOLUME, id, value)
        };
        let entry = |parent: u64, child: u64| {
            let mut k = key(KEY_SET, child, Vec::new());
            k.pos.inode = parent;
            k
        };
        let judge = |entries: Vec<Bkey>| {
            let mut trees = BTreeMap::new();
            trees.insert(SUBVOLUMES, vec![subvolume(1, 0), subvolume(2, 1)]);
            trees.insert(SUBVOLUME_CHILDREN, entries);
            let mut report = Report::default();
            subvolume_children(&trees, &mut report);
            report.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        assert_eq!(judge(vec![entry(1, 2)]), Vec::<&str>::new());
        assert_eq!(judge(Vec::new()), ["subvol_children_entry_missing"]);
    }

    #[test]
    fn a_bucket_no_bucket_gens_key_covers_is_at_generation_0() {
        // Differential run 40862227140 (#471): the key's type was changed.
        let kinds = |gen: u8, key_type: u8| {
            let trees = BTreeMap::from([(BUCKET_GENS, vec![key(key_type, 0, vec![0; 256])])]);
            let mut r = Report::default();
            bucket_gens_against_alloc(&trees, &BTreeMap::from([(82, gen)]), 0, &mut r);
            r.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds(0, KEY_SET), Vec::<&str>::new());
        assert_eq!(kinds(1, KEY_SET), ["incorrect_gen_in_bucket_gens"]);
        assert_eq!(kinds(1, KEY_BUCKET_GENS), ["incorrect_gen_in_bucket_gens"]);
    }

    #[test]
    fn a_snapshot_reserved_pad_field_the_reference_refuses_is_named() {
        // The guest probe of 2026-11-02 (#465): bytes 60..64 of the value,
        // and no other, are "reserved pad field nonzero".
        let mut value = vec![0; 64];
        assert_eq!(
            field_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, value.clone())),
            Vec::<&str>::new()
        );
        for byte in 0..64 {
            value[byte] = 0x80;
            let want: &[&str] = if byte >= 60 {
                &["snapshot_pad_nonzero"]
            } else {
                &[]
            };
            assert_eq!(
                field_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, value.clone())),
                want,
                "byte {byte}"
            );
            value[byte] = 0;
        }
        // A value that ends before the field holds nothing to refuse, and
        // words past it are not read.
        assert_eq!(
            field_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, vec![0xff; 56])),
            Vec::<&str>::new()
        );
        let mut longer = vec![0; 72];
        longer[64..].fill(0xff);
        assert_eq!(
            field_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, longer.clone())),
            Vec::<&str>::new()
        );
        longer[63] = 1;
        assert_eq!(
            field_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, longer)),
            ["snapshot_pad_nonzero"]
        );
        // The same bytes of another key type mean nothing here.
        assert_eq!(
            field_kinds(SNAPSHOTS, &key(KEY_SET, 1, vec![0xff; 64])),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn snapshot_and_subvolume_value_sizes_are_checked() {
        for (tree, key_type, minimum) in [
            (SNAPSHOTS, KEY_SNAPSHOT, SNAP_MIN_BYTES),
            (SUBVOLUMES, KEY_SUBVOLUME, SUBVOL_MIN_BYTES),
        ] {
            for bytes in 0..=minimum + 1 {
                let expected = if bytes < minimum {
                    vec!["bkey_val_size_too_small"]
                } else {
                    Vec::new()
                };
                assert_eq!(
                    field_kinds(tree, &key(key_type, 1, vec![0; bytes])),
                    expected,
                    "tree {tree}, {bytes} bytes, minimum {minimum}"
                );
            }
            assert!(field_kinds(tree, &key(KEY_SET, 1, Vec::new())).is_empty());
            assert!(field_kinds(btree_id::INODES, &key(key_type, 1, Vec::new())).is_empty());
        }
    }

    #[test]
    fn a_deleted_subvolume_is_not_a_subvolume_children_target() {
        for state in SUBVOL_STATES {
            let mut value = vec![0; 48];
            value[SUBVOL_FS_PARENT..SUBVOL_FS_PARENT + 4].copy_from_slice(&1u32.to_le_bytes());
            value[SUBVOL_STATE..SUBVOL_STATE + 4].copy_from_slice(&state.to_le_bytes());
            let mut entry = key(KEY_SET, 2, Vec::new());
            entry.pos.inode = 1;
            let trees = BTreeMap::from([
                (SUBVOLUMES, vec![key(KEY_SUBVOLUME, 2, value)]),
                (SUBVOLUME_CHILDREN, vec![entry]),
            ]);
            let mut report = Report::default();
            subvolume_children(&trees, &mut report);
            let kinds: Vec<_> = report.problems.iter().map(|problem| problem.kind).collect();
            assert_eq!(
                kinds,
                if state == SUBVOL_STATES[2] {
                    vec!["subvol_children_entry_wrong"]
                } else {
                    Vec::new()
                },
                "state {state:#x}"
            );
        }
    }

    #[test]
    fn subvolume_states_are_judged_only_against_references() {
        for state in [SUBVOL_LIVE, SUBVOL_UNLINKED, SUBVOL_DELETED, 0, u32::MAX] {
            let mut value = vec![0; 48];
            value[SUBVOL_STATE..SUBVOL_STATE + 4].copy_from_slice(&state.to_le_bytes());
            let mut snapshot = vec![0; 64];
            snapshot[SNAP_SUBVOL..SNAP_SUBVOL + 4].copy_from_slice(&2u32.to_le_bytes());
            snapshot[SNAP_STATE..SNAP_STATE + 4].copy_from_slice(&SNAP_LIVE.to_le_bytes());
            let mut tree = vec![0; 8];
            tree[..4].copy_from_slice(&2u32.to_le_bytes());
            let mut trees = BTreeMap::from([
                (SUBVOLUMES, vec![key(KEY_SUBVOLUME, 2, value)]),
                (SNAPSHOTS, vec![key(KEY_SNAPSHOT, 10, snapshot)]),
                (SNAPSHOT_TREES, vec![key(KEY_SNAPSHOT_TREE, 20, tree)]),
            ]);
            let mut report = Report::default();
            let unavailable = subvolume_states(&trees, &mut report);
            assert_eq!(
                unavailable.contains(&2),
                matches!(state, SUBVOL_UNLINKED | SUBVOL_DELETED)
            );
            let kinds: Vec<_> = report.problems.iter().map(|problem| problem.kind).collect();
            assert_eq!(
                kinds,
                if state == SUBVOL_DELETED {
                    vec![
                        "snapshot_subvol_state_mismatch",
                        "snapshot_tree_to_missing_subvol",
                    ]
                } else {
                    Vec::new()
                }
            );
            trees.remove(&SNAPSHOTS);
            trees.remove(&SNAPSHOT_TREES);
            let mut report = Report::default();
            subvolume_states(&trees, &mut report);
            assert!(report.clean());
            trees.get_mut(&SUBVOLUMES).unwrap()[0].pos.offset = 1;
            subvolume_states(&trees, &mut report);
            assert_eq!(
                report
                    .problems
                    .iter()
                    .any(|problem| problem.kind == "root_subvol_missing"),
                matches!(state, SUBVOL_UNLINKED | SUBVOL_DELETED)
            );
        }
    }

    #[test]
    fn a_subvolume_state_the_reference_calls_unset_is_named() {
        // The guest probe of 2026-11-02 (#469): a zero word at bytes 40..44,
        // or a value of 16 bytes or more that ends before it. Other words
        // have other verdicts, none of them "unset".
        let unset_kinds = |k: &Bkey| {
            let mut report = Report::default();
            check_subvolume_state("subvolumes", k, &mut report);
            report.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        let live = |state: u32| {
            let mut value = vec![0; 48];
            value[40..44].copy_from_slice(&state.to_le_bytes());
            value
        };
        assert_eq!(
            unset_kinds(&key(KEY_SUBVOLUME, 1, live(0))),
            ["subvol_state_bad"]
        );
        for state in [1, 0x8000_0000, 0x4ad5_447e, u32::MAX] {
            assert_eq!(
                unset_kinds(&key(KEY_SUBVOLUME, 1, live(state))),
                Vec::<&str>::new(),
                "state {state:#x}"
            );
        }
        for bytes in [16, 24, 32, 40] {
            assert_eq!(
                unset_kinds(&key(KEY_SUBVOLUME, 1, vec![0xff; bytes])),
                ["subvol_state_bad"],
                "{bytes} bytes"
            );
        }
        for bytes in [0, 8] {
            assert_eq!(
                unset_kinds(&key(KEY_SUBVOLUME, 1, vec![0xff; bytes])),
                Vec::<&str>::new(),
                "{bytes} bytes"
            );
        }
        let mut longer = live(0);
        longer.resize(64, 0xff);
        assert_eq!(
            unset_kinds(&key(KEY_SUBVOLUME, 1, longer)),
            ["subvol_state_bad"]
        );
        assert_eq!(
            state_kinds(SUBVOLUMES, &key(KEY_SET, 1, vec![0; 48])),
            Vec::<&str>::new()
        );
    }

    fn state_kinds(id: u8, k: &Bkey) -> Vec<&'static str> {
        kinds_at(STATE_REQUIRED_FROM, id, k)
    }

    fn kinds_at(version: Version, id: u8, k: &Bkey) -> Vec<&'static str> {
        let mut report = Report::default();
        check_state_words(version, id, k, &mut report);
        report.problems.iter().map(|p| p.kind).collect()
    }

    #[test]
    fn a_snapshot_state_word_the_reference_judges_is_named() {
        // The guest probes of 2026-11-03 (#487).
        let snapshot = |word: u32| {
            let mut value = vec![0; 64];
            value[SNAP_STATE..SNAP_STATE + 4].copy_from_slice(&word.to_le_bytes());
            key(KEY_SNAPSHOT, 1, value)
        };
        for word in SNAP_STATES {
            assert_eq!(state_kinds(SNAPSHOTS, &snapshot(word)), Vec::<&str>::new());
            for (bits, kind) in [
                (0b1u32, "snapshot_state_bitflip"),
                (0b11, "snapshot_state_bitflip"),
                (0b111, "snapshot_state_bad"),
                (0b11_1111, "snapshot_state_bad"),
                (0b111_1111, "snapshot_state_bad"),
            ] {
                assert_eq!(
                    state_kinds(SNAPSHOTS, &snapshot(word ^ bits)),
                    [kind],
                    "{word:#x} ^ {bits:#b}"
                );
            }
        }
        for word in [0, 1, 0x8000_0000, u32::MAX] {
            assert_eq!(
                state_kinds(SNAPSHOTS, &snapshot(word)),
                ["snapshot_state_bad"],
                "{word:#x}"
            );
        }
        // A value that ends before the word reads as unset, and one too
        // short for its fixed fields is refused for its size.
        for bytes in [24, 32, 40, 48, 56] {
            assert_eq!(
                state_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, vec![0xff; bytes])),
                ["snapshot_state_bad"],
                "{bytes} bytes"
            );
        }
        for bytes in [0, 8, 16] {
            assert_eq!(
                state_kinds(SNAPSHOTS, &key(KEY_SNAPSHOT, 1, vec![0xff; bytes])),
                Vec::<&str>::new(),
                "{bytes} bytes"
            );
        }
        assert_eq!(
            state_kinds(SNAPSHOTS, &key(KEY_SET, 1, vec![0xff; 64])),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_subvolume_state_or_pad_word_the_reference_judges_is_named() {
        // The guest probes of 2026-11-03 (#487).
        let subvolume = |word: u32, pad: u32| {
            let mut value = vec![0; 48];
            value[SUBVOL_STATE..SUBVOL_STATE + 4].copy_from_slice(&word.to_le_bytes());
            value[SUBVOL_PAD..SUBVOL_PAD + 4].copy_from_slice(&pad.to_le_bytes());
            key(KEY_SUBVOLUME, 1, value)
        };
        for word in SUBVOL_STATES {
            assert_eq!(
                state_kinds(SUBVOLUMES, &subvolume(word, 0)),
                Vec::<&str>::new()
            );
            for (bits, kind) in [
                (0b1u32, "subvol_state_bitflip"),
                (0b11, "subvol_state_bitflip"),
                (0b111, "subvol_state_bad"),
                (0b11_1111, "subvol_state_bad"),
                (0b111_1111, "subvol_state_invalid"),
            ] {
                assert_eq!(
                    state_kinds(SUBVOLUMES, &subvolume(word ^ bits, 0)),
                    [kind],
                    "{word:#x} ^ {bits:#b}"
                );
            }
        }
        for word in [1, 0x8000_0000, u32::MAX] {
            assert_eq!(
                state_kinds(SUBVOLUMES, &subvolume(word, 0)),
                ["subvol_state_invalid"],
                "{word:#x}"
            );
        }
        for pad in [1, 0x80, 0x8000_0000, u32::MAX] {
            assert_eq!(
                state_kinds(SUBVOLUMES, &subvolume(SUBVOL_LIVE, pad)),
                ["subvol_pad_nonzero"],
                "{pad:#x}"
            );
        }
        // Words after the pad are not read.
        let mut longer = subvolume(SUBVOL_LIVE, 0);
        longer.value.resize(64, 0xff);
        assert_eq!(state_kinds(SUBVOLUMES, &longer), Vec::<&str>::new());
    }

    #[test]
    fn below_the_required_version_only_a_word_near_a_state_is_judged() {
        // The guest probes of 2026-11-03 (#487): at 1.38 and below only a
        // word one or two bits from a state and a subvolume's word more than
        // six bits from one draw a finding.
        let older = Version(STATE_REQUIRED_FROM.0 - 1);
        let snapshot = |word: u32| {
            let mut value = vec![0; 64];
            value[SNAP_STATE..SNAP_STATE + 4].copy_from_slice(&word.to_le_bytes());
            key(KEY_SNAPSHOT, 1, value)
        };
        let subvolume = |word: u32| {
            let mut value = vec![0; 48];
            value[SUBVOL_STATE..SUBVOL_STATE + 4].copy_from_slice(&word.to_le_bytes());
            key(KEY_SUBVOLUME, 1, value)
        };
        for quiet in [snapshot(0), snapshot(1), key(KEY_SNAPSHOT, 1, vec![0; 56])] {
            assert_eq!(kinds_at(older, SNAPSHOTS, &quiet), Vec::<&str>::new());
        }
        for quiet in [subvolume(0), key(KEY_SUBVOLUME, 1, vec![0; 40])] {
            assert_eq!(kinds_at(older, SUBVOLUMES, &quiet), Vec::<&str>::new());
        }
        for bits in [0b111, 0b11_1111] {
            assert_eq!(
                kinds_at(older, SNAPSHOTS, &snapshot(SNAP_LIVE ^ bits)),
                Vec::<&str>::new()
            );
            assert_eq!(
                kinds_at(older, SUBVOLUMES, &subvolume(SUBVOL_LIVE ^ bits)),
                Vec::<&str>::new()
            );
        }
        for bits in [0b1, 0b11] {
            assert_eq!(
                kinds_at(older, SNAPSHOTS, &snapshot(SNAP_LIVE ^ bits)),
                ["snapshot_state_bitflip"]
            );
            assert_eq!(
                kinds_at(older, SUBVOLUMES, &subvolume(SUBVOL_LIVE ^ bits)),
                ["subvol_state_bitflip"]
            );
        }
        assert_eq!(
            kinds_at(older, SUBVOLUMES, &subvolume(1)),
            ["subvol_state_invalid"]
        );
    }

    #[test]
    fn a_snapshot_state_at_odds_with_the_rest_of_the_filesystem_is_named() {
        // The guest probes of 2026-11-03 (#487).
        let snapshot = |id: u64, state: u32, subvol: u32, children: [u32; 2]| {
            let mut v = vec![0; 64];
            v[SNAP_CHILDREN..SNAP_CHILDREN + 4].copy_from_slice(&children[0].to_le_bytes());
            v[SNAP_CHILDREN + 4..SNAP_CHILDREN + 8].copy_from_slice(&children[1].to_le_bytes());
            v[SNAP_SUBVOL..SNAP_SUBVOL + 4].copy_from_slice(&subvol.to_le_bytes());
            v[SNAP_STATE..SNAP_STATE + 4].copy_from_slice(&state.to_le_bytes());
            key(KEY_SNAPSHOT, id, v)
        };
        let subvolume = |id: u64, state: u32| {
            let mut v = vec![0; 48];
            v[SUBVOL_STATE..SUBVOL_STATE + 4].copy_from_slice(&state.to_le_bytes());
            key(KEY_SUBVOLUME, id, v)
        };
        let accounting = |snapshot: u32, keys: u64| {
            let mut k = key(KEY_ACCOUNTING, 0, keys.to_le_bytes().to_vec());
            k.pos.inode = ACCT_SNAPSHOT_BTREE << 56 | u64::from(snapshot.swap_bytes()) << 24;
            k
        };
        let kinds = |snapshots: Vec<Bkey>, subvolumes: Vec<Bkey>, accounted: Vec<Bkey>| {
            let mut btrees = BTreeMap::new();
            btrees.insert(SNAPSHOTS, snapshots);
            btrees.insert(SUBVOLUMES, subvolumes);
            btrees.insert(ACCOUNTING, accounted);
            let mut r = Report::default();
            snapshot_states(&btrees, &mut r);
            r.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        let live = || subvolume(1, SUBVOL_LIVE);
        assert_eq!(
            kinds(
                vec![snapshot(9, SNAP_LIVE, 1, [0; 2])],
                vec![live()],
                vec![accounting(9, 1)]
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            kinds(
                vec![snapshot(9, SNAP_WILL_DELETE, 1, [0; 2])],
                vec![live()],
                vec![]
            ),
            ["snapshot_deleted_but_subvol_live"]
        );
        assert_eq!(
            kinds(
                vec![snapshot(9, SNAP_WILL_DELETE, 1, [0; 2])],
                vec![subvolume(1, SUBVOL_STATES[2])],
                vec![]
            ),
            Vec::<&str>::new()
        );
        let interior = |left: u32| {
            vec![
                snapshot(9, SNAP_WILL_DELETE, 0, [7, 8]),
                snapshot(8, SNAP_LIVE, 0, [0; 2]),
                snapshot(7, left, 0, [0; 2]),
            ]
        };
        assert_eq!(
            kinds(interior(SNAP_LIVE), vec![], vec![]),
            ["snapshot_deleted_has_live_children"]
        );
        assert_eq!(
            kinds(interior(SNAP_DELETED), vec![], vec![]),
            Vec::<&str>::new()
        );
        for state in [SNAP_NO_KEYS, SNAP_DELETED] {
            let lone = || vec![snapshot(9, state, 0, [0; 2])];
            assert_eq!(
                kinds(lone(), vec![], vec![accounting(9, 3)]),
                ["snapshot_deleted_but_has_data"]
            );
            assert_eq!(
                kinds(lone(), vec![], vec![accounting(9, 0)]),
                Vec::<&str>::new()
            );
            assert_eq!(
                kinds(lone(), vec![], vec![accounting(8, 3)]),
                Vec::<&str>::new()
            );
        }
    }

    #[test]
    fn a_snapshot_or_size_the_reference_refuses_is_named() {
        // Nightly differential runs (#462): each of these is "nonzero
        // snapshot" or "nonzero size" to the reference.
        for (id, key_type) in [
            (BUCKET_GENS, KEY_BUCKET_GENS),
            (SUBVOLUME_CHILDREN, KEY_SET),
            (btree_id::REFLINK, key_type::REFLINK_V),
        ] {
            let mut k = key(key_type, 1, Vec::new());
            assert_eq!(field_kinds(id, &k), Vec::<&str>::new());
            k.pos.snapshot = 1;
            assert_eq!(field_kinds(id, &k), ["bkey_snapshot_nonzero"]);
        }
        for (id, key_type) in [
            (NEED_DISCARD, KEY_SET),
            (btree_id::ALLOC, key_type::ALLOC_V4),
        ] {
            let value = if key_type == key_type::ALLOC_V4 {
                vec![0; 48]
            } else {
                Vec::new()
            };
            let mut k = key(key_type, 1, value);
            assert_eq!(field_kinds(id, &k), Vec::<&str>::new());
            k.size = 1;
            assert_eq!(field_kinds(id, &k), ["bkey_size_nonzero"]);
        }
    }

    #[test]
    fn an_alloc_key_at_a_snapshot_is_named() {
        // Differential run of 2026-12-01 (kernel.img seed 31, #773): the
        // reference deleted the alloc_v4 key at 0:383:U32_MAX as "nonzero
        // snapshot" (`bkey_snapshot_nonzero`).
        let mut k = key(key_type::ALLOC_V4, 383, vec![0; 48]);
        assert_eq!(field_kinds(btree_id::ALLOC, &k), Vec::<&str>::new());
        k.pos.snapshot = u32::MAX;
        assert_eq!(field_kinds(btree_id::ALLOC, &k), ["bkey_snapshot_nonzero"]);
    }

    #[test]
    fn subvolume_snapshot_and_indirect_extent_positions_are_judged() {
        // Nightly differential runs (#463).
        let subvolume = |offset| key(KEY_SUBVOLUME, offset, vec![0; SUBVOL_MIN_BYTES]);
        assert_eq!(field_kinds(SUBVOLUMES, &subvolume(1)), Vec::<&str>::new());
        assert_eq!(
            field_kinds(SUBVOLUMES, &subvolume(u64::from(u32::MAX))),
            Vec::<&str>::new()
        );
        assert_eq!(
            field_kinds(SUBVOLUMES, &subvolume(u64::MAX)),
            ["subvol_pos_bad"]
        );
        let snapshot = |offset| key(KEY_SNAPSHOT, offset, vec![0; SNAP_MIN_BYTES]);
        assert_eq!(
            field_kinds(SNAPSHOTS, &snapshot(u64::from(u32::MAX))),
            Vec::<&str>::new()
        );
        assert_eq!(field_kinds(SNAPSHOTS, &snapshot(0)), ["snapshot_pos_bad"]);
        assert_eq!(
            field_kinds(SNAPSHOTS, &snapshot(u64::MAX)),
            ["snapshot_pos_bad"]
        );
        let mut v = key(key_type::REFLINK_V, 1, Vec::new());
        assert_eq!(field_kinds(btree_id::REFLINK, &v), Vec::<&str>::new());
        v.pos.inode = u64::MAX;
        assert_eq!(field_kinds(btree_id::REFLINK, &v), ["reflink_v_pos_bad"]);
    }

    #[test]
    fn btree_and_snapshot_accounting_keys_with_a_stray_offset_are_named() {
        // Nightly differential runs (#464).
        for inode in [ACCT_BTREE << 56, ACCT_SNAPSHOT_BTREE << 56] {
            let mut k = key(KEY_ACCOUNTING, 0, vec![0; 24]);
            k.pos.inode = inode;
            assert_eq!(field_kinds(ACCOUNTING, &k), Vec::<&str>::new());
            k.pos.offset = u64::MAX;
            assert_eq!(field_kinds(ACCOUNTING, &k), ["accounting_key_junk_at_end"]);
        }
    }

    #[test]
    fn a_reflink_pointers_pads_are_read_from_its_second_word() {
        // #567: front_pad at bytes 8..12, back_pad at 12..16.
        let mut value = 5504u64.to_le_bytes().to_vec();
        value.extend_from_slice(&3u32.to_le_bytes());
        value.extend_from_slice(&7u32.to_le_bytes());
        assert_eq!(crate::extent::reflink_p_pads(&value), (3, 7));
        assert_eq!(crate::extent::reflink_p_pads(&value[..12]), (3, 0));
        assert_eq!(crate::extent::reflink_p_pads(&value[..8]), (0, 0));
    }

    #[test]
    fn a_reflink_pointer_whose_index_is_below_its_front_pad_is_named() {
        // Differential run 41193184068 (#470): "idx < front_pad".
        let pointer = |idx: u64, front_pad: u32| {
            let mut value = idx.to_le_bytes().to_vec();
            value.extend_from_slice(&front_pad.to_le_bytes());
            value.extend_from_slice(&0u32.to_le_bytes());
            key(key_type::REFLINK_P, 1856, value)
        };
        for clean in [pointer(1792, 0), pointer(1792, 1792)] {
            assert_eq!(field_kinds(btree_id::EXTENTS, &clean), Vec::<&str>::new());
        }
        assert_eq!(
            field_kinds(btree_id::EXTENTS, &pointer(1792, 1793)),
            ["reflink_p_front_pad_bad"]
        );
    }

    #[test]
    fn a_snapshot_key_with_a_nonzero_inode_is_named() {
        // Reference run 39018152705 rejects the root snapshot at
        // U64_MAX:U32_MAX:0 as snapshot_pos_bad (#253).
        for inode in [0, 1, u64::MAX] {
            let mut k = key(KEY_SNAPSHOT, u64::from(u32::MAX), snapshot(1, [0; 3]));
            k.pos.inode = inode;
            let mut report = Report::default();
            check_key_fields(SNAPSHOTS, &k, &mut report);
            if inode == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "snapshot_pos_bad");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            let mut unrelated = Report::default();
            check_key_fields(SNAPSHOT_TREES, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    /// The logged_ops inode allocation cursor, at 1:1:0 (S8).
    const KEY_INODE_ALLOC_CURSOR: u8 = 35;
    const KEY_LOGGED_OP_TRUNCATE: u8 = 32;

    fn cursor(inode: u64, snapshot: u32) -> Bkey {
        let mut k = key(KEY_INODE_ALLOC_CURSOR, 1, vec![0; 16]);
        k.pos.inode = inode;
        k.pos.snapshot = snapshot;
        k
    }

    #[test]
    fn a_logged_op_truncate_value_needs_24_bytes() {
        let mut short = key(KEY_LOGGED_OP_TRUNCATE, 2, vec![0; 16]);
        short.pos.inode = 1;
        assert_eq!(field_kinds(LOGGED_OPS, &short), ["bkey_val_size_too_small"]);

        let mut exact = short;
        exact.value.resize(24, 0);
        assert_eq!(field_kinds(LOGGED_OPS, &exact), Vec::<&str>::new());
    }

    #[test]
    fn an_inode_alloc_cursor_at_a_snapshot_is_named() {
        // Nightly differential run 39756419740 (seed 1659898): the reference
        // refuses the cursor at 1:1:4294967294 as "nonzero snapshot" (#376).
        let mut clean = Report::default();
        check_key_fields(LOGGED_OPS, &cursor(1, 0), &mut clean);
        assert!(clean.clean(), "{clean:?}");

        let k = cursor(1, u32::MAX - 1);
        let mut report = Report::default();
        check_key_fields(LOGGED_OPS, &k, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "bkey_snapshot_nonzero");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));
    }

    #[test]
    fn an_inode_alloc_cursor_off_inode_1_is_named() {
        // The same run refuses the cursor moved to inode U64_MAX (seed
        // 1659851) and to inode 0 (seed 1659879) as "k.p.inode bad" (#376).
        for inode in [0, u64::MAX] {
            let k = cursor(inode, 0);
            let mut report = Report::default();
            check_key_fields(LOGGED_OPS, &k, &mut report);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, "inode_alloc_cursor_inode_bad");
            assert!(report.problems[0].detail.contains(&k.pos.to_string()));

            let mut unrelated = Report::default();
            check_key_fields(SNAPSHOT_TREES, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    /// A key at `device:bucket`, as the alloc and bucket_gens btrees file
    /// theirs.
    fn on_device(key_type: u8, device: u64, bucket: u64) -> Bkey {
        let mut k = key(key_type, bucket, vec![0; 8]);
        k.pos.inode = device;
        k
    }

    #[test]
    fn an_alloc_key_on_a_device_the_filesystem_lacks_is_named() {
        // Nightly differential run 38878947701, seed 1659438: an alloc key
        // moved from 0:28:0 to 1:28:0 on aged.img (and from 0:0:0 to 1:0:0
        // on kernel-written.img) stopped the reference in check_allocations
        // with "pointer to nonexistent device 1" (#163).
        let mut clean = Report::default();
        check_key_device(
            btree_id::ALLOC,
            &on_device(key_type::ALLOC_V4, 0, 28),
            0,
            &mut clean,
        );
        assert!(clean.clean(), "{clean:?}");

        let k = on_device(key_type::ALLOC_V4, 1, 28);
        let mut report = Report::default();
        check_key_device(btree_id::ALLOC, &k, 0, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "pointer_to_nonexistent_device");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));
    }

    #[test]
    fn a_backpointer_on_a_device_the_filesystem_lacks_is_named() {
        // Nightly differential run 39756419740, re-run as 39764355709,
        // kernel-rootsnap seed 1659851: the backpointer at 0:390070272:0
        // moved to inode U64_MAX (a backpointer's inode is its device) was
        // reported by the reference as "backpointer for missing device"
        // (#383).
        let mut clean = Report::default();
        let here = on_device(KEY_BACKPOINTER, 0, 390070272);
        check_key_device(BACKPOINTERS, &here, 0, &mut clean);
        assert!(clean.clean(), "{clean:?}");

        let k = on_device(KEY_BACKPOINTER, u64::MAX, 390070272);
        let mut report = Report::default();
        check_key_device(BACKPOINTERS, &k, 0, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "backpointer_for_missing_device");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));
    }

    #[test]
    fn a_bucket_gens_key_on_a_device_the_filesystem_lacks_is_named() {
        // The same run, seed 1659387: a bucket_gens key moved from 0:0:0 to
        // 1:0:0 on kernel.img stopped the reference in alloc_read with
        // "pointer to nonexistent device 1".
        let k = on_device(KEY_BUCKET_GENS, 1, 0);
        let mut report = Report::default();
        check_key_device(BUCKET_GENS, &k, 0, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "pointer_to_nonexistent_device");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));

        // The filesystem's one device need not be device 0.
        let mut own = Report::default();
        check_key_device(BUCKET_GENS, &k, 1, &mut own);
        assert!(own.clean(), "{own:?}");
    }

    #[test]
    fn only_live_keys_of_the_device_keyed_btrees_are_judged_for_their_device() {
        // A deleted key or a whiteout holds no bucket.
        for kt in [key_type::DELETED, key_type::WHITEOUT] {
            let mut report = Report::default();
            check_key_device(btree_id::ALLOC, &on_device(kt, 1, 28), 0, &mut report);
            assert!(report.clean(), "type {kt}: {report:?}");
        }
        // No run has moved a key of another btree to another device, so no
        // other btree is judged (docs/clean-room.md). Backpointers are,
        // since #383.
        for id in [btree_id::INODES, LRU, FREESPACE, NEED_DISCARD] {
            let mut report = Report::default();
            check_key_device(id, &on_device(KEY_SET, 1, 28), 0, &mut report);
            assert!(report.clean(), "btree {id}: {report:?}");
        }
    }

    #[test]
    fn a_snapshot_tree_key_with_a_nonzero_inode_is_named() {
        // Reference run 39018152705 rejects tree 1 at 1:1:0 as
        // snapshot_tree_pos_bad (#254); offset 0 was already refused.
        for inode in [0, 1, u64::MAX] {
            for offset in [0, 1] {
                let mut k = key(KEY_SNAPSHOT_TREE, offset, tree(1, u32::MAX));
                k.pos.inode = inode;
                let mut report = Report::default();
                check_key_fields(SNAPSHOT_TREES, &k, &mut report);
                if inode == 0 && offset != 0 {
                    assert!(report.clean(), "{report:?}");
                } else {
                    assert_eq!(report.problems.len(), 1, "{report:?}");
                    assert_eq!(report.problems[0].kind, "snapshot_tree_pos_bad");
                    assert!(report.problems[0].detail.contains(&k.pos.to_string()));
                }

                let mut unrelated = Report::default();
                check_key_fields(SNAPSHOTS, &k, &mut unrelated);
                assert!(unrelated.clean(), "{unrelated:?}");
                k.key_type = KEY_SUBVOLUME;
                check_key_fields(SNAPSHOT_TREES, &k, &mut unrelated);
                assert!(unrelated.clean(), "{unrelated:?}");
            }
        }
    }

    #[test]
    fn a_snapshot_tree_key_with_an_offset_past_u32_max_is_named() {
        // Nightly run 38878947701, kernel seed 1659362 (#219): the reference
        // rejects a snapshot tree at 0:U64_MAX:0 as snapshot_tree_pos_bad.
        let past = u64::from(u32::MAX) + 1;
        for offset in [1, u64::from(u32::MAX), past, u64::MAX] {
            let k = key(KEY_SNAPSHOT_TREE, offset, tree(1, u32::MAX));
            let mut report = Report::default();
            check_key_fields(SNAPSHOT_TREES, &k, &mut report);
            if offset <= u64::from(u32::MAX) {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "snapshot_tree_pos_bad");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            let mut unrelated = Report::default();
            check_key_fields(SNAPSHOTS, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_reconcile_work_key_with_a_nonzero_size_is_named() {
        // Differential run 41822822138, kernel seed 1659486 (#589): size 1 on
        // this key is refused by the reference as bkey_size_nonzero.
        for size in [0, 1, u32::MAX] {
            let mut k = key(KEY_SET, 256, Vec::new());
            k.pos.inode = 2305843009213693960;
            k.pos.snapshot = u32::MAX;
            k.size = size;
            let mut report = Report::default();
            check_key_fields(RECONCILE_WORK, &k, &mut report);
            if size == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_size_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
                assert!(report.problems[0].detail.contains(&format!("size {size}")));
            }
        }
    }

    #[test]
    fn a_compression_counter_is_what_its_extents_add_up_to() {
        // #616: lz4.img's incompressible counter one extent of 64 sectors
        // over what its extents hold is an accounting mismatch.
        let crc = |c: u64, u: u64, ty: u64| 0b10 | (c - 1) << 2 | (u - 1) << 9 | 5 << 24 | ty << 28;
        let ptr = |sector: u64| 1 | sector << 4;
        let extent = |words: &[u64]| {
            let mut k = key(
                key_type::EXTENT,
                64,
                words.iter().flat_map(|w| w.to_le_bytes()).collect(),
            );
            k.pos.inode = 4096;
            k.size = 64;
            k
        };
        let counter = |ty: u64, v: [u64; 3]| {
            let mut k = key(
                KEY_ACCOUNTING,
                0,
                v.iter().flat_map(|w| w.to_le_bytes()).collect(),
            );
            k.pos.inode = ACCT_COMPRESSION << 56 | ty << 48;
            k
        };
        let report = |extents: Vec<Bkey>, accounting: Vec<Bkey>| {
            let mut r = Report::default();
            let trees = BTreeMap::from([(btree_id::EXTENTS, extents), (ACCOUNTING, accounting)]);
            check_compression_accounting(&trees, &mut r);
            r
        };
        let raw = || extent(&[crc(64, 64, 5), ptr(1024)]);
        let lz4 = || extent(&[crc(16, 64, 3), ptr(2048)]);
        let plain = || extent(&[ptr(4096)]);
        let both = || vec![counter(5, [1, 64, 64]), counter(3, [1, 64, 16])];
        assert!(report(vec![raw(), lz4(), plain()], both()).clean());

        let over = report(
            vec![raw(), lz4()],
            vec![counter(5, [2, 128, 128]), counter(3, [1, 64, 16])],
        );
        assert_eq!(over.problems.len(), 1, "{over:?}");
        assert_eq!(over.problems[0].kind, "accounting_mismatch");
        assert!(over.problems[0]
            .detail
            .contains("compression incompressible"));
        for (i, wrong) in [[1, 64, 17], [1, 63, 16], [0, 64, 16]]
            .into_iter()
            .enumerate()
        {
            let r = report(
                vec![raw(), lz4()],
                vec![counter(5, [1, 64, 64]), counter(3, wrong)],
            );
            assert_eq!(r.problems.len(), 1, "{i}: {r:?}");
            assert!(r.problems[0].detail.contains("compression lz4"), "{r:?}");
        }
        // Extents of a type with no key, and a key with no extents.
        assert_eq!(
            report(vec![raw(), lz4()], vec![counter(5, [1, 64, 64])])
                .problems
                .len(),
            1
        );
        assert_eq!(
            report(vec![plain()], vec![counter(4, [1, 8, 8])])
                .problems
                .len(),
            1
        );
        // Two pointers: not measured, not judged.
        let two = extent(&[crc(64, 64, 5), ptr(1024), ptr(8192)]);
        assert!(report(vec![two], vec![]).clean());
    }

    #[test]
    fn an_xattr_key_with_a_nonzero_size_is_named() {
        // Run 39018152705, aged seed 1659486 (#258): size 1 on this
        // xattr is refused by the reference as bkey_size_nonzero.
        for size in [0, 1, u32::MAX] {
            let mut k = key(key_type::XATTR, 2679498547732338290, vec![0; 8]);
            k.pos.inode = 2147487679;
            k.pos.snapshot = u32::MAX;
            k.size = size;
            let mut report = Report::default();
            check_key_fields(btree_id::XATTRS, &k, &mut report);
            if size == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_size_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
                assert!(report.problems[0].detail.contains(&format!("size {size}")));
            }

            let mut unrelated = Report::default();
            check_key_fields(btree_id::EXTENTS, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
            k.key_type = key_type::EXTENT;
            check_key_fields(btree_id::XATTRS, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_snapshot_key_with_a_nonzero_size_is_named() {
        // Nightly run 38878947701 (#219): the root snapshot at
        // 0:4294967295:0 given size 1 (aged seed 1659430) and size
        // 4294967295 (kernel seed 1659425) is refused as "size != 0".
        for size in [0, 1, u32::MAX] {
            let mut k = key(KEY_SNAPSHOT, u64::from(u32::MAX), snapshot(1, [0; 3]));
            k.size = size;
            let mut report = Report::default();
            check_key_fields(SNAPSHOTS, &k, &mut report);
            if size == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_size_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
                assert!(report.problems[0].detail.contains(&format!("size {size}")));
            }

            let mut unrelated = Report::default();
            check_key_fields(btree_id::EXTENTS, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_subvolume_children_key_with_a_nonzero_size_is_named() {
        // The same run, kernel-rootsnap seeds 1659417 and 1659425: the set
        // key at 1:2:0 given size 1 and 4294967295 is refused as
        // "size != 0".
        const SUBVOLUME_CHILDREN: u8 = 19;
        for size in [0, 1, u32::MAX] {
            let mut k = key(KEY_SET, 2, vec![]);
            k.pos.inode = 1;
            k.size = size;
            let mut report = Report::default();
            check_key_fields(SUBVOLUME_CHILDREN, &k, &mut report);
            if size == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_size_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            // A freespace run's size is its length in buckets.
            let mut unrelated = Report::default();
            check_key_fields(FREESPACE, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn an_inode_count_that_disagrees_with_the_inodes_is_named() {
        // Run 41633956585 (#564): the key at POS_MIN moved away, and the
        // reference wanted the inodes it found.
        let inodes = vec![
            key(key_type::INODE_V3, 4096, vec![0; 8]),
            key(key_type::INODE_V3, 4097, vec![0; 8]),
            // Not an inode: an inode_generation.
            key(9, 4098, vec![0; 8]),
        ];
        let counter = |count: u64| key(KEY_ACCOUNTING, 0, count.to_le_bytes().to_vec());
        let report = |accounting: Vec<Bkey>| {
            let mut report = Report::default();
            let trees =
                BTreeMap::from([(btree_id::INODES, inodes.clone()), (ACCOUNTING, accounting)]);
            check_inode_count(&trees, &mut report);
            report
        };

        let clean = report(vec![counter(2)]);
        assert!(clean.clean(), "{clean:?}");
        let mut moved = counter(2);
        moved.pos.offset = 1;
        for accounting in [vec![counter(1)], vec![counter(3)], vec![moved], vec![]] {
            let report = report(accounting);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, "accounting_mismatch");
            assert!(report.problems[0].detail.contains("holds 2 inodes"));
        }
    }

    #[test]
    fn the_measured_accounting_and_reconcile_phys_fields_are_named() {
        let found = |id: u8, k: &Bkey| {
            let mut report = Report::default();
            check_key_fields(id, k, &mut report);
            report.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        // #568: a size on a reconcile_work_phys set key.
        let mut phys = key(KEY_SET, 1_560_281_088, vec![]);
        assert!(found(RECONCILE_WORK_PHYS, &phys).is_empty());
        phys.size = 1;
        assert_eq!(found(RECONCILE_WORK_PHYS, &phys), ["bkey_size_nonzero"]);

        // #569: a snapshot on a snapshot or compression accounting key.
        for kind in [ACCT_SNAPSHOT_BTREE, ACCT_COMPRESSION] {
            let mut k = key(KEY_ACCOUNTING, 0, vec![0; 24]);
            k.pos.inode = kind << 56;
            assert!(found(ACCOUNTING, &k).is_empty(), "kind {kind}");
            k.pos.snapshot = 1;
            assert_eq!(
                found(ACCOUNTING, &k),
                ["accounting_key_junk_at_end"],
                "kind {kind}"
            );
        }

        // #623: a set key in accounting with a value, and one without.
        let valued = key(KEY_SET, 0, vec![0; 24]);
        assert_eq!(found(ACCOUNTING, &valued), ["bkey_val_size_nonzero"]);
        assert!(found(ACCOUNTING, &key(KEY_SET, 0, vec![])).is_empty());
    }

    #[test]
    fn a_reconcile_scan_cookie_at_a_snapshot_is_named() {
        // Run 45422331618, kernel seed 1662514: the cookie at
        // 0:2305843009213693961:0 moved to snapshot 1 is refused as
        // "nonzero snapshot".
        for snap in [0, 1, u32::MAX] {
            let mut k = key(KEY_COOKIE, 2_305_843_009_213_693_961, vec![0; 8]);
            k.pos.snapshot = snap;
            let mut report = Report::default();
            check_key_fields(RECONCILE_SCAN, &k, &mut report);
            if snap == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_snapshot_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            let mut unrelated = Report::default();
            check_key_fields(RECONCILE_WORK, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_reconcile_scan_cookie_with_a_nonzero_size_is_named() {
        // Run 46765366924, kernel seed 1663098 (#774): the cookie at
        // 0:2305843009213693968:0 given size 1 is refused by the reference
        // as bkey_size_nonzero ("size != 0").
        for size in [0, 1, u32::MAX] {
            let mut k = key(KEY_COOKIE, 2_305_843_009_213_693_968, vec![0; 8]);
            k.size = size;
            let mut report = Report::default();
            check_key_fields(RECONCILE_SCAN, &k, &mut report);
            if size == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_size_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
                assert!(report.problems[0].detail.contains(&format!("size {size}")));
            }

            // A freespace run's size is its length in buckets.
            let mut unrelated = Report::default();
            check_key_fields(FREESPACE, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_snapshot_tree_key_at_a_snapshot_is_named() {
        // The same run, kernel seed 1659439: tree 2 moved to
        // 0:2:4294967294 is refused as "nonzero snapshot".
        for snap in [0, u32::MAX - 1, u32::MAX] {
            let mut k = key(KEY_SNAPSHOT_TREE, 2, tree(2, u32::MAX - 1));
            k.pos.snapshot = snap;
            let mut report = Report::default();
            check_key_fields(SNAPSHOT_TREES, &k, &mut report);
            if snap == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "bkey_snapshot_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            let mut unrelated = Report::default();
            check_key_fields(btree_id::INODES, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    #[test]
    fn a_set_key_with_a_value_in_dirents_is_named() {
        // Run 46765366924, kernel-rootsnap seed 1663113: a dirent changed
        // into a `set` key, its 16-byte value kept, is deleted by the
        // reference as "incorrect value size (16 != 0)" (#775).
        let found = |id: u8, k: &Bkey| {
            let mut report = Report::default();
            check_key_fields(id, k, &mut report);
            report.problems
        };
        let at = 3_547_634_960_574_669_611;
        let empty = key(KEY_SET, at, Vec::new());
        assert!(found(btree_id::DIRENTS, &empty).is_empty());
        for len in [8, 16] {
            let valued = key(KEY_SET, at, vec![0; len]);
            let problems = found(btree_id::DIRENTS, &valued);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert_eq!(problems[0].kind, "bkey_val_size_nonzero");
            assert!(problems[0].detail.contains(&valued.pos.to_string()));
            assert!(problems[0].detail.contains(&format!("{len}-byte")));
        }
    }

    #[test]
    fn a_logged_operation_in_subvolume_children_is_named() {
        // Nightly-seed run 39018152705 (kernel-rootsnap seed 1659445) and
        // nightly run 38878947701 (seed 1659394) changed the set key at
        // 1:2:0 to logged_op_truncate and to logged_op_finsert; the
        // reference deleted each as "invalid key type for btree
        // subvolume_children" (#266).
        const SUBVOLUME_CHILDREN: u8 = 19;
        const KEY_LOGGED_OP_TRUNCATE: u8 = 32;
        const KEY_LOGGED_OP_FINSERT: u8 = 33;
        let mut k = key(KEY_SET, 2, vec![]);
        k.pos.inode = 1;
        let mut clean = Report::default();
        check_key_fields(SUBVOLUME_CHILDREN, &k, &mut clean);
        assert!(clean.clean(), "{clean:?}");

        for kt in [KEY_LOGGED_OP_TRUNCATE, KEY_LOGGED_OP_FINSERT] {
            k.key_type = kt;
            if kt == KEY_LOGGED_OP_TRUNCATE {
                k.value.resize(24, 0);
            }
            let mut report = Report::default();
            check_key_fields(SUBVOLUME_CHILDREN, &k, &mut report);
            assert_eq!(report.problems.len(), 1, "type {kt}: {report:?}");
            assert_eq!(report.problems[0].kind, "bkey_invalid_type_for_btree");
            assert!(report.problems[0].detail.contains(&k.pos.to_string()));

            // logged_ops is where a logged operation belongs.
            let mut unrelated = Report::default();
            check_key_fields(LOGGED_OPS, &k, &mut unrelated);
            assert!(unrelated.clean(), "type {kt}: {unrelated:?}");
        }
    }

    #[test]
    fn an_inode_in_backpointers_is_named() {
        // Nightly-seed run 39018152705, kernel-rootsnap seed 1659466: the
        // backpointer at 0:381681664:0 changed to inode_v3, keeping its
        // 32-byte value, was deleted by the reference as "invalid key type
        // for btree backpointers (inode_v3)" (#268).
        let mut k = key(KEY_BACKPOINTER, 381681664, vec![0; 32]);
        let mut clean = Report::default();
        check_key_fields(BACKPOINTERS, &k, &mut clean);
        assert!(clean.clean(), "{clean:?}");

        k.key_type = key_type::INODE_V3;
        let mut report = Report::default();
        check_key_fields(BACKPOINTERS, &k, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "bkey_invalid_type_for_btree");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));

        // The inodes btree is where an inode belongs.
        let mut unrelated = Report::default();
        check_key_fields(btree_id::INODES, &k, &mut unrelated);
        assert!(unrelated.clean(), "{unrelated:?}");
    }

    /// Nightly differential run 45837218401, default.img and block4k.img
    /// seed 1662678: a second backpointer one offset past an extent's own, in
    /// the same sector. The reference wants it at the extent's position.
    #[test]
    fn a_backpointer_moved_within_its_extents_sector_is_reported() {
        let mut value = vec![btree_id::EXTENTS, 0, DATA_USER, 0, 0, 0, 0, 0];
        value.extend_from_slice(&8u32.to_le_bytes());
        value.extend_from_slice(&u32::MAX.to_le_bytes());
        value.extend_from_slice(&8u64.to_le_bytes());
        value.extend_from_slice(&2147483766u64.to_le_bytes());
        let at = 1000u64 << 16;
        let own = key(KEY_BACKPOINTER, at, value.clone());
        let moved = key(KEY_BACKPOINTER, at + 1, value);
        let bps = BTreeMap::from([(at, &own), (at + 1, &moved)]);
        let run = |claim: Claim, dirty: u32| {
            let claims = BTreeMap::from([((2147483766u64, 8u64), vec![claim])]);
            let alloc = BTreeMap::from([(
                15u64,
                BucketAlloc {
                    gen: 0,
                    data_type: DATA_USER,
                    dirty,
                },
            )]);
            let mut r = Report::default();
            moved_backpointers(&bps, &claims, &alloc, 64, &mut r);
            r.problems
        };
        let problems = run((1000, Some(0)), 8);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, "backpointer_to_missing_ptr");
        assert!(problems[0].detail.contains(&moved.pos.to_string()));
        // A bucket whose totals balance is passed, as the reference does.
        assert!(run((1000, Some(0)), 16).is_empty());
        // An offset with no observed rule is not judged.
        assert!(run((1000, None), 8).is_empty());
        // A pointer at another sector is `unclaimed_backpointers`' finding.
        assert!(run((2000, Some(0)), 8).is_empty());
    }

    /// Nightly differential run 45837218401, kernel-rootsnap.img seed
    /// 1662718: "accounting mismatch for btree btree=dirents: got 320 1 1
    /// should be 320 5 1".
    #[test]
    fn every_btree_accounting_key_is_held_to_its_nodes() {
        let counter = |sectors: u64, nodes: u64, interior: u64| {
            let mut v = sectors.to_le_bytes().to_vec();
            v.extend(nodes.to_le_bytes());
            v.extend(interior.to_le_bytes());
            let mut k = key(KEY_ACCOUNTING, 0, v);
            k.pos.inode = (ACCT_BTREE << 56) | (u64::from(btree_id::DIRENTS) << 48);
            k
        };
        let run = |acct: Bkey| {
            let trees = BTreeMap::from([(btree_id::DIRENTS, Vec::new()), (ACCOUNTING, vec![acct])]);
            let mut r = Report::default();
            check_btree_counters(&trees, 64, |_| Ok(Some((5, 1))), &mut r);
            r.problems
        };
        assert!(run(counter(320, 5, 1)).is_empty());
        let problems = run(counter(320, 1, 1));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, "accounting_mismatch");
        assert!(problems[0].detail.contains("btree dirents"), "{problems:?}");
    }

    /// Nightly differential run 45837218401, kernel-rootsnap.img seed
    /// 1662646: "accounting mismatch for snapshot id=4294967293
    /// btree=extents: got 2 112 4654105073906763887 should be 2 112 0", over
    /// two inline_data keys.
    #[test]
    fn a_per_snapshot_data_sector_counter_out_of_step_with_its_keys_is_named() {
        const SNAPSHOT: u32 = u32::MAX - 2;
        let extent = |key_type: u8, offset: u64, len: usize| {
            let mut k = key(key_type, offset, vec![0; len]);
            k.pos.snapshot = SNAPSHOT;
            k
        };
        let judge = |btree: u8, keys: Vec<Bkey>, bytes: u64, sectors: u64| {
            let mut v = (keys.len() as u64).to_le_bytes().to_vec();
            v.extend(bytes.to_le_bytes());
            v.extend(sectors.to_le_bytes());
            let mut k = key(KEY_ACCOUNTING, 0, v);
            k.pos.inode = (ACCT_SNAPSHOT_BTREE << 56)
                | (u64::from(SNAPSHOT.swap_bytes()) << 24)
                | (u64::from(btree) << 16);
            let trees = BTreeMap::from([(btree, keys), (ACCOUNTING, vec![k])]);
            let mut r = Report::default();
            check_snapshot_accounting(&trees, &mut r);
            r.problems
        };
        let inline = vec![
            extent(key_type::INLINE_DATA, 8, 24),
            extent(key_type::INLINE_DATA, 16, 8),
        ];
        assert!(judge(btree_id::EXTENTS, inline.clone(), 112, 0).is_empty());
        let problems = judge(btree_id::EXTENTS, inline, 112, 4654105073906763887);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, "accounting_mismatch");
        let dirents = vec![extent(key_type::DIRENT, 1, 16)];
        assert!(judge(btree_id::DIRENTS, dirents.clone(), 56, 0).is_empty());
        assert_eq!(judge(btree_id::DIRENTS, dirents, 56, 1).len(), 1);
        // A key type whose data sectors nothing measured leaves them unjudged.
        let reserved = vec![extent(key_type::RESERVATION, 8, 8)];
        assert!(judge(btree_id::EXTENTS, reserved, 48, 8).is_empty());
    }

    #[test]
    fn a_btree_accounting_key_out_of_step_with_its_nodes_is_named() {
        // Nightly differential run 39756419740, re-run as 39764355709: the
        // reference reported "accounting mismatch for btree btree=logged_ops:
        // got 281474976710720 1 0 should be 64 1 0" for lz4 seed 1659910 and
        // kernel seed 1659915 (#381), a btree of one 64-sector leaf node.
        let mut clean = Report::default();
        check_btree_accounting(LOGGED_OPS, 64, (1, 0), Some([64, 1, 0]), &mut clean);
        assert!(clean.clean(), "{clean:?}");

        let mut report = Report::default();
        let got = Some([281474976710720, 1, 0]);
        check_btree_accounting(LOGGED_OPS, 64, (1, 0), got, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "accounting_mismatch");
        assert!(
            report.problems[0].detail.contains("logged_ops"),
            "{report:?}"
        );

        // Four nodes, one of them interior, are 256 sectors: the reference's
        // "btree btree=inodes ... should be 256 4 1" after a root split.
        let mut split = Report::default();
        check_btree_accounting(btree_id::INODES, 64, (4, 1), Some([256, 4, 1]), &mut split);
        assert!(split.clean(), "{split:?}");

        // A btree with nodes and no accounting key is out of step too.
        let mut missing = Report::default();
        check_btree_accounting(LOGGED_OPS, 64, (1, 0), None, &mut missing);
        assert_eq!(missing.problems.len(), 1, "{missing:?}");
        assert_eq!(missing.problems[0].kind, "accounting_mismatch");
    }

    #[test]
    fn a_per_snapshot_btree_counter_out_of_step_with_its_keys_is_named() {
        // Two dirents in snapshot 4294967294, one of 16 value bytes and one
        // of 24, one in another snapshot the counter does not cover, and a
        // whiteout it does not count. The snapshot id's bytes are
        // little-endian in the position.
        const SNAPSHOT: u32 = u32::MAX - 1;
        let dirent = |snapshot: u32, len: usize| {
            let mut k = key(key_type::DIRENT, 0, vec![0; len]);
            k.pos.snapshot = snapshot;
            k
        };
        let mut whiteout = key(key_type::WHITEOUT, 1, Vec::new());
        whiteout.pos.snapshot = SNAPSHOT;
        let dirents = vec![
            dirent(SNAPSHOT, 16),
            dirent(SNAPSHOT, 24),
            dirent(u32::MAX, 8),
            whiteout,
        ];
        let at = (ACCT_SNAPSHOT_BTREE << 56)
            | (u64::from(SNAPSHOT.swap_bytes()) << 24)
            | (u64::from(btree_id::DIRENTS) << 16);
        let counter = |keys: u64, bytes: u64| {
            let mut v = keys.to_le_bytes().to_vec();
            v.extend(bytes.to_le_bytes());
            v.extend(0u64.to_le_bytes());
            let mut k = key(KEY_ACCOUNTING, 0, v);
            k.pos = Bpos {
                inode: at,
                offset: 0,
                snapshot: 0,
            };
            k
        };
        let trees = |acct: Bkey| {
            BTreeMap::from([
                (btree_id::DIRENTS, dirents.clone()),
                (ACCOUNTING, vec![acct]),
            ])
        };

        let mut clean = Report::default();
        check_snapshot_accounting(&trees(counter(2, 40 * 2 + 16 + 24)), &mut clean);
        assert!(clean.clean(), "{clean:?}");

        for (keys, bytes) in [(3, 120), (2, 121)] {
            let mut report = Report::default();
            check_snapshot_accounting(&trees(counter(keys, bytes)), &mut report);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, "accounting_mismatch");
            assert!(report.problems[0].detail.contains("dirents"), "{report:?}");
        }
    }

    /// A per-snapshot counter's btree is 32 bits, little-endian in the
    /// position after the snapshot id. Nightly differential run 42217255346
    /// copied kernel-rootsnap.img's extents counter of snapshot 4294967293
    /// one inode up; the reference read the copy as "btree=(unknown btree
    /// 65536)" and wanted 0 0 0 for its 2 keys and 112 bytes.
    #[test]
    fn a_per_snapshot_counter_of_a_btree_with_no_id_is_named() {
        const SNAPSHOT: u32 = u32::MAX - 2;
        let mut extent = key(key_type::EXTENT, 0, vec![0; 16]);
        extent.pos.snapshot = SNAPSHOT;
        let mut second = extent.clone();
        second.pos.offset += 8;
        let at = (ACCT_SNAPSHOT_BTREE << 56) | (u64::from(SNAPSHOT.swap_bytes()) << 24);
        let counter = |inode: u64| {
            let mut v = 2u64.to_le_bytes().to_vec();
            v.extend(112u64.to_le_bytes());
            v.extend(0u64.to_le_bytes());
            let mut k = key(KEY_ACCOUNTING, 0, v);
            k.pos = Bpos {
                inode,
                offset: 0,
                snapshot: 0,
            };
            k
        };
        let trees = |acct: Vec<Bkey>| {
            BTreeMap::from([
                (btree_id::EXTENTS, vec![extent.clone(), second.clone()]),
                (ACCOUNTING, acct),
            ])
        };

        let mut clean = Report::default();
        check_snapshot_accounting(&trees(vec![counter(at)]), &mut clean);
        assert!(clean.clean(), "{clean:?}");

        let mut report = Report::default();
        check_snapshot_accounting(&trees(vec![counter(at), counter(at + 1)]), &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "accounting_mismatch");
        assert!(
            report.problems[0].detail.contains("unknown btree 65536"),
            "{report:?}"
        );
    }

    #[test]
    fn a_reconcile_key_with_no_work_behind_it_is_reported() {
        // The bgcompress image's reconcile word, and a ptr to sector 10889
        // after a crc32 entry at offset 3.
        const RECONCILE: u64 = 0x0000_0010_9010_0080;
        let crc = 0b10 | (3 << 16);
        let ptr = 1 | (10889 << 4);
        let value = [RECONCILE, crc, ptr]
            .iter()
            .flat_map(|w: &u64| w.to_le_bytes())
            .collect();
        let mut extent = key(key_type::EXTENT, 8, value);
        extent.pos.inode = 4096;
        let mut work = key(KEY_SET, 8, Vec::new());
        work.pos.inode = 4096;
        let phys = key(KEY_SET, 10889 << 16 | 3, Vec::new());
        let trees = |work: Bkey, phys: Bkey| {
            BTreeMap::from([
                (btree_id::EXTENTS, vec![extent.clone()]),
                (RECONCILE_WORK, vec![work]),
                (RECONCILE_WORK_PHYS, vec![phys]),
            ])
        };

        let mut clean = Report::default();
        check_reconcile_work(&trees(work.clone(), phys.clone()), &mut clean);
        assert!(clean.clean(), "{clean:?}");

        let mut stray_work = work.clone();
        stray_work.pos.inode += 1;
        let mut stray_phys = phys.clone();
        stray_phys.pos.offset += 1;
        for (w, p, kind) in [
            (stray_work, phys, "reconcile_work_incorrectly_set"),
            (work, stray_phys, "reconcile_work_phys_incorrectly_set"),
        ] {
            let mut report = Report::default();
            check_reconcile_work(&trees(w, p), &mut report);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, kind);
        }
    }

    #[test]
    fn a_snapshot_in_backpointers_is_named() {
        // Nightly differential run 39756419740, re-run on the top of stack
        // #365 as run 39764355709, kernel-rootsnap seed 1659883: the
        // backpointer at 0:390070272:0 changed to snapshot, keeping its
        // 32-byte value, was refused by the reference as "invalid bkey in
        // btree_node btree=backpointers level=0: u64s 9 type snapshot" (#378).
        let mut k = key(KEY_BACKPOINTER, 390070272, vec![0; 32]);
        let mut clean = Report::default();
        check_key_fields(BACKPOINTERS, &k, &mut clean);
        assert!(clean.clean(), "{clean:?}");

        k.key_type = KEY_SNAPSHOT;
        let mut report = Report::default();
        check_key_fields(BACKPOINTERS, &k, &mut report);
        assert_eq!(report.problems.len(), 1, "{report:?}");
        assert_eq!(report.problems[0].kind, "bkey_invalid_type_for_btree");
        assert!(report.problems[0].detail.contains(&k.pos.to_string()));

        // The snapshots btree is where a snapshot belongs.
        let mut unrelated = Report::default();
        check_key_fields(SNAPSHOTS, &k, &mut unrelated);
        assert!(
            !unrelated
                .problems
                .iter()
                .any(|p| p.kind == "bkey_invalid_type_for_btree"),
            "{unrelated:?}"
        );
    }

    #[test]
    fn an_alloc_v4_value_size_the_reference_refuses_is_named() {
        for (start, backpointers, bytes, rejected) in [
            (8u32, 0u32, 64, false),
            (9, 0, 64, true),
            (9, 0, 72, false),
            (8, 1, 88, true),
            (8, 1, 96, false),
            (0, 0, 48, false),
            (0, 1, 48, true),
            (3, 1, 64, false),
            (63, 63, 64, true),
            (8, 0, 40, true),
        ] {
            let mut value = vec![0; bytes];
            value[8..12].copy_from_slice(&((start << 2) | (backpointers << 8)).to_le_bytes());
            let alloc = key(key_type::ALLOC_V4, 93, value);
            let mut report = Report::default();
            check_key_fields(btree_id::ALLOC, &alloc, &mut report);
            assert_eq!(
                report
                    .problems
                    .iter()
                    .any(|problem| problem.kind == "alloc_v4_val_size_bad"),
                rejected,
                "start {start}, backpointers {backpointers}, bytes {bytes}: {report:?}"
            );
        }
    }

    /// Each verdict is the reference's own (#920): a size that does not fit is
    /// its only finding, and any count that fits is reported.
    #[test]
    fn inline_backpointers_in_an_alloc_key_are_named() {
        for (start, backpointers, bytes, expected) in [
            (8u32, 0u32, 64, None),
            (0, 0, 48, None),
            (8, 0, 72, None),
            (8, 1, 96, Some("alloc_v4_inline_backpointers")),
            (8, 1, 104, Some("alloc_v4_inline_backpointers")),
            (6, 1, 80, Some("alloc_v4_inline_backpointers")),
            (3, 1, 64, Some("alloc_v4_inline_backpointers")),
            (4, 1, 64, Some("alloc_v4_inline_backpointers")),
            (0, 1, 80, Some("alloc_v4_inline_backpointers")),
            (8, 2, 128, Some("alloc_v4_inline_backpointers")),
            (6, 5, 208, Some("alloc_v4_inline_backpointers")),
            (8, 1, 88, Some("alloc_v4_val_size_bad")),
            (8, 63, 64, Some("alloc_v4_val_size_bad")),
        ] {
            let mut value = vec![0; bytes];
            value[8..12].copy_from_slice(&((start << 2) | (backpointers << 8)).to_le_bytes());
            let alloc = key(key_type::ALLOC_V4, 93, value);
            let mut report = Report::default();
            check_key_fields(btree_id::ALLOC, &alloc, &mut report);
            let kinds: Vec<_> = report.problems.iter().map(|p| p.kind).collect();
            assert_eq!(
                kinds,
                expected.into_iter().collect::<Vec<_>>(),
                "start {start}, backpointers {backpointers}, bytes {bytes}"
            );
        }
    }

    #[test]
    fn a_stripe_refcount_off_a_stripe_bucket_is_named() {
        for (data_type, refcount, refused) in [
            (0u8, 1u32, true),
            (0, 0, false),
            (1, 1, true),
            (2, 1, true),
            (3, 1, true),
            (4, 1, true),
            (9, 1_356_005_818, true),
            (4, 0, false),
            (9, 0, false),
            (DATA_STRIPE, 1, false),
        ] {
            let mut value = vec![0; 64];
            value[8..12].copy_from_slice(&(8u32 << 2).to_le_bytes());
            value[ALLOC_DATA_TYPE] = data_type;
            value[ALLOC_STRIPE_REFCOUNT..ALLOC_STRIPE_REFCOUNT + 4]
                .copy_from_slice(&refcount.to_le_bytes());
            let alloc = key(key_type::ALLOC_V4, 90, value);
            let mut report = Report::default();
            check_key_fields(btree_id::ALLOC, &alloc, &mut report);
            assert_eq!(
                report
                    .problems
                    .iter()
                    .any(|p| p.kind == "alloc_key_data_type_bad"),
                refused,
                "data type {data_type}, refcount {refcount}: {report:?}"
            );
        }
    }

    #[test]
    fn a_key_version_past_the_recorded_maximum_is_named_outside_accounting() {
        for (id, version_hi, version_lo, recorded, refused) in [
            (btree_id::EXTENTS, 0u32, 1u64, Some(0u64), true),
            (btree_id::INODES, 0, 1 << 46, Some(0), true),
            (btree_id::ALLOC, 0, 0, Some(0), false),
            (btree_id::EXTENTS, 0, 541, Some(541), false),
            (btree_id::EXTENTS, 0, 542, Some(541), true),
            // #1014: the reference compares only the low 64 bits with the
            // recorded maximum, so a nonzero version_hi alone is accepted.
            (btree_id::EXTENTS, 1, 0, Some(0), false),
            (btree_id::EXTENTS, 0xffff_fffe, 0, Some(0), false),
            (btree_id::EXTENTS, 1, 1, Some(0), true),
            (btree_id::EXTENTS, 1, 542, Some(541), true),
            (ACCOUNTING, 0, 201_863_463_475, Some(0), false),
            (btree_id::EXTENTS, 0, 1, None, false),
        ] {
            let mut k = key(key_type::EXTENT, 93, Vec::new());
            k.version_hi = version_hi;
            k.version_lo = version_lo;
            let mut report = Report::default();
            check_key_version(id, &k, recorded, &mut report);
            assert_eq!(
                !report.clean(),
                refused,
                "btree {id}, version {version_hi}:{version_lo}, recorded {recorded:?}"
            );
        }
    }

    #[test]
    fn alloc_v4_size_flags_are_bounded_and_only_alloc_keys_are_judged() {
        for bytes in [0, 8, 16, 24, 32, 40, 2512, 2520, 2528] {
            let value = vec![0xff; bytes];
            let alloc = key(key_type::ALLOC_V4, 93, value);
            let mut report = Report::default();
            check_key_fields(btree_id::ALLOC, &alloc, &mut report);
            let kinds: Vec<_> = report.problems.iter().map(|p| p.kind).collect();
            let expected = if bytes >= 2520 {
                "alloc_v4_inline_backpointers"
            } else {
                "alloc_v4_val_size_bad"
            };
            assert_eq!(kinds, [expected], "{bytes}: {report:?}");
        }
        let mut value = vec![0; 64];
        value[8..12].copy_from_slice(&(0xffff_c003u32 | (8 << 2)).to_le_bytes());
        let alloc = key(key_type::ALLOC_V4, 93, value);
        let mut report = Report::default();
        check_key_fields(btree_id::ALLOC, &alloc, &mut report);
        assert!(report.clean(), "unrelated flags: {report:?}");
        for (btree, key_type) in [
            (btree_id::EXTENTS, key_type::ALLOC_V4),
            (btree_id::ALLOC, key_type::DELETED),
            (btree_id::ALLOC, key_type::WHITEOUT),
        ] {
            let alloc = key(key_type, 93, Vec::new());
            let mut report = Report::default();
            check_key_fields(btree, &alloc, &mut report);
            assert!(report.clean(), "{btree} {key_type}: {report:?}");
        }
    }

    #[test]
    fn an_inode_hash_type_or_fields_start_the_reference_refuses_is_named() {
        // The guest probe of 2026-10-28 (#219) on default.img's
        // /many/file-0200.txt: a 112-byte value whose third word is
        // 0x81a4315300000 (hash type 3, bits 32..36 at 3).
        let kinds = |word: u64, len: usize| {
            let mut value = vec![0; len];
            value[16..24].copy_from_slice(&word.to_le_bytes());
            let mut k = key(key_type::INODE_V3, 2147483860, value);
            k.pos.snapshot = u32::MAX;
            let mut report = Report::default();
            check_key_fields(btree_id::INODES, &k, &mut report);
            report.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        let word = 0x81a4315300000u64;
        let hash = |h: u64| (word & !(0xf << 20)) | (h << 20);
        let start = |n: u64| (word & !(0xf << 32)) | (n << 32);
        for clean in [
            kinds(word, 112),
            kinds(hash(0), 112),
            kinds(hash(2), 112),
            kinds(start(7), 112), // fields_start 14 of 14
            kinds(start(6), 96),  // 12 of 12
        ] {
            assert!(clean.is_empty(), "{clean:?}");
        }
        for h in [4, 8, 15] {
            assert_eq!(kinds(hash(h), 112), ["inode_str_hash_invalid"]);
        }
        for (n, len) in [(0, 112), (2, 112), (8, 112), (6, 88), (15, 96)] {
            assert_eq!(
                kinds(start(n), len),
                ["inode_fields_start_bad"],
                "{n} {len}"
            );
        }
        // Shorter than the fixed part: left to the inode decoder.
        let mut short = key(key_type::INODE_V3, 2147483860, vec![0; 40]);
        short.pos.snapshot = u32::MAX;
        let mut report = Report::default();
        check_key_fields(btree_id::INODES, &short, &mut report);
        assert!(report.problems.is_empty(), "{report:?}");
    }

    #[test]
    fn a_backpointer_at_a_snapshot_or_past_level_four_is_named() {
        // The guest probe of 2026-10-27 (#219): the reference deleted a
        // backpointer at snapshot 1 or U32_MAX as "nonzero snapshot", and
        // one at level 5 or 255 as "backpointer level bad", accepting 3 and 4.
        let mut value = vec![0; 32];
        value[2] = 4;
        let k = key(KEY_BACKPOINTER, 1444413440, value);
        for level in [0, 3, 4] {
            let mut k = k.clone();
            k.value[1] = level;
            let mut clean = Report::default();
            check_key_fields(BACKPOINTERS, &k, &mut clean);
            assert!(clean.clean(), "level {level}: {clean:?}");
        }
        for level in [5, 255] {
            let mut k = k.clone();
            k.value[1] = level;
            let mut report = Report::default();
            check_key_fields(BACKPOINTERS, &k, &mut report);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, "backpointer_level_bad");
            assert!(report.problems[0].detail.contains(&k.pos.to_string()));
        }
        for snapshot in [1, u32::MAX] {
            let mut k = k.clone();
            k.pos.snapshot = snapshot;
            let mut report = Report::default();
            check_key_fields(BACKPOINTERS, &k, &mut report);
            assert_eq!(report.problems.len(), 1, "{report:?}");
            assert_eq!(report.problems[0].kind, "bkey_snapshot_nonzero");
        }
    }

    #[test]
    fn an_inode_key_with_a_nonzero_inode_position_is_named() {
        // Run 39018152705, seed 1659490 (#255): the reference rejects
        // inode_v3 at U64_MAX:2147483849:U32_MAX, leaving its value intact.
        for inode in [0, 1, u64::MAX] {
            let mut k = key(key_type::INODE_V3, 2147483849, Vec::new());
            k.pos.inode = inode;
            k.pos.snapshot = u32::MAX;
            let mut report = Report::default();
            check_key_fields(btree_id::INODES, &k, &mut report);
            if inode == 0 {
                assert!(report.clean(), "{report:?}");
            } else {
                assert_eq!(report.problems.len(), 1, "{report:?}");
                assert_eq!(report.problems[0].kind, "inode_pos_inode_nonzero");
                assert!(report.problems[0].detail.contains(&k.pos.to_string()));
            }

            let mut unrelated = Report::default();
            check_key_fields(btree_id::DIRENTS, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
            k.key_type = key_type::DIRENT;
            check_key_fields(btree_id::INODES, &k, &mut unrelated);
            assert!(unrelated.clean(), "{unrelated:?}");
        }
    }

    /// The kernel image's snapshots: flag set with a subvolume, clear
    /// without one; either flipped is named (#219).
    #[test]
    fn a_snapshot_subvol_flag_out_of_step_with_its_subvolume_is_named() {
        let kinds = |flags: u32, subvol: u32| {
            let mut v = snapshot(1, [0; 3]);
            v[..4].copy_from_slice(&flags.to_le_bytes());
            v[SNAP_SUBVOL..SNAP_SUBVOL + 4].copy_from_slice(&subvol.to_le_bytes());
            let mut btrees = BTreeMap::new();
            btrees.insert(SNAPSHOTS, vec![key(KEY_SNAPSHOT, u64::from(u32::MAX), v)]);
            let mut r = Report::default();
            snapshot_subvol_flags(&btrees, &mut r);
            r.problems.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        assert!(kinds(SNAP_FLAG_SUBVOL, 2).is_empty());
        assert!(kinds(0, 0).is_empty());
        // Bit 0 is not the subvol flag: the reference accepts it flipped.
        assert!(kinds(1 | SNAP_FLAG_SUBVOL, 2).is_empty());
        assert_eq!(kinds(0, 2), ["snapshot_subvol_flag_wrong"]);
        assert_eq!(kinds(SNAP_FLAG_SUBVOL, 0), ["snapshot_subvol_flag_wrong"]);
    }

    /// A depth, a back reference or a child that disagrees is named, and
    /// nothing else is (#466, #467, #468).
    #[test]
    fn a_snapshot_that_disagrees_with_its_relatives_is_named() {
        let parents = [(100, 0), (99, 100)];
        let tree1 = [(1, tree(1, 100))];
        // A depth that is not the number of its parents.
        assert_eq!(
            kinds(
                &tree1,
                &[(100, snapshot(1, [0; 3])), (99, snapshot(1, [100, 0, 0]))],
                &parents,
                &[1]
            ),
            ["snapshot_bad_depth"]
        );
        // A subvolume whose snapshot is not this one: `kinds` gives every
        // subvolume snapshot 0.
        let mut named = snapshot(1, [0; 3]);
        named[SNAP_SUBVOL..SNAP_SUBVOL + 4].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            kinds(&tree1, &[(100, named)], &[(100, 0)], &[1]),
            ["snapshot_subvol_backref_wrong"]
        );
        // A child that does not exist, and one with another parent.
        for (child, _why) in [(42u32, "missing"), (99, "another parent")] {
            let mut root = snapshot(1, [0; 3]);
            root[SNAP_CHILDREN..SNAP_CHILDREN + 4].copy_from_slice(&child.to_le_bytes());
            let mut other = snapshot_at(1, [100, 0, 0], 1);
            if child == 99 {
                // 99's own child names it, but 99's parent is 100.
                other[SNAP_CHILDREN..SNAP_CHILDREN + 4].copy_from_slice(&100u32.to_le_bytes());
                assert_eq!(
                    kinds(
                        &tree1,
                        &[(100, snapshot(1, [0; 3])), (99, other)],
                        &parents,
                        &[1]
                    ),
                    ["snapshot_bad_child"]
                );
            } else {
                assert_eq!(
                    kinds(&tree1, &[(100, root), (99, other)], &parents, &[1]),
                    ["snapshot_bad_child"]
                );
            }
        }
    }

    #[test]
    fn each_broken_snapshot_link_is_named() {
        let parents = [(100, 0), (99, 100)];
        let snaps = |skip: u32| {
            [
                (100, snapshot(1, [0; 3])),
                (99, snapshot_at(1, [skip, 0, 0], 1)),
            ]
        };
        // A tree whose master subvolume the subvolumes btree lacks.
        assert_eq!(
            kinds(&[(1, tree(7, 100))], &snaps(100), &parents, &[1]),
            ["snapshot_tree_to_missing_subvol"]
        );
        // A skiplist entry that is not an ancestor.
        assert_eq!(
            kinds(&[(1, tree(1, 100))], &snaps(42), &parents, &[1]),
            ["snapshot_bad_skiplist"]
        );
        // A snapshot naming a tree the btree does not have: tree 1's root
        // is then in another tree as well (#267).
        assert_eq!(
            kinds(
                &[(1, tree(1, 100))],
                &[(100, snapshot(2, [0; 3]))],
                &[(100, 0)],
                &[1]
            ),
            [
                "snapshot_tree_to_bad_root_snapshot",
                "snapshot_to_bad_snapshot_tree"
            ]
        );
        // A tree whose root is not the root the snapshot's parents reach:
        // the snapshots btree lacks the tree's root, 100 (#267).
        assert_eq!(
            kinds(
                &[(1, tree(1, 100))],
                &[(50, snapshot(1, [0; 3]))],
                &[(50, 0)],
                &[1]
            ),
            [
                "snapshot_tree_to_bad_root_snapshot",
                "snapshot_to_bad_snapshot_tree"
            ]
        );
        // A parent cycle reaches no root, and the tree's root, 100, is not
        // in the snapshots btree (#267).
        assert_eq!(
            kinds(
                &[(1, tree(1, 100))],
                &[(98, snapshot(1, [0; 3])), (99, snapshot(1, [0; 3]))],
                &[(98, 99), (99, 98)],
                &[1]
            ),
            [
                "snapshot_tree_to_bad_root_snapshot",
                "snapshot_to_bad_snapshot_tree",
                "snapshot_to_bad_snapshot_tree"
            ]
        );
    }

    /// Trees 1 and 2, rooted at 100 and 200, of subvolumes 1 and 2 (#265).
    /// Subvolume 2 is the master of tree 2 only while its snapshot is in it.
    #[test]
    fn a_master_subvolume_in_another_tree_is_named() {
        let mut btrees = BTreeMap::new();
        btrees.insert(
            SNAPSHOT_TREES,
            vec![
                key(KEY_SNAPSHOT_TREE, 1, tree(1, 100)),
                key(KEY_SNAPSHOT_TREE, 2, tree(2, 200)),
            ],
        );
        btrees.insert(
            SNAPSHOTS,
            vec![
                key(KEY_SNAPSHOT, 100, snapshot(1, [0; 3])),
                key(KEY_SNAPSHOT, 200, snapshot(2, [0; 3])),
            ],
        );
        let parents = [(100, 0), (200, 0)].into_iter().collect();
        let report = |subvol2_snap: u32| {
            let subvolumes = [(1, (0, 100)), (2, (0, subvol2_snap))]
                .into_iter()
                .collect();
            let mut r = Report::default();
            snapshot_links(&btrees, &parents, &subvolumes, &mut r);
            r.problems
        };
        assert!(report(200).is_empty());
        let wrong = report(100);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert_eq!(wrong[0].kind, "snapshot_tree_to_wrong_subvol");
        assert!(
            wrong[0].detail.contains("snapshot tree 2"),
            "{}",
            wrong[0].detail
        );
        assert!(wrong[0].detail.contains("tree 1"), "{}", wrong[0].detail);
    }

    /// kernel.img's subvolumes: `sv` (2) and its snapshot `snap` (3), both
    /// in subvolume 1, `snap` made from `sv` (#382).
    #[test]
    fn a_subvolume_children_entry_off_its_fs_parent_is_named() {
        let subvolume = |id: u64, creation_parent: u32, fs_parent: u32| {
            let mut v = vec![0u8; 48];
            v[SUBVOL_FS_PARENT - 4..SUBVOL_FS_PARENT]
                .copy_from_slice(&creation_parent.to_le_bytes());
            v[SUBVOL_FS_PARENT..SUBVOL_FS_PARENT + 4].copy_from_slice(&fs_parent.to_le_bytes());
            key(KEY_SUBVOLUME, id, v)
        };
        let entry = |parent: u64, child: u64| {
            let mut k = key(KEY_SET, child, Vec::new());
            k.pos.inode = parent;
            k
        };
        let kinds = |entries: Vec<Bkey>| {
            let subvolumes = vec![subvolume(1, 0, 0), subvolume(2, 0, 1), subvolume(3, 2, 1)];
            let trees = BTreeMap::from([(SUBVOLUMES, subvolumes), (SUBVOLUME_CHILDREN, entries)]);
            let mut r = Report::default();
            subvolume_children(&trees, &mut r);
            // This test judges the entries there; the ones not there are
            // a_subvolume_with_a_parent_and_no_children_entry_is_named's.
            r.problems
                .iter()
                .map(|p| p.kind)
                .filter(|kind| *kind != "subvol_children_entry_missing")
                .collect::<Vec<_>>()
        };
        assert!(kinds(vec![entry(1, 2), entry(1, 3)]).is_empty());
        // Under the creation_parent, under no subvolume, and naming none;
        // a child id past U32_MAX is no subvolume either.
        for (parent, child) in [(2, 3), (u64::MAX, 3), (1, 4), (1, (1 << 32) | 3)] {
            assert_eq!(
                kinds(vec![entry(parent, child)]),
                ["subvol_children_entry_wrong"],
                "{parent}:{child}"
            );
        }
        // Only live entries are judged.
        let mut gone = entry(2, 3);
        gone.key_type = crate::bkey::key_type::DELETED;
        assert!(kinds(vec![gone]).is_empty());
    }
}
