//! The dirent that names a subvolume's root directory, and the one fixture
//! subvolume whose dirent a guest test changes (#922).

use std::path::Path;

use fs_bcachefs::bkey::{Bkey, Bpos};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

/// Every dirent of `image`.
pub fn dirents(image: &Path) -> Vec<Bkey> {
    let device = FileDevice::open(image).unwrap();
    let superblock = Superblock::read(&device).unwrap();
    btree::walk(&device, &superblock, btree_id::DIRENTS).unwrap()
}

/// The one dirent of `dirents` that names subvolume `child` in subvolume
/// `parent`, or what was found instead.
pub fn naming(dirents: &[Bkey], child: u32, parent: u32) -> Result<Bkey, String> {
    let at = Bpos {
        inode: 4096,
        offset: 4_964_636_918_553_885_253,
        snapshot: 4_294_967_293,
    };
    dirents
        .iter()
        .find(|k| k.pos == at)
        .cloned()
        .ok_or_else(|| format!("no dirent names subvolume {child} in subvolume {parent}"))
}
