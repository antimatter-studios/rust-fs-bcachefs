//! The journal: reading its entries, and replaying the newest of them over
//! the btrees in memory when a filesystem was not shut down cleanly.
//!
//! Provenance (docs/clean-room.md). Documented (S1, 9.7 and 11.2): the
//! journal is a ring of buckets per device holding `jset`s with
//! monotonically increasing sequence numbers; each carries typed
//! sub-entries (btree keys, btree roots on every write, ...); recovery
//! replays, in order, every entry from the newest flush entry's `last_seq`
//! up to that flush entry; entries after the last flush are not replayed;
//! btree data referencing sequence numbers that were never committed is
//! ignored ("blacklisted"). Inferred from hexdumps checked against the
//! reference's `list_journal` (S3, S4, S8):
//!
//! ```text
//! journal_v2 field: (start bucket u64, nr buckets u64) pairs
//! jset:   csum[16], magic u64 @16, seq u64 @24, version u32 @32,
//!         flags u32 @36 (low 4 bits checksum type, bit 5 = not a flush),
//!         u64s u32 @40, 4 bytes, last_seq u64 @48, sub-entries @56
//! entry:  u16 u64s, u8 btree_id, u8 level, u8 type, 3 bytes, u64s*8 bytes
//! magic:  0x245235c1a3625032 XOR the first 8 bytes of the internal UUID
//! csum:   over bytes 16 .. 56 + u64s*8, like a bset's
//! ```
//!
//! An encrypted filesystem's entries (#338) carry checksum type 4, a
//! 128-bit Poly1305 MAC over the same bytes, and are encrypted with
//! ChaCha20 under the master key from byte 44 to their end: magic, seq,
//! version, flags and u64s stay in the clear (S4, docs/clean-room.md
//! "Encryption: journal entries"; the nonce is
//! [`crate::crypt::journal_nonce`]).

use std::collections::BTreeMap;

use crate::bkey::{self, Bkey, BkeyFormat};
use crate::error::{Error, Result};
use crate::superblock::Superblock;
use crate::util::{le16, le32, le64};
use fs_core::BlockRead;

/// A jset's magic is this constant XOR the first eight bytes of the
/// internal UUID, read little-endian. INFERRED: the XOR is the same for
/// every entry of every fixture.
pub const JSET_MAGIC_BASE: u64 = 0x2452_35c1_a362_5032;
pub(crate) const JSET_HEADER: usize = 56;
/// Where an encrypted jset's ciphertext starts: after its u64s.
const JSET_ENCRYPTED: usize = 44;
/// The versions the reference takes in a jset, all 32 bits of the word: 0.14
/// to the last minor of major 1. A minor it does not know yet is no finding
/// (#921; docs/clean-room.md, "The version of a journal entry").
const JSET_VERSIONS: std::ops::RangeInclusive<u32> = 14..=0x7ff;
pub(crate) const FLAG_NO_FLUSH: u32 = 1 << 5;
/// The superblock field naming the journal's buckets.
pub const FIELD_JOURNAL_V2: u32 = 9;

/// One journal entry (`jset`) as found on the device.
#[derive(Debug, Clone)]
pub struct Jset {
    pub seq: u64,
    /// The oldest entry still needed when this one was written (0 on an
    /// entry that is not a flush).
    pub last_seq: u64,
    pub flush: bool,
    pub version: u32,
    /// Where it starts, in 512-byte sectors from the start of the device.
    pub sector: u64,
    /// Its length in bytes: the header and its sub-entries.
    pub bytes: usize,
    pub entries: Vec<JsetEntry>,
}

/// One sub-entry of a jset.
#[derive(Debug, Clone)]
pub struct JsetEntry {
    pub entry_type: u8,
    pub btree_id: u8,
    pub level: u8,
    /// The keys of a `btree_keys`, `btree_root` or `overwrite` entry.
    pub keys: Vec<Bkey>,
}

/// Sub-entry types, in the order the Principles of Operation lists them
/// (S1, 11.2); the two used here are checked against the reference's
/// listing.
pub mod entry_type {
    pub const BTREE_KEYS: u8 = 0;
    pub const BTREE_ROOT: u8 = 1;
    /// A single blacklisted sequence number, and a range of them (S1 11.2).
    pub const BLACKLIST: u8 = 3;
    pub const BLACKLIST_V2: u8 = 4;
    pub const OVERWRITE: u8 = 10;
}

