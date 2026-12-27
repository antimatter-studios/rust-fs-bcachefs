//! rust-fs-core's conformance helpers over this driver's three layers
//! (`fs_bcachefs::volume::Volume`), on the reference formatter's fixtures and
//! on copies damaged here. The expected files are the ones the formatter
//! was fed: each one's bytes are checked against the manifest's SHA-256
//! before they are handed to the helper as expected contents.

use crate::common;

use common::{fixture, manifest};
use fs_bcachefs::bkey::key_type;
use fs_bcachefs::btree::btree_id;
use fs_bcachefs::salvage::adapter::BcachefsSalvage;
use fs_bcachefs::volume::Volume;
use fs_bcachefs::Filesystem;
use fs_core::layers::conformance::salvage::{
    self as deep, DamagedSource, Evidence, Overlay, SourceDriver,
};
use fs_core::layers::conformance::{self, Expected, Limits};
use fs_core::layers::file::FileAPI;
use fs_core::layers::primitive::PrimitiveAPI;
use fs_core::layers::salvage::{
    Candidate, CandidateState, Damage, DamageKind, Extent, Integrity, Parent, SalvageAdapter,
};
use fs_core::layers::volume::OpenVolume;
use fs_core::{BlockRead, FileDevice};
use sha2::{Digest, Sha256};
use std::sync::Arc;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The aged image keeps 27,438 inode keys across its live nodes and the
/// older versions of them: every one is walked.
fn limits() -> Limits {
    Limits {
        max_nodes: 20_000,
        max_depth: 64,
        max_walks: 32_768,
        ..Limits::default()
    }
}

/// What the formatter was fed, as the helper's expectations: every
/// directory, and every file whose bytes this driver reads match the
/// manifest's hash, plus a path that is not there.
fn expected(set: &str, volume: &Volume<FileDevice>) -> Vec<Expected> {
    let mut out = vec![Expected::absent("/no-such-entry-here")];
    for e in manifest(set) {
        if e.path_hex.is_some() {
            continue;
        }
        match e.kind.as_str() {
            "dir" => out.push(Expected::directory(&e.path)),
            "file" => {
                let node = volume.lookup(&e.path).unwrap();
                let mut bytes = Vec::new();
                volume.copy_to(&node, &mut bytes).unwrap();
                assert_eq!(
                    Some(hex(&Sha256::digest(&bytes))),
                    e.sha256,
                    "{set}: {}",
                    e.path
                );
                out.push(Expected::file(&e.path, &bytes));
            }
            _ => {}
        }
    }
    out
}

/// The clean sets the helper walks whole: `large`, 30,001 entries, is past
/// any walk the helper's limits are meant for, and is read by the oracle
/// tier's own tests.
const SETS: &[&str] = &[
    "default", "lz4", "zstd", "gzip", "nocsum", "xxhash", "crc64", "block4k", "aged",
];

#[test]
fn every_clean_set_passes_the_healthy_checks() {
    for set in SETS {
        let t = std::time::Instant::now();
        let volume = Volume::open(FileDevice::open(fixture(&format!("{set}.img"))).unwrap())
            .unwrap_or_else(|e| panic!("{set}: {e}"));
        let expected = expected(set, &volume);
        let mut report = conformance::check_healthy(&volume, &expected, &limits());
        // Every file has a live candidate whose walk's plan rebuilds it
        // byte for byte, compressed and inline runs included.
        report.merge(conformance::check_files_against_candidates(
            &volume,
            &limits(),
        ));
        assert!(report.passed(), "{set}:\n{report}");
        eprintln!("{set}: {:?}", t.elapsed());
    }
}

