//! The dirent that names a subvolume's root directory, and the one fixture
//! subvolume whose dirent a guest test changes (#922).

use std::path::Path;

use fs_bcachefs::bkey::Bkey;
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::inode::Dirent;
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

/// Every dirent of `image`.
pub fn dirents(image: &Path) -> Vec<Bkey> {
    let device = FileDevice::open(image).unwrap();
    let superblock = Superblock::read(&device).unwrap();
    btree::walk(&device, &superblock, btree_id::DIRENTS).unwrap()
}

/// The dirent type of a subvolume (docs/clean-room.md: type 16, `subvol`).
const DT_SUBVOL: u8 = 16;

/// The one dirent of `dirents` that names subvolume `child` in subvolume
/// `parent`, or what was found instead. It is looked up by its value, because
/// its offset is a hash that differs from one fixtures build to the next.
pub fn naming(dirents: &[Bkey], child: u32, parent: u32) -> Result<Bkey, String> {
    let names = u64::from(parent) << 32 | u64::from(child);
    let found: Vec<&Bkey> = dirents
        .iter()
        .filter(|k| Dirent::from_key(k).is_ok_and(|d| d.d_type == DT_SUBVOL && d.inum == names))
        .collect();
    match found[..] {
        [one] => Ok(one.clone()),
        [] => Err(format!(
            "no dirent names subvolume {child} in subvolume {parent}"
        )),
        _ => Err(format!(
            "{} dirents name subvolume {child} in subvolume {parent}: {}",
            found.len(),
            found
                .iter()
                .map(|k| k.pos.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}