/// Btree names in the order the Principles of Operation lists them (S1,
/// 11.3). The ids of those the fixtures' journals touch are checked against
/// the reference's listing; the rest follow the documented order.
const BTREE_NAMES: &[&str] = &[
    "extents",
    "inodes",
    "dirents",
    "xattrs",
    "alloc",
    "quotas",
    "stripes",
    "reflink",
    "subvolumes",
    "snapshots",
    "lru",
    "freespace",
    "need_discard",
    "backpointers",
    "bucket_gens",
    "snapshot_trees",
    "deleted_inodes",
    "logged_ops",
    "reconcile_work",
    "subvolume_children",
    "accounting",
    "reconcile_hipri",
    "reconcile_pending",
    "reconcile_scan",
    "reconcile_work_phys",
    "reconcile_hipri_phys",
    "bucket_to_stripe",
    "stripe_backpointers",
    "damage",
];

/// A btree's name as the reference tools print it.
pub fn btree_name(id: u8) -> String {
    BTREE_NAMES
        .get(id as usize)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("btree{id}"))
}

/// The jset magic for a filesystem with this internal UUID.
pub fn jset_magic(uuid: &[u8; 16]) -> u64 {
    JSET_MAGIC_BASE ^ le64(uuid, 0)
}

/// The journal's buckets, as `(first bucket, count)` ranges.
pub(crate) fn bucket_ranges(sb: &Superblock) -> Result<Vec<(u64, u64)>> {
    let f = sb
        .field(FIELD_JOURNAL_V2)
        .ok_or_else(|| Error::Unsupported("no journal_v2 field".into()))?;
    let b = &f.body;
    if b.len() % 16 != 0 {
        return Err(Error::Corrupt(
            "journal_v2 is not whole (start, nr) pairs".into(),
        ));
    }
    Ok(b.chunks_exact(16)
        .map(|c| (le64(c, 0), le64(c, 8)))
        .collect())
}

/// Every valid entry in the journal, by sequence number. An entry whose
/// magic or checksum does not hold ends the scan of its bucket; it is not
/// an error, because a ring holds stale and torn writes by design. One
/// whose checksum holds but whose sub-entries do not parse is an error.
pub fn read_entries(dev: &dyn BlockRead, sb: &Superblock) -> Result<Vec<Jset>> {
    scan(dev, sb, None)?
        .into_iter()
        .map(|(j, damage)| match damage {
            Some(e) => Err(e),
            None => Ok(j),
        })
        .collect()
}

/// [`read_entries`], with the damage of an entry whose sub-entries do not
/// parse beside its header (its `entries` empty) rather than as the error:
/// whether that damage matters depends on where the entry is, which only
/// the whole journal tells (#165).
fn scan(
    dev: &dyn BlockRead,
    sb: &Superblock,
    master_key: Option<&crate::crypt::MasterKey>,
) -> Result<Vec<(Jset, Option<Error>)>> {
    let members = sb.members()?;
    let m = members
        .get(sb.dev_idx as usize)
        .ok_or_else(|| Error::Corrupt("no member entry for this device".into()))?;
    let bucket_bytes = m.bucket_size as u64 * 512;
    if bucket_bytes == 0 {
        return Err(Error::Corrupt("bucket size 0".into()));
    }
    let block = (sb.block_size as usize * 512).max(512);
    let magic = jset_magic(&sb.uuid);
    let unsealed_key = if master_key.is_none() {
        sb.crypt()?.and_then(|c| c.master_key())
    } else {
        None
    };
    let key = master_key.or(unsealed_key.as_ref());
    let mut found: BTreeMap<u64, (Jset, Option<Error>)> = BTreeMap::new();
    for (start, nr) in bucket_ranges(sb)? {
        for bucket in start..start.saturating_add(nr) {
            let base = bucket
                .checked_mul(bucket_bytes)
                .ok_or_else(|| Error::Corrupt("journal bucket offset overflows".into()))?;
            let mut buf = vec![0u8; bucket_bytes as usize];
            dev.read_at(base, &mut buf)?;
            let mut at = 0usize;
            while at + JSET_HEADER <= buf.len() {
                let Some((j, damage)) = parse_jset_checked(&buf[at..], magic, key)? else {
                    break;
                };
                let len = j.bytes.div_ceil(block) * block;
                let j = Jset {
                    sector: (base + at as u64) / 512,
                    ..j
                };
                found.entry(j.seq).or_insert((j, damage));
                at += len;
            }
        }
    }
    Ok(found.into_values().collect())
}