/// The aged set, which the reference kernel module wrote, brings two of the
/// cases the helpers must see on a reference-made image: one inode under
/// three names (scripts/guest-age.py's `links/`), and inode versions that
/// a later write superseded. Each name passes the file checks with the
/// bytes the module was fed, and the PrimitiveAPI scan that
/// `check_files_against_candidates` walks returns verified candidates that
/// are not live beside the live ones.
#[test]
fn the_aged_set_brings_hard_links_and_superseded_candidates_to_the_helpers() {
    const LINKS: [&str; 3] = [
        "/links/orig.txt",
        "/links/second.txt",
        "/links/sub/third.txt",
    ];
    const BYTES: &[u8] = b"one inode, three names\n";
    let volume = Volume::open(FileDevice::open(fixture("aged.img")).unwrap()).unwrap();
    let listed: std::collections::BTreeSet<String> =
        manifest("aged").into_iter().map(|e| e.path).collect();
    let mut expected = Vec::new();
    for path in LINKS {
        assert!(listed.contains(path), "the aged manifest lists {path}");
        expected.push(Expected::file(path, BYTES));
    }
    let report = conformance::check_files(&volume, &expected, &limits());
    assert!(report.passed(), "hard links:\n{report}");

    let candidates = volume.salvage().unwrap().all_candidates().unwrap();
    let live = candidates
        .iter()
        .filter(|c| c.state == CandidateState::Live)
        .count();
    let superseded = candidates
        .iter()
        .filter(|c| c.state != CandidateState::Live && c.integrity == Integrity::Verified)
        .count();
    assert!(live > 0, "no live candidates");
    assert!(
        superseded > 0,
        "no superseded candidates among {}",
        candidates.len()
    );
    let mut report = conformance::check_files_against_candidates(&volume, &limits());
    report.merge(conformance::check_primitive(&volume, &limits()));
    assert!(report.passed(), "aged candidates:\n{report}");
}

/// The device byte of the stored checksum of a bset in a live inodes leaf
/// that holds inode keys: flipping it fails that bset's checksum and leaves
/// every key as it was.
fn inode_bset_checksum(dev: &dyn BlockRead) -> u64 {
    let s = fs_bcachefs::salvage::Salvage::open(dev).unwrap();
    for (&offset, n) in &s.live_nodes().nodes {
        if n.btree_id != btree_id::INODES || n.level != 0 {
            continue;
        }
        let node = fs_bcachefs::primitive::inspect_node(dev, s.node_context(), offset)
            .unwrap()
            .unwrap();
        if let Some(k) = node
            .keys
            .iter()
            .find(|k| matches!(k.key.key_type, key_type::INODE_V3 | key_type::INODE_V2))
        {
            return offset + node.bsets[k.bset].record_offset as u64;
        }
    }
    panic!("no live inodes leaf holds an inode key")
}

/// The live leaf node of btree `id` at the lowest offset, and the node size.
fn live_leaf(dev: &dyn BlockRead, id: u8) -> (u64, u64) {
    let s = fs_bcachefs::salvage::Salvage::open(dev).unwrap();
    let offset = s
        .live_nodes()
        .nodes
        .iter()
        .find(|(_, n)| n.btree_id == id && n.level == 0)
        .map(|(&o, _)| o)
        .expect("a live leaf");
    (offset, s.node_context().node_bytes as u64)
}

/// The driver as the conformance set sees it: the healthy image is the
/// fixture file, and each damaged case an overlay of its damage on it.
struct Bcachefs;

impl Bcachefs {
    /// Open, then list every directory and read every file from the root.
    fn read_everything(source: &dyn BlockRead) -> Result<(), fs_bcachefs::Error> {
        let fs = Filesystem::open(source)?;
        let mut stack = vec![fs.root()];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(dir) = stack.pop() {
            if !seen.insert((dir.ino, dir.snapshot)) {
                continue;
            }
            for d in fs.readdir_at(dir)? {
                let node = fs.child(dir, &d)?;
                if fs.inode_at(node)?.is_dir() {
                    stack.push(node);
                } else {
                    fs.read_at(node)?;
                }
            }
        }
        Ok(())
    }
}

impl SourceDriver for Bcachefs {
    type Adapter = BcachefsSalvage;
    type StrictError = fs_bcachefs::Error;

    fn salvage(&self, source: &dyn BlockRead) -> BcachefsSalvage {
        BcachefsSalvage::new(source)
    }

    fn strict(&self, source: Arc<dyn BlockRead>) -> Result<(), fs_bcachefs::Error> {
        Self::read_everything(source.as_ref())
    }

    fn healthy(&self) -> Arc<dyn BlockRead> {
        Arc::new(FileDevice::open(fixture("kernel-reuse.img")).unwrap())
    }

