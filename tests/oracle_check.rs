//! The checker (fsck.bcachefs) on every fixture, and on copies of them
//! damaged in ways the reference checker also catches (tests/check_oracle.rs
//! holds the reference to that, in the guest).

use crate::common;

use std::path::Path;

use common::{fixture, SETS};
use fs_bcachefs::bkey::{self, BkeyFormat};
use fs_bcachefs::btree::{btree_id, NodePtr};
use fs_bcachefs::check::check;
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

#[test]
fn every_fixture_is_clean() {
    for set in SETS.iter().chain(&["aged-unclean"]) {
        let dev = FileDevice::open(fixture(&format!("{set}.img"))).unwrap();
        let r = check(&dev).unwrap_or_else(|e| panic!("{set}: {e}"));
        assert!(r.clean(), "{set}: {:?}", r.problems);
        assert!(
            r.inodes > 300 && r.dirents > 300 && r.extents > 300,
            "{set}: {r:?}"
        );
    }
}

/// No false positive (#380): every image the reference made and left clean,
/// the write study's among them, agrees with its buckets' counters. The
/// images this checker refuses, or does not judge, are counted to show that
/// the check ran over the others.
#[test]
fn every_reference_made_image_agrees_with_its_bucket_counters() {
    let mut images = Vec::new();
    for dir in [
        common::fixtures_dir(),
        common::fixtures_dir().join("write-study"),
    ] {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "img") {
                images.push(path);
            }
        }
    }
    let mut judged = 0;
    for image in &images {
        let dev = FileDevice::open(image).unwrap();
        let Ok(report) = check(&dev) else { continue };
        judged += 1;
        let wrong: Vec<_> = report
            .problems
            .iter()
            .filter(|p| {
                matches!(
                    p.kind,
                    "alloc_key_dirty_sectors_wrong"
                        | "alloc_key_cached_sectors_wrong"
                        | "alloc_stripe_sectors_wrong"
                )
            })
            .collect();
        assert!(wrong.is_empty(), "{}: {wrong:?}", image.display());
    }
    assert!(
        judged >= 50,
        "only {judged} of {} images judged",
        images.len()
    );
}

/// A damaged copy of a fixture in a scratch directory it owns.
pub fn damaged(
    set: &str,
    what: &str,
    damage: impl FnOnce(&mut Vec<u8>, &Superblock),
) -> common::ScratchImage {
    let mut b = std::fs::read(fixture(&format!("{set}.img"))).unwrap();
    let sb = Superblock::read(&FileDevice::open(fixture(&format!("{set}.img"))).unwrap()).unwrap();
    damage(&mut b, &sb);
    let p = common::ScratchDir::new(&format!("check-{set}-{what}"))
        .into_image(format!("{set}-{what}.img"));
    common::plant::write_sparse(&b, &p);
    p
}

/// The byte offset of btree `id`'s root node.
pub fn root_node_at(sb: &Superblock, id: u8) -> u64 {
    let r = sb
        .btree_roots()
        .unwrap()
        .into_iter()
        .find(|r| r.btree_id == id)
        .unwrap();
    let k = bkey::decode(
        &r.key,
        &BkeyFormat {
            key_u64s: 5,
            nr_fields: 6,
            bits: [0; 6],
            field_offset: [0; 6],
        },
    )
    .unwrap();
    NodePtr::from_key(&k).unwrap().ptrs[0].offset * 512
}

fn kinds(p: &Path) -> Vec<&'static str> {
    let r = check(&FileDevice::open(p).unwrap()).unwrap();
    r.problems.iter().map(|p| p.kind).collect()
}

#[test]
fn a_damaged_btree_node_is_found() {
    let p = damaged("default", "dirents-node", |b, sb| {
        let at = root_node_at(sb, btree_id::DIRENTS) as usize;
        // Inside the node header, which the first bset's checksum covers;
        // the reference names it too (tests/check_oracle.rs).
        b[at + 40] ^= 0xff;
    });
    assert!(kinds(&p).contains(&"btree_node"), "{:?}", kinds(&p));
}

#[test]
fn damaged_file_data_is_found() {
    let p = damaged("default", "data", |b, sb| {
        let dev = FileDevice::open(fixture("default.img")).unwrap();
        let fs = fs_bcachefs::Filesystem::open(dev).unwrap();
        let ino = fs.lookup("/big/random.bin").unwrap();
        let _ = sb;
        let e = fs_bcachefs::btree::walk(
            &FileDevice::open(fixture("default.img")).unwrap(),
            fs.superblock(),
            btree_id::EXTENTS,
        )
        .unwrap()
        .into_iter()
        .find(|k| k.pos.inode == ino)
        .unwrap();
        let e = fs_bcachefs::extent::DataExtent::from_key(&e).unwrap();
        b[(e.ptr.offset * 512 + 100) as usize] ^= 0xff;
    });
    assert!(kinds(&p).contains(&"extent_data"), "{:?}", kinds(&p));
}

/// A damaged primary no longer stops the check: the copy at 2056 is read
/// instead, the dead copy is reported, and the rest of the filesystem is
/// still checked (and clean).
#[test]
fn a_damaged_superblock_is_found() {
    let p = damaged("default", "superblock", |b, _| b[4096 + 0x48] ^= 0xff);
    assert_eq!(kinds(&p), vec!["superblock_copy"], "{:?}", &*p);
}

/// With every copy damaged there is nothing to check from, and the report
/// says so instead of the checker failing outright.
#[test]
fn a_superblock_with_no_readable_copy_is_reported() {
    let p = damaged("default", "superblock-all", |b, sb| {
        for &sector in &sb.layout.sb_offsets {
            b[(sector * 512) as usize + 0x48] ^= 0xff;
        }
    });
    assert_eq!(kinds(&p), vec!["superblock"], "{:?}", &*p);
}

/// Every image the reference kernel module wrote, and the reference checker
/// then passed, is clean here too (#139): a subvolume and its snapshot,
/// reflinked files, reused buckets, and a root subvolume that was
/// snapshotted. A key in a snapshot is judged by what that snapshot sees,
/// and a reflink by the indirect extent it points into, not named and
/// passed over.
#[test]
fn every_image_the_reference_kernel_module_made_is_clean() {
    let rec = common::read_text("kernel.txt");
    for (img, fsck) in [
        ("kernel", "fsck"),
        ("kernel-reuse", "reuse-fsck"),
        ("kernel-rootsnap", "rootsnap-fsck"),
    ] {
        assert!(
            rec.lines().any(|l| l == format!("{fsck}: clean")),
            "the reference checker did not pass {img}.img, so this proves nothing:\n{rec}"
        );
        let r = check(&FileDevice::open(fixture(&format!("{img}.img"))).unwrap())
            .unwrap_or_else(|e| panic!("{img}: {e}"));
        assert!(r.clean(), "{img}: {:?}", r.problems);
    }
}
