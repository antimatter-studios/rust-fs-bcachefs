//! Which bytes of a btree node a checksum covers, read from the node's own
//! headers (#961). A node is a run of records, each with a checksum over the
//! bytes from its 16th to the end of its keys; from there to the next block
//! is padding that nothing covers. A test that damages a node picks its byte
//! here: where the keys start is the formatter's choice, and the newest
//! reference gives every node a first record with none.
//!
//! The layout is docs/clean-room.md's ("Btree nodes"). Every field read here
//! is in the clear in an encrypted node too.

use std::ops::Range;

/// The first record's bset, after the node's header, and a later record's,
/// after its checksum.
const FIRST_BSET: usize = 136;
const CSUM: usize = 16;
const BSET_HEADER: usize = 24;

/// One record of a node, as byte ranges within the node.
pub struct Record {
    /// What the record's checksum, or its MAC, is computed over.
    pub covered: Range<usize>,
    /// The record's keys, the end of `covered`; empty when it holds none.
    pub keys: Range<usize>,
}

/// The records of the node whose bytes are `b`, on a filesystem of
/// `block_bytes` blocks: every one that carries the node's sequence number.
pub fn records(b: &[u8], block_bytes: usize) -> Vec<Record> {
    let seq = &b[FIRST_BSET..FIRST_BSET + 8];
    let mut out = Vec::new();
    let (mut start, mut bset) = (0, FIRST_BSET);
    while bset + BSET_HEADER <= b.len() && &b[bset..bset + 8] == seq {
        let keys = bset + BSET_HEADER;
        let u64s = u16::from_le_bytes([b[bset + 22], b[bset + 23]]) as usize;
        let end = keys + u64s * 8;
        assert!(end <= b.len(), "the record at byte {start} ends at {end}");
        out.push(Record {
            covered: start + CSUM..end,
            keys: keys..end,
        });
        start = end.div_ceil(block_bytes) * block_bytes;
        bset = start + CSUM;
    }
    out
}

/// A byte in the middle of the keys of the first record that holds any, or
/// `None` when no record of the node does.
pub fn key_byte(b: &[u8], block_bytes: usize) -> Option<usize> {
    records(b, block_bytes)
        .into_iter()
        .find(|r| !r.keys.is_empty())
        .map(|r| r.keys.start + r.keys.len() / 2)
}
