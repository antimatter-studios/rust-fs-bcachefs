//! Every field of every inode (#81): the varints after `dev` hold per-inode
//! options, and bits 32..35 of the flags word are copied by the writer
//! unread. The write study tries to set options through the reference
//! mount (`options`) and its offline key editor (`kvdb-options`), and
//! records that both refuse (scripts/guest-write-study.sh); every inode of
//! every dumped image is decoded here and compared, field by field, with
//! the reference lister's `bi_<name>=value` lines.

use crate::common;

use std::collections::BTreeMap;

use common::{fixture, read_text};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::inode::{InodeV3Raw, FIELD_NAMES, OPTION_FIELDS};
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

/// Every `<image>.inodes.txt` beside a clean `<image>.img`.
fn dumps() -> Vec<String> {
    let mut out = Vec::new();
    for sub in ["", "write-study/"] {
        for e in std::fs::read_dir(fixture(sub)).unwrap() {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".inodes.txt") else {
                continue;
            };
            let img = common::fixtures_dir().join(format!("{sub}{stem}.img"));
            if img.exists()
                && Superblock::read(&FileDevice::open(&img).unwrap())
                    .is_ok_and(|sb| sb.btree_roots().is_ok())
            {
                out.push(format!("{sub}{stem}"));
            }
        }
    }
    out.sort();
    out
}

/// `inode -> (field -> value)` as the lister printed it.
fn lister(image: &str) -> BTreeMap<u64, BTreeMap<String, u64>> {
    let mut out: BTreeMap<u64, BTreeMap<String, u64>> = BTreeMap::new();
    let mut ino = None;
    for l in read_text(&format!("{image}.inodes.txt")).lines() {
        if l.starts_with("u64s ") {
            ino = (l.split_whitespace().nth(3) == Some("inode_v3"))
                .then(|| l.split_whitespace().nth(4))
                .flatten()
                .and_then(|p| p.split(':').nth(1))
                .and_then(|n| n.parse().ok());
        } else if let (Some(i), Some((k, v))) = (ino, l.trim().split_once('=')) {
            if let (Some(name), Ok(v)) = (k.strip_prefix("bi_"), v.parse()) {
                out.entry(i).or_default().insert(name.to_string(), v);
            } else if k == "flags" {
                // `(15300000)`, or with the names of the set flags first:
                // `has_case_insensitive(15300400)` (the casefold set).
                let hex = v.rsplit('(').next().unwrap().trim_end_matches(')');
                let f = u64::from_str_radix(hex, 16).unwrap();
                out.entry(i).or_default().insert("flags".into(), f);
            }
        }
    }
    out
}

/// `inode -> decoded value` from this crate.
fn ours(image: &str) -> BTreeMap<u64, InodeV3Raw> {
    let dev = FileDevice::open(fixture(&format!("{image}.img"))).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    btree::walk(&dev, &sb, btree_id::INODES)
        .unwrap()
        .into_iter()
        .filter(|k| k.key_type == fs_bcachefs::bkey::key_type::INODE_V3)
        .map(|k| (k.pos.offset, InodeV3Raw::parse(&k.value).unwrap()))
        .collect()
}

/// OBSERVED (#963): the newest reference mount takes every per-inode
/// option. The options image holds inodes with them set, and every option
/// field this crate decodes agrees with the lister's `bi_<name>=value`.
#[test]
fn the_reference_mount_takes_per_inode_options() {
    let image = "write-study/options";
    let theirs = lister(image);
    let ours = ours(image);
    let mut with_options = 0;
    for (ino, raw) in &ours {
        let fields = &theirs[ino];
        for name in FIELD_NAMES {
            let v = raw.field(name).unwrap();
            assert_eq!(
                Some(&v),
                fields.get(*name),
                "{image} inode {ino}: bi_{name}"
            );
        }
        if OPTION_FIELDS
            .iter()
            .any(|name| raw.field(name).is_some_and(|v| v != 0))
        {
            with_options += 1;
        }
    }
    assert!(
        with_options > 0,
        "the options image holds no inode with a per-inode option"
    );
}

/// OBSERVED: the reference tool's offline key editor edits an inode only up
/// to its fixed header: asked for `bi_compression` it refuses, exit 1,
/// saying `InodeUnpacked has no field 'bi_compression'` (#963).
#[test]
fn the_reference_offline_editor_cannot_set_per_inode_options_either() {
    let text = read_text("write-study/kvdb-options.txt");
    let update = text
        .split("## update inodes ")
        .nth(1)
        .unwrap_or_else(|| panic!("kvdb-options.txt has no update step:\n{text}"));
    assert!(
        update.contains("InodeUnpacked has no field 'bi_compression'"),
        "kvdb-options.txt:\n{text}"
    );
    assert!(
        update.lines().any(|l| l.trim() == "exit 1"),
        "the editor did not refuse with exit 1:\n{text}"
    );
}

#[test]
fn every_varint_field_decodes_as_the_lister_prints_it() {
    let mut nonzero = 0;
    for image in dumps() {
        let theirs = lister(&image);
        for (ino, raw) in ours(&image) {
            let fields = &theirs[&ino];
            for name in FIELD_NAMES {
                let v = raw.field(name).unwrap();
                assert_eq!(
                    Some(&v),
                    fields.get(*name),
                    "{image} inode {ino}: bi_{name}"
                );
                nonzero += usize::from(v != 0);
            }
        }
    }
    assert!(nonzero >= 1000, "only {nonzero} non-zero fields compared");
}

/// OBSERVED: bits 32..35 of the flags word are 3 in every inode of every
/// image (open question 12). Since 1.40 the lister prints only bits 0..24;
/// bits 24..31 hold the number of varint fields that follow, checked here
/// against the decoder (#963).
#[test]
fn flag_bits_32_to_35_are_3_in_every_inode() {
    let mut other = Vec::new();
    for image in dumps() {
        let theirs = lister(&image);
        for (ino, raw) in ours(&image) {
            assert_eq!(
                raw.flags & 0x00ff_ffff,
                theirs[&ino]["flags"],
                "{image} inode {ino}: the flag bits the lister prints"
            );
            let stored = ((raw.flags >> 24) & 0xff) as usize;
            assert_eq!(
                raw.varints.len(),
                stored + stored.min(4),
                "{image} inode {ino}: the varint fields decoded against the stored count"
            );
            if (raw.flags >> 32) & 0xf != 3 {
                other.push(format!("{image} inode {ino}: flags {:#x}", raw.flags));
            }
        }
    }
    assert!(other.is_empty(), "{}", other.join("\n"));
}
