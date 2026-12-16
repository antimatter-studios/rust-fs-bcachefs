//! An alloc_v4 key whose stripe refcount alone is changed (#880): one
//! bucket of each data type a reference-made fixture holds, so the
//! reference checker's verdict can be read for each, field by field.
//!
//! The stripe refcount is the low half of the value's sixth word, bytes
//! 40..44 (docs/clean-room.md, "alloc_v4"); the reference lister prints it
//! as `stripe_refcount`.

use super::{copy_sparse, fixture, ScratchDir, ScratchImage};
use fs_bcachefs::bkey::{key_type, Bpos};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::superblock::Superblock;
use fs_bcachefs::write::Writer;
use fs_core::FileDevice;

const ALLOC_DATA_TYPE: usize = 14;
const ALLOC_STRIPE_REFCOUNT: usize = 40;

/// The data types this probes, as the reference lister names them. A
/// bucket with dirty sectors is `user`; `free` is a bucket nothing holds.
pub const DATA_TYPES: &[(u8, &str)] = &[
    (0, "free"),
    (1, "sb"),
    (2, "journal"),
    (3, "btree"),
    (4, "user"),
    (9, "need_discard"),
];

/// One changed copy: what it is, and the bucket it changed.
pub struct Planted {
    pub image: ScratchImage,
    pub what: String,
    pub bucket: Bpos,
}

/// For each of [`DATA_TYPES`] that `set.img` has an alloc_v4 key of, a copy
/// whose first such key has stripe refcount `refcount` and nothing else
/// changed.
pub fn plant_all(set: &str, refcount: u32) -> Vec<Planted> {
    let source = fixture(&format!("{set}.img"));
    let device = FileDevice::open(&source).unwrap();
    let superblock = Superblock::read(&device).unwrap();
    let alloc = btree::walk(&device, &superblock, btree_id::ALLOC).unwrap();
    drop(device);
    let mut planted = Vec::new();
    for &(data_type, name) in DATA_TYPES {
        let Some(original) = alloc.iter().find(|k| {
            k.key_type == key_type::ALLOC_V4
                && k.value.len() >= ALLOC_STRIPE_REFCOUNT + 4
                && k.value[ALLOC_DATA_TYPE] == data_type
        }) else {
            continue;
        };
        let what = format!(
            "{set} {name} bucket {} stripe_refcount {refcount}",
            original.pos
        );
        let image = ScratchDir::new("stripe-refcount").into_image(format!("{set}-{name}.img"));
        copy_sparse(&source, &image);
        let mut key = original.clone();
        key.value[ALLOC_STRIPE_REFCOUNT..ALLOC_STRIPE_REFCOUNT + 4]
            .copy_from_slice(&refcount.to_le_bytes());
        let mut writer = Writer::open(FileDevice::open_rw(&image).unwrap()).unwrap();
        writer.insert(btree_id::ALLOC, vec![key]).unwrap();
        drop(writer);
        planted.push(Planted {
            image,
            what,
            bucket: original.pos,
        });
    }
    planted
}
