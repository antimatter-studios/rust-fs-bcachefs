//! The superblock of a filesystem that has started (#533).
//!
//! The reference checker refuses a damaged one before it reads anything else.
//! Most of its rules are those of an image nothing has started, measured again
//! on a started image (docs/clean-room.md, "Superblock damage on a started
//! filesystem"; the table in `tests/common/started_superblock.rs`). A first
//! start's own rules are not among them: the state, the data a member may hold
//! and the device reserve say nothing once it has started. Durability 0 is
//! reported by the newest reference (#954), and durability still bounds the
//! metadata replicas the device can hold (#949).

use super::superblock_rules::{self, bits, incompat_in_use, Bounds};
use super::Report;
use crate::btree::{root_of, NodePtr};
use crate::superblock::Superblock;
use fs_core::BlockRead;

const BOUNDS: Bounds = Bounds {
    minimum_floor: 14,
    feature_bits_end: 24,
    metadata_replicas_max: 4,
    shard_inode_numbers_bits_max: 15,
};
const FIELD_JOURNAL_V2: u32 = 9;
/// The reference says a filesystem without it is no longer supported.
const FEATURE_NEW_EXTENT_OVERWRITE: u64 = 1 << 9;
/// The reference refuses it with the superblock beside a member marked as holding
/// freespace, and reports it in a pass over the filesystem without that mark.
const FEATURE_BIT_21: u64 = 1 << 21;

/// Judge `sb`, read from `sector` of `dev`.
pub(super) fn judge(sb: &Superblock, sector: u64, dev: &dyn BlockRead, r: &mut Report) {
    if let Some(m) = superblock_rules::judge(sb, sector, dev, &BOUNDS, r) {
        if (m[43] >> 4) & 0b11 == 1 {
            r.add("invalid_sb_members", "durability 0");
        }
        metadata_replicas(sb, m, r);
    }
    if sb.field(FIELD_JOURNAL_V2).is_none() {
        r.add(
            "invalid_sb_journal",
            "started superblock has no journal_v2 field",
        );
    }
    if sb.features[0] & FEATURE_NEW_EXTENT_OVERWRITE == 0 {
        r.add("invalid_sb_features", "new_extent_overwrite is not set");
    }
    if sb.features[0] & FEATURE_BIT_21 != 0 {
        r.add("invalid_sb_features", "feature bit 21 is set");
    }
    // The reference asks this of a superblock it is about to write back, so it
    // reports it only after starting. Its verdict held on every run measured.
    let in_use = incompat_in_use(sb);
    if in_use > u64::from(sb.version.0) {
        r.add(
            "invalid_sb_version",
            format!(
                "incompatible version {in_use:#x} in use, of version {:#x}",
                sb.version.0
            ),
        );
    }
    roots_past_last_bucket(sb, r);
}

/// A clean section's btree root whose pointer names a bucket the device does
/// not have. OBSERVED (#622, nightly 42819634457, `aged.img` seed 1661423, and
/// `check_oracle::both_checkers_reject_a_superblock_root_pointing_past_the_last_bucket`):
/// the reference refuses the superblock with "pointer past last bucket" and
/// exit 9, and reads no further; it does not fall back to the journal's copy.
fn roots_past_last_bucket(sb: &Superblock, r: &mut Report) {
    if !sb.is_clean() {
        return;
    }
    let (Ok(roots), Ok(members)) = (sb.btree_roots(), sb.members()) else {
        return;
    };
    for root in roots {
        let Ok(Some((_, key))) = root_of(sb, root.btree_id, None) else {
            continue;
        };
        let Ok(node) = NodePtr::from_key(&key) else {
            continue;
        };
        for ptr in &node.ptrs {
            let Some(m) = members.get(usize::from(ptr.dev)) else {
                continue;
            };
            if m.bucket_size == 0 {
                continue;
            }
            let bucket = ptr.offset / u64::from(m.bucket_size);
            if bucket >= m.nbuckets {
                r.add(
                    "btree_root_ptr_past_last_bucket",
                    format!(
                        "btree {}: the clean section's root points at bucket {bucket} of device {}, which has {} buckets",
                        crate::journal::btree_name(root.btree_id),
                        ptr.dev,
                        m.nbuckets
                    ),
                );
            }
        }
    }
}

/// One device holds as many metadata replicas as its durability counts for,
/// whether the formatter set them or they were changed after the start (#949).
/// Byte 43 of the member holds the durability plus one, and 0 for one never
/// set, which counts for one. One replica is not reported here at a durability
/// of 0; the durability itself is, above (#954).
fn metadata_replicas(sb: &Superblock, m: &[u8], r: &mut Report) {
    let stored = (m[43] >> 4) & 0b11;
    let max = u64::from(stored.saturating_sub(1).max(1));
    let replicas = bits(sb.flags[0], 48, 4);
    if replicas > max {
        r.add(
            "invalid_sb_option",
            format!("metadata_replicas is {replicas}, on one device that holds {max}"),
        );
    }
}