/// Parse one jset at the start of `b`; `None` when it is not one (wrong
/// magic or a checksum that does not hold). A matching header whose length
/// exceeds the available bucket bytes, or whose version is not one the
/// reference takes, is corruption, even outside replay.
pub fn parse_jset(b: &[u8], magic: u64) -> Result<Option<Jset>> {
    parse_jset_keyed(b, magic, None)
}

/// [`parse_jset`] for a journal of an encrypted filesystem, whose master
/// key is `key`: an entry carrying a MAC is `None` when its MAC does not
/// verify, as one whose checksum does not hold is, and is decrypted before
/// it is read. One carrying a MAC is refused without a key; with one, an
/// entry carrying a checksum instead is refused too, because an encrypted
/// filesystem authenticates all of its metadata (S1 2.1.2).
pub fn parse_jset_keyed(
    b: &[u8],
    magic: u64,
    key: Option<&crate::crypt::MasterKey>,
) -> Result<Option<Jset>> {
    match parse_jset_checked(b, magic, key)? {
        None => Ok(None),
        Some((_, Some(e))) => Err(e),
        Some((j, None)) => Ok(Some(j)),
    }
}

/// [`parse_jset_keyed`], with damage in the sub-entries of a jset whose
/// checksum or MAC holds returned beside its header, whose `entries` are
/// then empty.
fn parse_jset_checked(
    b: &[u8],
    magic: u64,
    key: Option<&crate::crypt::MasterKey>,
) -> Result<Option<(Jset, Option<Error>)>> {
    if b.len() < JSET_HEADER || le64(b, 16) != magic {
        return Ok(None);
    }
    let flags = le32(b, 36);
    let end = u64::from(le32(b, 40)) * 8 + JSET_HEADER as u64;
    if end > b.len() as u64 {
        // #262's black-box controls: the reference reports this before
        // checksum validation, including in stale entries outside replay.
        return Err(Error::Corrupt(format!(
            "jset_past_bucket_end: journal entry seq {} too big ({end} bytes, {} available)",
            le64(b, 24),
            b.len()
        )));
    }
    let version = le32(b, 32);
    if !JSET_VERSIONS.contains(&version) {
        // Before the checksum, and in stale entries too, as the reference
        // judges it (#921).
        return Err(Error::Corrupt(format!(
            "unknown journal entry version {}.{} (seq {})",
            version >> 10,
            version & 0x3ff,
            le64(b, 24)
        )));
    }
    let end = end as usize;
    let csum_type = (flags & 0xf) as u8;
    let decrypted;
    let b = match (csum_type == crate::crypt::CSUM_CHACHA20_POLY1305_128, key) {
        (true, None) => {
            return Err(Error::Unsupported(format!(
                "an encrypted journal entry (seq {}), and no master key to decrypt it",
                le64(b, 24)
            )))
        }
        (true, Some(key)) => {
            let nonce = crate::crypt::journal_nonce(le64(b, 24))?;
            if key.mac(nonce, &b[16..end])? != b[..16] {
                return Ok(None);
            }
            let mut copy = b[..end].to_vec();
            key.apply(nonce, &mut copy[JSET_ENCRYPTED..])?;
            decrypted = copy;
            &decrypted[..]
        }
        (false, Some(_)) => {
            return Err(Error::Corrupt(format!(
                "a journal entry (seq {}) with checksum type {csum_type}, not a MAC, in an \
                 encrypted filesystem",
                le64(b, 24)
            )))
        }
        (false, None) => {
            if !crate::csum::is_known(csum_type) {
                return Err(Error::Unsupported(format!(
                    "journal checksum type {csum_type}"
                )));
            }
            let stored = le64(b, 0)
                & if matches!(csum_type, 1 | 5) {
                    0xffff_ffff
                } else {
                    u64::MAX
                };
            if crate::csum::verify(csum_type, &b[16..end], stored).is_err() {
                return Ok(None);
            }
            b
        }
    };
    let (entries, damage) = match parse_entries(b, end) {
        Ok(entries) => (entries, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Ok(Some((
        Jset {
            seq: le64(b, 24),
            last_seq: le64(b, 48),
            flush: flags & FLAG_NO_FLUSH == 0,
            version,
            sector: 0,
            bytes: end,
            entries,
        },
        damage,
    )))
}

/// The sub-entries of the jset at the start of `b`, which ends at `end`.
pub(crate) fn parse_entries(b: &[u8], end: usize) -> Result<Vec<JsetEntry>> {
    let mut entries = Vec::new();
    let mut p = JSET_HEADER;
    while p + 8 <= end {
        let n = le16(b, p) as usize;
        let (btree_id, level, entry_type) = (b[p + 2], b[p + 3], b[p + 4]);
        let body_end = p + 8 + n * 8;
        if body_end > end {
            return Err(Error::Corrupt(
                "journal sub-entry runs past its jset".into(),
            ));
        }
        let keys = match entry_type {
            entry_type::BTREE_KEYS | entry_type::BTREE_ROOT | entry_type::OVERWRITE => {
                decode_keys(&b[p + 8..body_end])?
            }
            _ => Vec::new(),
        };
        entries.push(JsetEntry {
            entry_type,
            btree_id,
            level,
            keys,
        });
        p = body_end;
    }
    Ok(entries)
}

/// The unpacked keys of a sub-entry body.
fn decode_keys(b: &[u8]) -> Result<Vec<Bkey>> {
    let unpacked = BkeyFormat {
        key_u64s: 5,
        nr_fields: 6,
        bits: [0; 6],
        field_offset: [0; 6],
    };
    let mut out = Vec::new();
    let mut p = 0;
    while p < b.len() {
        let n = b[p] as usize;
        if n == 0 {
            break; // padding at the end of an entry
        }
        let end = p + n * 8;
        if end > b.len() {
            return Err(Error::Corrupt("journal key runs past its entry".into()));
        }
        out.push(bkey::decode(&b[p..end], &unpacked)?);
        p = end;
    }
    Ok(out)
}

#[cfg(test)]
mod length_tests {
    use super::*;

    #[test]
    fn an_impossible_journal_length_is_not_a_missing_entry() {
        let magic = 0x1234u64;
        let mut b = vec![0; JSET_HEADER];
        b[16..24].copy_from_slice(&magic.to_le_bytes());
        b[24..32].copy_from_slice(&206u64.to_le_bytes());
        b[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        let e = parse_jset(&b, magic).unwrap_err().to_string();
        assert!(e.contains("jset_past_bucket_end"), "{e}");
        assert!(e.contains("34359738416"), "{e}");
        b[16..24].fill(0);
        assert!(parse_jset(&b, magic).unwrap().is_none());
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    const MAGIC: u64 = 0x1234;

    /// An empty flush entry at this version, its crc32c recomputed.
    fn entry(version: u32) -> Vec<u8> {
        let mut b = vec![0; JSET_HEADER];
        b[16..24].copy_from_slice(&MAGIC.to_le_bytes());
        b[24..32].copy_from_slice(&108u64.to_le_bytes());
        b[32..36].copy_from_slice(&version.to_le_bytes());
        b[36..40].copy_from_slice(&1u32.to_le_bytes());
        let c = crate::csum::crc32c_nonzero(&b[16..]);
        b[..4].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// The verdicts of the newest reference on these words in a journal
    /// entry (#921; docs/clean-room.md, "The version of a journal entry").
    #[test]
    fn a_journal_entry_of_an_incompatible_version_is_refused() {
        let mut wrong = Vec::new();
        for (version, refused) in [
            (0, true),
            (9, true),
            (13, true),
            (14, false),
            (0x3ff, false),
            (0x400, false),
            (0x427, false),
            (0x428, false),
            (0x429, false),
            (0x7ff, false),
            (0x800, true),
            (0x827, true),
            (0xffff, true),
            // The low half alone would be 1.0 and 1.39.
            (0x1_0400, true),
            (0x8000_0427, true),
            (0xffff_0427, true),
        ] {
            let got = parse_jset(&entry(version), MAGIC);
            let right = match &got {
                Ok(Some(j)) => !refused && j.version == version,
                Ok(None) => false,
                Err(e) => refused && e.to_string().contains("unknown journal entry version"),
            };
            if !right {
                wrong.push(format!("{version:#x}, refused {refused}: {got:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The reference refuses the version of an entry whose checksum does not
    /// hold too, and says nothing of a known version in one.
    #[test]
    fn the_version_is_judged_before_the_checksum() {
        let mut b = entry(0x427);
        b[0] ^= 1;
        assert!(parse_jset(&b, MAGIC).unwrap().is_none());
        let mut b = entry(0x800);
        b[0] ^= 1;
        let e = parse_jset(&b, MAGIC).unwrap_err().to_string();
        assert!(e.contains("unknown journal entry version 2.0"), "{e}");
    }
}

#[cfg(test)]
mod encrypted_tests {
    use super::*;
    use crate::crypt::MasterKey;

    /// Entry 48 of `encrypted-unclean.img` (the fixtures artifact of CI run
    /// 40550479459), at sector 4966: a flush entry whose last_seq is 48,
    /// with 20 sub-entries, 14 keys among them, as the reference journal
    /// lister lists it.
    const JSET_48: &[u8; 1504] =
        include_bytes!("../tests/data/encrypted-unclean-jset-48-40550479459.bin");
    const MAGIC: u64 = 0x3b16_c5b2_f8d5_19a8;

    /// The image's master key, from its crypt field (stored unsealed).
    fn key() -> MasterKey {
        MasterKey::new([
            0xe8, 0x01, 0xfd, 0x6f, 0x39, 0x0b, 0xc5, 0x06, 0x5f, 0xa0, 0x7d, 0xa1, 0x88, 0x91,
            0x6d, 0x56, 0x26, 0x4c, 0x1a, 0x6f, 0x5c, 0x7a, 0xf3, 0x2b, 0xa7, 0x37, 0xea, 0x40,
            0xc8, 0x13, 0xa0, 0x9a,
        ])
    }

    #[test]
    fn a_real_encrypted_entry_is_verified_and_decrypted() {
        let j = parse_jset_keyed(JSET_48, MAGIC, Some(&key()))
            .unwrap()
            .expect("entry 48 reads");
        assert_eq!((j.seq, j.last_seq, j.flush, j.bytes), (48, 48, true, 1504));
        assert_eq!(j.entries.len(), 20);
        let keys: usize = j.entries.iter().map(|e| e.keys.len()).sum();
        assert_eq!(keys, 14);
    }

    /// One bit changed in the MAC, in the clear header the MAC covers, or
    /// in the ciphertext, or another key: the entry does not read, as one
    /// whose checksum does not hold does not.
    #[test]
    fn an_encrypted_entry_whose_mac_does_not_verify_does_not_read() {
        for at in [0, 15, 24, 44, 100, 1503] {
            let mut b = *JSET_48;
            b[at] ^= 1;
            assert!(
                parse_jset_keyed(&b, MAGIC, Some(&key())).unwrap().is_none(),
                "byte {at} changed"
            );
        }
        let other = MasterKey::new([0x5a; 32]);
        assert!(parse_jset_keyed(JSET_48, MAGIC, Some(&other))
            .unwrap()
            .is_none());
    }

    #[test]
    fn an_encrypted_entry_without_a_key_is_refused() {
        match parse_jset(JSET_48, MAGIC) {
            Err(Error::Unsupported(m)) => assert!(m.contains("no master key"), "{m}"),
            other => panic!("{other:?}"),
        }
    }

    /// Under a master key an entry must carry a MAC: one carrying a crc32c
    /// checksum that holds is refused, not read in the clear.
    #[test]
    fn a_checksummed_entry_in_an_encrypted_filesystem_is_refused() {
        let mut b = JSET_48[..JSET_HEADER].to_vec();
        b[40..44].fill(0);
        let flags = (le32(&b, 36) & !0xf) | 1;
        b[36..40].copy_from_slice(&flags.to_le_bytes());
        let c = crate::csum::crc32c_nonzero(&b[16..]);
        b[..16].fill(0);
        b[..4].copy_from_slice(&c.to_le_bytes());
        assert!(parse_jset(&b, MAGIC).unwrap().is_some());
        match parse_jset_keyed(&b, MAGIC, Some(&key())) {
            Err(Error::Corrupt(m)) => assert!(m.contains("not a MAC"), "{m}"),
            other => panic!("{other:?}"),
        }
    }
}

/// What a replay of the journal adds to the btrees on disk.
#[derive(Debug, Clone, Default)]
pub struct Replay {
    /// The newest flush entry: btree data from later sequence numbers was
    /// never committed and is ignored.
    pub seq: u64,
    /// The btree roots that entry recorded: `(btree id, level, root key)`.
    pub roots: Vec<(u8, u8, Bkey)>,
    /// Per `(btree id, level)`, the keys of the replayed entries in the
    /// order they apply; a later key at the same position replaces an
    /// earlier one. Level 0 holds leaf keys; higher levels hold the
    /// pointers of interior nodes that were split or rewritten.
    pub keys: BTreeMap<(u8, u8), Vec<Bkey>>,
}

/// Collect what replaying the journal applies: the entries from the newest
/// flush entry's `last_seq` to that entry, in order.
pub fn replay(dev: &dyn BlockRead, sb: &Superblock) -> Result<Replay> {
    replay_keyed(dev, sb, None)
}

pub(crate) fn replay_keyed(
    dev: &dyn BlockRead,
    sb: &Superblock,
    master_key: Option<&crate::crypt::MasterKey>,
) -> Result<Replay> {
    let scanned = scan(dev, sb, master_key)?;
    let newest = scanned
        .iter()
        .map(|(j, _)| j)
        .rev()
        .find(|j| j.flush)
        .ok_or_else(|| Error::Corrupt("the journal holds no flush entry".into()))?;
    let (from, to) = (newest.last_seq, newest.seq);
    // Damage inside the window is damage to what recovery applies, and is
    // refused. An entry older than the window is a stale write the ring has
    // not overwritten yet, and one newer than its last flush was never
    // committed: recovery reads neither, and the reference replays such a
    // journal without looking inside them (#165).
    let mut entries = Vec::with_capacity(scanned.len());
    for (j, damage) in scanned {
        if let Some(e) = damage {
            if (from..=to).contains(&j.seq) {
                return Err(e);
            }
        }
        entries.push(j);
    }
    // Every entry in the window must be there: a gap means lost updates.
    for seq in from..=to {
        if !entries.iter().any(|j| j.seq == seq) {
            return Err(Error::Corrupt(format!(
                "journal entry {seq} is missing from the replay window {from}..={to}"
            )));
        }
    }
    let mut out = Replay {
        seq: to,
        ..Replay::default()
    };
    for j in entries.iter().filter(|j| j.seq >= from && j.seq <= to) {
        for e in &j.entries {
            match e.entry_type {
                // A blacklist carried by the journal applies to the bsets
                // this replay reads, and its payload has never been seen
                // (no fixture's journal holds one): refused, not guessed.
                entry_type::BLACKLIST | entry_type::BLACKLIST_V2 => {
                    return Err(Error::Unsupported(format!(
                        "journal entry {} carries a blacklist entry (type {}), whose layout \
                         is not known to this reader",
                        j.seq, e.entry_type
                    )));
                }
                entry_type::BTREE_KEYS => {
                    out.keys
                        .entry((e.btree_id, e.level))
                        .or_default()
                        .extend(e.keys.iter().cloned());
                }
                entry_type::BTREE_ROOT if j.seq == to => {
                    if let Some(k) = e.keys.first() {
                        out.roots.push((e.btree_id, e.level, k.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    if out.roots.is_empty() {
        return Err(Error::Corrupt(format!(
            "journal entry {to} records no btree roots"
        )));
    }
    Ok(out)
}
