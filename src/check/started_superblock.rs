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
