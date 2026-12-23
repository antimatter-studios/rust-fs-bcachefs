//! How many nodes the btrees a create fills have, so a test that says nodes
//! split fails when none does (#945).

use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;
use std::path::Path;

/// The name of file `i` of a run that has to split nodes: 200 bytes, so that
/// a 64 KiB dirents node fills after a few hundred creates. With six-byte
/// names it took between 800 and 1000 on `write-study/base.img` (#945).
pub fn long_name(prefix: &str, i: usize) -> String {
    format!("{prefix}{i:05}{}", "x".repeat(195 - prefix.len()))
}

/// The nodes of btree `id`; none when it has no root.
pub fn nodes(img: &Path, id: u8) -> u64 {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    // The roots and nodes of an image shut down cleanly need no replay.
    assert!(sb.is_clean(), "{} is not shut down cleanly", img.display());
    btree::node_counts(&dev, &sb, id, None)
        .unwrap()
        .map_or(0, |(nodes, _)| nodes)
}

/// The nodes of the two btrees every create adds a key to.
pub struct NodeCounts {
    inodes: u64,
    dirents: u64,
}

impl NodeCounts {
    /// Counted on an image whose nodes are 64 KiB, the size the tests' names
    /// and operation counts are for: another size fails here, by name.
    pub fn of(img: &Path) -> Self {
        let sb = Superblock::read(&FileDevice::open(img).unwrap()).unwrap();
        assert_eq!(
            sb.btree_node_size() / 2,
            64,
            "{}: the nodes are not the 64 KiB this test is written for",
            img.display()
        );
        Self {
            inodes: nodes(img, btree_id::INODES),
            dirents: nodes(img, btree_id::DIRENTS),
        }
    }

    /// A node of each btree split since `self` was counted: a btree that has
    /// a root gains a node only when one of its nodes splits.
    pub fn assert_split(&self, img: &Path, what: &str) {
        let now = Self::of(img);
        assert!(
            now.inodes > self.inodes && now.dirents > self.dirents,
            "{what}: a node of each btree has to split, and the inodes btree went from {} to {} \
             nodes and the dirents btree from {} to {}, of 64 KiB each",
            self.inodes,
            now.inodes,
            self.dirents,
            now.dirents,
        );
    }
}