    fn damaged(&self, healthy: &Arc<dyn BlockRead>) -> Vec<DamagedSource> {
        let byte = |at: u64| {
            let mut b = [0u8];
            healthy.read_at(at, &mut b).unwrap();
            b[0]
        };
        let over = || Overlay::new(Arc::clone(healthy));
        let checksum = inode_bset_checksum(healthy.as_ref());
        let flipped = byte(checksum) ^ 0x01;
        let (dirents, node_bytes) = live_leaf(healthy.as_ref(), btree_id::DIRENTS);
        let flip = || -> Arc<dyn BlockRead> { Arc::new(over().patch(checksum, vec![flipped])) };
        vec![
            DamagedSource::new(
                "inodes leaf checksum",
                flip(),
                Evidence::Damage(DamageKind::Checksum),
            ),
            DamagedSource::new(
                "inodes leaf keys under a bad checksum",
                flip(),
                Evidence::FailedCandidate,
            ),
            DamagedSource::new(
                "dirents leaf zeroed",
                Arc::new(over().patch(dirents, vec![0u8; node_bytes as usize])),
                Evidence::Damage(DamageKind::Broken),
            ),
            DamagedSource::new(
                "dirents leaf unreadable",
                Arc::clone(healthy),
                Evidence::Damage(DamageKind::Unreadable),
            )
            .unreadable(Extent::new(dirents, 512)),
        ]
    }
}

/// Over the image the kernel module wrote and deleted files in: its older
/// node versions hold deleted inodes, so the deleted-candidate and
/// deleted-extent capabilities are exercised, as the set requires.
#[test]
fn the_salvage_adapter_passes_the_deep_salvage_set() {
    deep::run_sources(&Bcachefs).assert_conforms();
}

#[test]
fn a_damaged_copy_passes_the_damaged_checks() {
    let img = common::ScratchDir::new("conformance").into_image("damaged.img");
    common::copy_sparse(fixture("default.img"), &img);
    let dev = FileDevice::open(&img).unwrap();
    let at = inode_bset_checksum(&dev);
    let mut checksum = [0];
    dev.read_at(at, &mut checksum).unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut f = std::fs::OpenOptions::new().write(true).open(&img).unwrap();
        f.seek(SeekFrom::Start(at)).unwrap();
        f.write_all(&[checksum[0] ^ 0x01]).unwrap();
    }
    assert!(
        Volume::open(FileDevice::open(&img).unwrap()).is_err(),
        "strict open accepts it"
    );
    let volume = Volume::open_for_salvage(FileDevice::open(&img).unwrap()).unwrap();
    let report = conformance::check_damaged(&volume, &limits());
    assert!(report.passed(), "{report}");
}

/// Tree claims keep their provenance: the aged set's one inode under three
/// names comes back as one node with a live claim per name, each under the
/// candidate of the directory that holds it, which is a candidate the scan
/// returned. A claim does not borrow another name's directory.
#[test]
fn tree_claims_name_each_link_and_its_directory_candidate() {
    let device = FileDevice::open(fixture("aged.img")).unwrap();
    let adapter = BcachefsSalvage::new(&device);
    let mut candidates: Vec<Candidate<_>> = Vec::new();
    adapter
        .find_candidates(
            &device,
            Extent::new(0, device.size_bytes()),
            &mut candidates,
        )
        .unwrap();
    let tree = adapter.rebuild_tree(&device, &candidates).unwrap();
    assert_eq!(tree.nodes.len(), candidates.len(), "one node per candidate");
    let offsets: std::collections::BTreeSet<u64> =
        candidates.iter().map(|c| c.location.offset).collect();
    let wanted: [&[u8]; 3] = [b"orig.txt", b"second.txt", b"third.txt"];
    let linked: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| {
            let live: Vec<_> = n
                .parents
                .iter()
                .filter(|p| p.state == CandidateState::Live)
                .filter_map(|p| p.name.as_deref())
                .collect();
            wanted.iter().all(|w| live.contains(w))
        })
        .collect();
    assert!(
        !linked.is_empty(),
        "no node holds all three live link names"
    );
    for node in linked {
        for name in wanted {
            let claim = node
                .parents
                .iter()
                .find(|p| p.state == CandidateState::Live && p.name.as_deref() == Some(name))
                .unwrap();
            let Parent::Candidate(dir) = claim.parent else {
                panic!("{:?} sits under the root", String::from_utf8_lossy(name));
            };
            assert!(
                offsets.contains(&dir),
                "claim names a candidate nobody scanned"
            );
        }
    }
}

