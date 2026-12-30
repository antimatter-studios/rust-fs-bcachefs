//! A subvolume's root inode that names another subvolume in `bi_subvol`,
//! against the reference checker, INSIDE the harness guest only
//! (`chore test:vm`); anywhere else it fails naming that. Nothing skips (#834).
//!
//! The reference prints `subvol root # has wrong bi_subvol field: got #,
//! should be #` for the subvolume's root inode at the subvolume's own
//! snapshot; the checker names it `subvol_root_wrong_bi_subvol`. A snapshot
//! ancestor of the root inode is an old version, which the reference judges
//! as `old version in snapshot ...` instead. A crash, a hang or an internal
//! fault of the reference stays private.

#![cfg(feature = "write")]

use crate::common;

use std::path::Path;

use common::{copy_sparse, fixture, ScratchDir, ScratchImage};
use fs_bcachefs::bkey::{key_type, Bkey};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::check::check;
use fs_bcachefs::inode::{InodeV3Raw, FIELD_NAMES};
use fs_bcachefs::superblock::Superblock;
use fs_bcachefs::write::Writer;
use fs_core::FileDevice;

const SETS: [&str; 4] = ["default", "aged", "kernel", "kernel-rootsnap"];
const SUBVOLUMES: u8 = 8;
const KEY_SUBVOLUME: u8 = 21;
const KIND: &str = "subvol_root_wrong_bi_subvol";
const REFERENCE_SAYS: &str = "has wrong bi_subvol field";

fn keys(image: &Path, id: u8) -> Vec<Bkey> {
    let device = FileDevice::open(image).unwrap();
    let superblock = Superblock::read(&device).unwrap();
    btree::walk(&device, &superblock, id).unwrap()
}

fn reference(image: &Path) -> (i32, String) {
    let out = common::reference_runs::output(&["fsck", "-n"], image);
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    let faulted = ["BUG", "ssertion", "acktrace", "Call Trace", "panicked at"]
        .iter()
        .any(|fault| text.contains(fault));
    let status = out.status.code();
    assert!(
        matches!(status, Some(0 | 1 | 9 | 12 | 13)) && !faulted,
        "reference fault: 1; no case details retained"
    );
    (status.unwrap(), text)
}

fn kinds(image: &Path) -> Vec<&'static str> {
    check(&FileDevice::open(image).unwrap())
        .unwrap()
        .problems
        .iter()
        .map(|problem| problem.kind)
        .collect()
}

/// A private copy of `set` whose subvolume 1 root inode has `bi_subvol` of `value`.
fn image_with_root_subvol(set: &str, value: u64) -> ScratchImage {
    let image = ScratchDir::new("subvol-root").into_image("changed.img");
    copy_sparse(fixture(&format!("{set}.img")), &image);
    let (root, snap) = keys(&image, SUBVOLUMES)
        .into_iter()
        .find(|k| k.key_type == KEY_SUBVOLUME && k.pos.offset == 1)
        .map(|k| {
            let root = u64::from_le_bytes(k.value[8..16].try_into().unwrap());
            let snap = (u64::from_le_bytes(k.value[0..8].try_into().unwrap()) >> 32) as u32;
            (root, snap)
        })
        .unwrap_or_else(|| panic!("{set} has no subvolume 1"));
    let key = keys(&image, btree_id::INODES)
        .into_iter()
        .find(|k| {
            k.pos.inode == 0
                && k.pos.offset == root
                && k.pos.snapshot == snap
                && k.key_type == key_type::INODE_V3
        })
        .unwrap_or_else(|| {
            panic!("{set} has no root inode {root} at subvolume 1's snapshot {snap}")
        });
    let mut raw = InodeV3Raw::parse(&key.value).unwrap();
    let at = 8 + FIELD_NAMES.iter().position(|&n| n == "subvol").unwrap();
    assert!(raw.varints.len() > at, "the inode stores no subvol");
    raw.varints[at] = value;
    let changed = Bkey {
        value: raw.encode(),
        ..key
    };
    let mut writer = Writer::open(FileDevice::open_rw(&image).unwrap()).unwrap();
    writer.insert(btree_id::INODES, vec![changed]).unwrap();
    drop(writer);
    image
}

#[test]
fn both_checkers_name_a_subvolume_root_with_another_bi_subvol() {
    for set in SETS {
        for wrong in [0, 2, 4000] {
            let image = image_with_root_subvol(set, wrong);
            let (status, text) = reference(&image);
            assert_eq!(status, 1, "{set} {wrong}: {text}");
            assert!(text.contains(REFERENCE_SAYS), "{set} {wrong}: {text}");
            let kinds = kinds(&image);
            assert!(kinds.contains(&KIND), "{set} {wrong}: {kinds:?}");
        }
    }
}

#[test]
fn both_checkers_accept_the_subvolume_root_as_made() {
    for set in SETS {
        let image = image_with_root_subvol(set, 1);
        let (status, text) = reference(&image);
        assert_eq!(status, 0, "{set}: {text}");
        assert!(!kinds(&image).contains(&KIND), "{set}");
    }
}
