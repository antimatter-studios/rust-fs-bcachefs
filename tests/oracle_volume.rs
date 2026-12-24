//! The shared-layer volume (`fs_bcachefs::volume::Volume`) on the paths the
//! conformance helpers do not take: a salvage-only open, refused encrypted
//! and multi-device volumes, the probe of damaged and blank devices, health
//! findings, and the errors a wrong node kind or an out-of-range read gives.
//! Each case runs on a reference-formatter fixture or a copy damaged here.

use crate::common;

use common::{fixture, node_records, ImageFile, ScratchDir};
use fs_bcachefs::volume::{Volume, FORMAT};
use fs_bcachefs::Error;
use fs_core::layers::file::{FileAPI, NodeKind};
use fs_core::layers::primitive::{PrimitiveAPI, StructureRole};
use fs_core::layers::salvage::{DamageKind, Integrity, Severity};
use fs_core::layers::volume::{ApiError, HealthState, OpenVolume, Recognition, VolumeAPI};
use fs_core::FileDevice;

fn open(path: impl AsRef<std::path::Path>) -> FileDevice {
    FileDevice::open(path.as_ref()).unwrap()
}

/// A private copy of `name` that keeps its scratch directory alive.
fn copy(name: &str, tag: &str) -> common::ScratchImage {
    let img = ScratchDir::new(tag).into_image(name);
    common::copy_sparse(fixture(name), &img);
    img
}

/// The sectors of every superblock copy the survey found.
fn copy_sectors(path: &std::path::Path) -> Vec<u64> {
    let v = Volume::open(open(path)).unwrap();
    v.superblock_survey()
        .copies
        .iter()
        .map(|c| c.sector)
        .collect()
}

/// Flip a byte inside the superblock at `sector`, past the header fields a
/// parse needs and under its checksum (the label), so the copy parses and
/// fails its checksum.
fn break_checksum(img: &ImageFile, sector: u64) {
    img.xor(sector * 512 + 80, 0x5a);
}

#[test]
fn a_strict_open_answers_the_volume_and_primitive_layers() {
    let v = Volume::open(open(fixture("default.img"))).unwrap();
    assert_eq!(v.format(), FORMAT);
    assert!(v.filesystem().is_some());
    assert!(v.support().unwrap().files);

    let g = v.geometry().unwrap();
    assert_eq!(g.sector_size, 512);
    assert!(g.allocation_unit >= 512 && g.allocation_units > 0);
    assert_eq!(g.declared_bytes, g.allocation_units * g.allocation_unit);
    assert!(g.declared_bytes <= v.size_bytes());
    assert!(g.serial.is_some());

    let copies = v.superblocks().unwrap();
    assert!(copies.len() >= 2, "{} superblock copies", copies.len());
    assert_eq!(copies[0].location.offset, 8 * 512);
    assert!(copies
        .iter()
        .all(|c| c.integrity == Integrity::Verified && c.superblock.is_some()));
    assert_eq!(
        v.superblock().unwrap().seq,
        copies[0].superblock.as_ref().unwrap().seq
    );

    let structures = v.structures().unwrap();
    for role in [
        StructureRole::Superblock,
        StructureRole::Journal,
        StructureRole::RecordTable,
    ] {
        assert!(
            structures.iter().any(|s| s.role == role),
            "no {role:?} structure in {structures:?}"
        );
    }
    assert!(structures
        .iter()
        .all(|s| s.location.end().is_some_and(|e| e <= v.size_bytes())));
    assert!(structures.iter().any(|s| s.name == "superblock layout"));
    assert!(structures
        .iter()
        .any(|s| s.name.starts_with("btree root: ")));
    assert!(v.adapter().is_ok());
    assert_eq!(v.source().size_bytes(), v.size_bytes());

    let health = v.health().unwrap();
    assert_eq!(health.state, HealthState::Clean, "{:?}", health.findings);
    assert!(health.findings.is_empty());

    let mut head = [0u8; 16];
    v.read_volume_bytes(8 * 512, &mut head).unwrap();
    let mut past = [0u8; 2];
    match v.read_volume_bytes(v.size_bytes() - 1, &mut past) {
        Err(Error::Corrupt(m)) => assert!(m.contains("outside"), "{m}"),
        other => panic!("a read past the end gave {other:?}"),
    }
}