/// A damage finding says where: the flipped checksum byte lies inside the
/// finding's location, and the healthy image reports none of that kind.
#[test]
fn a_damage_report_locates_the_flipped_checksum() {
    let healthy: Arc<dyn BlockRead> =
        Arc::new(FileDevice::open(fixture("kernel-reuse.img")).unwrap());
    let at = inode_bset_checksum(healthy.as_ref());
    let mut b = [0u8];
    healthy.read_at(at, &mut b).unwrap();
    let damaged = Overlay::new(Arc::clone(&healthy)).patch(at, vec![b[0] ^ 1]);
    let found = |source: &dyn BlockRead| {
        let mut sink: Vec<Damage> = Vec::new();
        let adapter = BcachefsSalvage::new(source);
        adapter.report_damage(source, &mut sink).unwrap();
        sink.into_iter()
            .filter(|d| d.kind == DamageKind::Checksum)
            .collect::<Vec<_>>()
    };
    assert!(
        found(healthy.as_ref()).is_empty(),
        "healthy reports a checksum fault"
    );
    let findings = found(&damaged);
    assert!(
        findings
            .iter()
            .any(|d| { d.location.offset <= at && at < d.location.offset + d.location.length }),
        "no finding covers byte {at}: {findings:?}"
    );
}

/// The reference formatter wrote names whose bytes are not UTF-8, including
/// two names with the same lossy display and a lossy directory. The shared
/// helpers walk them as lossy entries and resolve each by its raw bytes, and
/// the driver reads each one's bytes back as the formatter was fed them.
#[test]
fn a_reference_made_fixture_with_opaque_names_passes_the_shared_helpers() {
    fn raw(h: &str) -> Vec<u8> {
        (0..h.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
            .collect()
    }
    let volume = Volume::open(FileDevice::open(fixture("opaque.img")).unwrap()).unwrap();
    let entries = manifest("opaque");
    let opaque: Vec<_> = entries.iter().filter(|e| e.path_hex.is_some()).collect();
    assert!(
        opaque.len() >= 4,
        "opaque: {} manifest entries",
        opaque.len()
    );

    let mut checked = 0;
    for e in &opaque {
        let bytes = raw(e.path_hex.as_deref().unwrap());
        let node = FileAPI::lookup_bytes(&volume, &bytes)
            .unwrap_or_else(|err| panic!("{}: {err}", e.path));
        let meta = FileAPI::metadata(&volume, &node).unwrap();
        if e.kind == "dir" {
            assert_eq!(meta.kind, fs_core::layers::file::NodeKind::Directory);
        } else {
            let mut got = Vec::new();
            FileAPI::copy_to(&volume, &node, &mut got).unwrap();
            assert_eq!(Some(hex(&Sha256::digest(&got))), e.sha256, "{}", e.path);
            checked += 1;
        }
        // The top-level entries are listed lossily with their exact bytes.
        if !bytes[1..].contains(&b'/') {
            let listing = FileAPI::read_dir(&volume, &FileAPI::root(&volume).unwrap()).unwrap();
            let listed = listing
                .iter()
                .find(|d| d.bytes == bytes[1..])
                .unwrap_or_else(|| panic!("{} not listed", e.path));
            assert!(listed.lossy, "{}", e.path);
            assert_eq!(listed.name, String::from_utf8_lossy(&listed.bytes));
        }
    }
    assert_eq!(checked, 3, "three opaque files checked");

    // Two raw names share one lossy display and stay separate objects with
    // their own bytes; a missing raw byte is refused.
    let one = FileAPI::lookup_bytes(&volume, b"/opaque-\xfe").unwrap();
    let two = FileAPI::lookup_bytes(&volume, b"/opaque-\xff").unwrap();
    let mut one_bytes = Vec::new();
    let mut two_bytes = Vec::new();
    FileAPI::copy_to(&volume, &one, &mut one_bytes).unwrap();
    FileAPI::copy_to(&volume, &two, &mut two_bytes).unwrap();
    assert_eq!(one_bytes, b"first file");
    assert_eq!(two_bytes, b"second file");
    assert!(FileAPI::lookup_bytes(&volume, b"/opaque-\xfd").is_err());
    // A file inside a directory whose own name is not UTF-8 is reachable
    // through the raw path.
    let inner = FileAPI::lookup_bytes(&volume, b"/dir-\x80/inner.txt").unwrap();
    let mut inner_bytes = Vec::new();
    FileAPI::copy_to(&volume, &inner, &mut inner_bytes).unwrap();
    assert_eq!(inner_bytes, b"inside a lossy directory\n");

    let expected = expected("opaque", &volume);
    let mut report = conformance::check_healthy(&volume, &expected, &limits());
    report.merge(conformance::check_files_against_candidates(
        &volume,
        &limits(),
    ));
    assert!(report.passed(), "opaque:\n{report}");
}