#[test]
fn the_file_layer_refuses_the_wrong_node_kind() {
    let v = Volume::open(open(fixture("default.img"))).unwrap();
    let root = v.root().unwrap();
    let listing = v.read_dir(&root).unwrap();
    assert!(!listing.is_empty());
    // A second listing comes from the cache and is the same.
    assert_eq!(v.read_dir(&root).unwrap().len(), listing.len());
    let meta = v.metadata(&root).unwrap();
    assert_eq!(meta.kind, NodeKind::Directory);
    assert!(meta.modified.is_some() && meta.accessed.is_some() && meta.links.is_some());

    let file = v.lookup("/dir/notes.md").unwrap();
    let link = v.lookup("/dir/link-to-b").unwrap();
    assert_eq!(v.metadata(&file).unwrap().kind, NodeKind::File);
    assert_eq!(v.metadata(&link).unwrap().kind, NodeKind::Symlink);
    assert!(!v.read_link(&link).unwrap().is_empty());

    let mut buf = [0u8; 8];
    assert!(v.read_at(&file, 0, &mut buf).unwrap() > 0);
    assert!(
        v.read_dir(&file).is_err(),
        "a file was listed as a directory"
    );
    assert!(
        v.read_at(&root, 0, &mut buf).is_err(),
        "a directory was read as a file"
    );
    assert!(
        matches!(v.read_link(&file), Err(Error::Unsupported(_))),
        "a regular file was read as a symbolic link"
    );
    assert!(matches!(
        v.lookup("/no-such-entry-here"),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn a_salvage_open_has_no_namespace() {
    let v = Volume::open_for_salvage(open(fixture("default.img"))).unwrap();
    assert!(v.filesystem().is_none());
    assert!(!v.support().unwrap().files);
    assert!(v.bcachefs_salvage().native().is_some());
    for r in [v.root().map(|_| ()), v.lookup("/dir").map(|_| ())] {
        match r {
            Err(Error::Unsupported(m)) => assert!(m.contains("salvage"), "{m}"),
            other => panic!("a salvage open answered the file layer: {other:?}"),
        }
    }
    assert!(!v.structures().unwrap().is_empty());
    assert_eq!(v.health().unwrap().state, HealthState::Clean);
}

#[test]
fn encrypted_and_multi_device_volumes_are_refused_by_name() {
    for (set, want) in [
        ("encrypted.img", "encrypted"),
        ("encrypted-passphrase.img", "sealed by a passphrase"),
        ("multi-0.img", "devices"),
    ] {
        for strict in [true, false] {
            let dev = open(fixture(set));
            let r = if strict {
                Volume::open(dev)
            } else {
                Volume::open_for_salvage(dev)
            };
            match r {
                Err(Error::Unsupported(m)) => assert!(m.contains(want), "{set}: {m}"),
                Err(e) => panic!("{set}: refused for another reason: {e}"),
                Ok(_) => panic!("{set}: opened (strict {strict})"),
            }
        }
    }
}

#[test]
fn a_blank_device_is_not_recognised_and_does_not_open() {
    let dir = ScratchDir::new("volume-blank");
    let path = dir.join("blank.img");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(4 << 20)
        .unwrap();
    let probe = Volume::<FileDevice>::probe(&open(&path)).unwrap();
    assert_eq!(probe.recognition, Recognition::No);
    assert_eq!(probe.format, FORMAT);
    assert!(probe.declared_bytes.is_none());
    match Volume::open_for_salvage(open(&path)) {
        Err(Error::Corrupt(m)) => assert!(m.contains("no superblock copy"), "{m}"),
        Err(e) => panic!("refused for another reason: {e}"),
        Ok(_) => panic!("a blank device opened for salvage"),
    }

    let good = Volume::<FileDevice>::probe(&open(fixture("default.img"))).unwrap();
    assert_eq!(good.recognition, Recognition::Yes);
    assert!(good.declared_bytes.is_some_and(|b| b > 0));
}

#[test]
fn a_broken_primary_degrades_health_and_the_copies_say_which() {
    let img = copy("default.img", "volume-primary");
    break_checksum(&ImageFile::open(&img), 8);
    assert_eq!(
        Volume::<FileDevice>::probe(&open(&img))
            .unwrap()
            .recognition,
        Recognition::Yes,
        "a valid backup still identifies the volume"
    );
    let v = Volume::open_for_salvage(open(&img)).unwrap();
    let copies = v.superblocks().unwrap();
    assert_eq!(copies[0].integrity, Integrity::Failed);
    assert!(copies[1..]
        .iter()
        .all(|c| c.integrity == Integrity::Verified));
    let health = v.health().unwrap();
    assert_eq!(health.state, HealthState::Degraded, "{:?}", health.findings);
    let f = health
        .findings
        .iter()
        .find(|f| f.structure == "superblock")
        .expect("a superblock finding");
    assert_eq!(f.kind, DamageKind::Checksum);
    assert_eq!(f.severity, Severity::Warning);
    assert_eq!(f.location.offset, 8 * 512);
}

#[test]
fn with_every_copy_broken_the_volume_is_damaged_but_salvageable() {
    let img = copy("default.img", "volume-all-copies");
    let sectors = copy_sectors(&img);
    let file = ImageFile::open(&img);
    for &s in &sectors {
        break_checksum(&file, s);
    }
    let probe = Volume::<FileDevice>::probe(&open(&img)).unwrap();
    assert_eq!(probe.recognition, Recognition::Damaged, "{}", probe.detail);
    assert!(Volume::open(open(&img)).is_err(), "strict open accepted it");

    let v = Volume::open_for_salvage(open(&img)).unwrap();
    assert!(v.superblock_survey().superblock.is_none());
    let health = v.health().unwrap();
    assert_eq!(health.state, HealthState::Damaged, "{:?}", health.findings);
    let broken: Vec<_> = health
        .findings
        .iter()
        .filter(|f| f.structure == "superblock")
        .collect();
    assert_eq!(broken.len(), sectors.len());
    assert!(broken
        .iter()
        .all(|f| f.kind == DamageKind::Checksum && f.severity == Severity::Error));
    assert!(v
        .structures()
        .unwrap()
        .iter()
        .filter(|s| s.role == StructureRole::Superblock && s.name != "superblock layout")
        .all(|s| s.integrity == Integrity::Failed));
}

#[test]
fn an_unclean_volume_needs_recovery() {
    let v = Volume::open_for_salvage(open(fixture("aged-unclean.img"))).unwrap();
    let health = v.health().unwrap();
    assert_eq!(
        health.state,
        HealthState::NeedsRecovery,
        "{:?}",
        health.findings
    );
    assert!(health
        .findings
        .iter()
        .any(|f| f.kind == DamageKind::Recorded && f.detail.contains("journal")));
}

#[test]
fn shared_layer_errors_keep_their_meaning() {
    assert!(matches!(
        Error::from(ApiError::NotFound("/a".into())),
        Error::NotFound(p) if p == "/a"
    ));
    assert!(matches!(
        Error::from(ApiError::Unsupported("x")),
        Error::Unsupported(m) if m == "x"
    ));
    match Error::from(ApiError::Bounds {
        offset: 10,
        length: 4,
        size: 12,
    }) {
        Error::Corrupt(m) => assert_eq!(m, "4 byte(s) at 10 lie outside the 12-byte volume"),
        e => panic!("{e:?}"),
    }
    assert!(matches!(
        Error::from(ApiError::NotADirectory("inode 9".into())),
        Error::Corrupt(m) if m.contains("inode 9")
    ));
}

/// The salvage damage report names each structure broken here, and a sink
/// that stops after the first record ends the report there.
#[test]
fn the_damage_report_names_each_broken_structure_and_stops_when_asked() {
    use fs_bcachefs::primitive::{survey_journal, NodeContext};
    use fs_bcachefs::salvage::{DamageSource, Salvage};
    use std::ops::ControlFlow;

    let img = copy("default.img", "volume-damage-report");
    let file = ImageFile::open(&img);
    let (salvage, journal_entry, leaf, leaf_key) = {
        let dev = open(&img);
        let s = Salvage::open(&dev).unwrap();
        let clean = s.report_damage(&dev, |d| panic!("a fresh fixture reports {d:?}"));
        assert_eq!(clean.reported, 0);
        assert!(!clean.stopped);
        let journal = survey_journal(&dev, s.superblock());
        let entry = journal
            .entries
            .iter()
            .find(|e| e.verdict.is_valid() && e.bytes > 512)
            .expect("a valid journal entry")
            .sector;
        // The leaf's own headers say which of its bytes are keys, and so
        // under a checksum: the first bset may hold none (#961).
        let node = NodeContext::from_superblock(s.superblock());
        let (leaf, key) = s
            .live_nodes()
            .nodes
            .iter()
            .filter(|(_, n)| n.level == 0)
            .find_map(|(&at, _)| {
                let bytes = file.read(at, node.node_bytes);
                Some((at, node_records::key_byte(&bytes, node.block_bytes)?))
            })
            .expect("a live leaf with a key in a checksummed bset");
        (s, entry, leaf, key as u64)
    };

    file.xor(7 * 512, 0xff); // the layout's magic
    break_checksum(&file, 8); // the primary superblock
    file.xor(journal_entry * 512 + 300, 0x5a); // inside a journal entry
    file.xor(leaf + leaf_key, 0x5a); // inside a key of a live leaf

    let dev = open(&img);
    let mut seen = Vec::new();
    let report = salvage.report_damage(&dev, |d| {
        seen.push(d);
        ControlFlow::Continue(())
    });
    assert_eq!(report.reported, seen.len() as u64);
    assert!(!report.stopped);
    for want in [
        DamageSource::SuperblockLayout,
        DamageSource::SuperblockCopy,
        DamageSource::JournalEntry,
        DamageSource::BtreeNode,
    ] {
        assert!(
            seen.iter().any(|d| d.source == want),
            "no {want:?} record in {seen:#?}"
        );
    }
    assert!(seen.iter().any(|d| d.source == DamageSource::BtreeNode
        && d.offset == leaf
        && d.detail.contains("live")));
    assert!(seen
        .iter()
        .any(|d| d.source == DamageSource::SuperblockCopy && d.offset == 8 * 512));

    let mut first = None;
    let stopped = salvage.report_damage(&dev, |d| {
        first = Some(d);
        ControlFlow::Break(())
    });
    assert_eq!(stopped.reported, 1);
    assert!(stopped.stopped);
    assert_eq!(first.unwrap().source, DamageSource::SuperblockLayout);
}
