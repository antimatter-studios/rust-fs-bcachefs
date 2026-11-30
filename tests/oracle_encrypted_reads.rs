//! Encrypted files read through the filesystem, compared with what the
//! reference mount read from the same images (#699).
//!
//! `encrypted-compressed.img` holds a random file whose 4 KiB at byte 65536
//! were overwritten through the reference mount. That splits an
//! incompressible extent: its parts are partly live, and the later one
//! starts at a non-zero offset (or, in builds where the reference narrowed
//! the crc entry, carries a non-zero nonce offset). The overwritten text
//! compresses, so it is stored as an lz4 extent.
//!
//! `encrypted-unclean.img` was left without a clean shutdown. The reference
//! checker replayed a copy of it and the reference mount recorded the tree.

mod common;

use common::{fixture, manifest, read_text, Entry, ScratchDir};
use fs_bcachefs::extent::{compression, DataExtent};
use fs_bcachefs::superblock::Superblock;
use fs_bcachefs::{bkey, btree, Filesystem};
use fs_core::FileDevice;
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const COMPRESSED: &str = "encrypted-compressed";
const UNCLEAN: &str = "encrypted-unclean";

fn open(img: &Path) -> Filesystem<FileDevice> {
    Filesystem::open(FileDevice::open(img).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", img.display()))
}

fn entry(set: &str, path: &str) -> Entry {
    manifest(set)
        .into_iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("{set}.json does not name {path}"))
}

/// The data extents of inode `ino`, in file order.
fn extents_of(img: &Path, ino: u64) -> Vec<DataExtent> {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    btree::walk(&dev, &sb, btree::btree_id::EXTENTS)
        .unwrap()
        .into_iter()
        .filter(|k| k.pos.inode == ino && k.key_type == bkey::key_type::EXTENT)
        .map(|k| DataExtent::from_key(&k).unwrap_or_else(|e| panic!("{}: {e}", k.pos)))
        .collect()
}

/// Each range of the partly overwritten file reads separately, and the
/// assembled file has the reference mount's SHA-256.
#[test]
fn partly_live_incompressible_extents_read_as_the_reference_mounted_them() {
    let img = fixture(&format!("{COMPRESSED}.img"));
    let fs = open(&img);
    let want = entry(COMPRESSED, "/random");
    let ino = fs.lookup("/random").unwrap();
    // What the fixture build writes over byte 65536 of the file
    // (scripts/guest-build-fixtures.sh).
    let mut overwrite = b"overwritten\n".repeat(341);
    overwrite.extend_from_slice(b"end\n");
    assert_eq!(overwrite.len(), 4096);

    let extents = extents_of(&img, ino);
    assert!(
        extents.iter().any(|e| e.crc.is_some_and(|c| {
            c.compression_type == compression::INCOMPRESSIBLE && (e.skip > 0 || c.nonce > 0)
        })),
        "no incompressible extent of /random starts at an offset in its stored data:\n{}",
        read_text(&format!("{COMPRESSED}.extents.txt"))
    );

    let mut data = Vec::new();
    let mut overwritten = 0;
    for e in &extents {
        let at = e.file_start * 512;
        let len = usize::try_from(e.len * 512).unwrap();
        assert_eq!(at, data.len() as u64, "a hole or overlap in /random");
        let crc = e.crc.expect("every encrypted extent has a crc entry");
        if crc.compression_type == compression::LZ4 {
            assert_eq!((at, len), (65536, overwrite.len()), "the lz4 extent");
            overwritten += 1;
        }
        let got = fs
            .read_range(ino, at, len)
            .unwrap_or_else(|err| panic!("/random at byte {at}: {err}"));
        if crc.compression_type == compression::LZ4 {
            assert_eq!(got, overwrite);
        }
        data.extend_from_slice(&got);
    }
    assert_eq!(overwritten, 1, "lz4 extents in /random");
    data.truncate(usize::try_from(want.size.unwrap()).unwrap());
    assert_eq!(Some(data.len() as u64), want.size, "/random: size");
    assert_eq!(
        Some(format!("{:x}", Sha256::digest(&data))),
        want.sha256,
        "/random: contents"
    );
}

/// Both files contain LZ4 extents, including the overwritten range.
#[test]
fn compressed_encrypted_files_match_the_reference_mount() {
    let fs = open(&fixture(&format!("{COMPRESSED}.img")));
    let mut files = 0;
    for e in manifest(COMPRESSED)
        .into_iter()
        .filter(|e| e.kind == "file")
    {
        let ino = fs.lookup(&e.path).unwrap();
        let data = fs
            .read(ino)
            .unwrap_or_else(|err| panic!("{}: {err}", e.path));
        assert_eq!(Some(data.len() as u64), e.size, "{}: size", e.path);
        assert_eq!(
            Some(format!("{:x}", Sha256::digest(&data))),
            e.sha256,
            "{}: contents",
            e.path
        );
        files += 1;
    }
    assert_eq!(files, 2);
}

/// An unclean encrypted filesystem reads as the reference sees it after its
/// own replay: every path, every listing, every file byte and symlink
/// target. The image is not written.
#[test]
fn an_unclean_encrypted_filesystem_reads_as_the_reference_replayed_it() {
    let img = fixture(&format!("{UNCLEAN}.img"));
    let before = common::sha256_file(&img);
    let fs = open(&img);
    let m = manifest(UNCLEAN);
    for i in 0..8u64 {
        let path = format!("/unclean/file-{i}");
        let e = m.iter().find(|e| e.path == path);
        assert_eq!(
            e.and_then(|e| e.size),
            Some(4096 * (i + 1)),
            "{path}: the reference's replay did not keep what was written"
        );
    }
    for e in &m {
        let ino = fs
            .lookup(&e.path)
            .unwrap_or_else(|err| panic!("{}: {err}", e.path));
        let i = fs.inode(ino).unwrap();
        assert_eq!(i.mode & 0o7777, e.mode, "{}: permissions", e.path);
        match e.kind.as_str() {
            "dir" => assert!(i.is_dir(), "{}: not a directory", e.path),
            "symlink" => assert_eq!(
                fs.read(ino).unwrap(),
                e.target.as_deref().unwrap().as_bytes(),
                "{}: symlink target",
                e.path
            ),
            "file" => {
                let data = fs
                    .read(ino)
                    .unwrap_or_else(|err| panic!("{}: {err}", e.path));
                assert_eq!(Some(data.len() as u64), e.size, "{}: size", e.path);
                assert_eq!(
                    Some(format!("{:x}", Sha256::digest(&data))),
                    e.sha256,
                    "{}: contents",
                    e.path
                );
            }
            k => panic!("{}: kind {k}", e.path),
        }
    }
    let dirs = m
        .iter()
        .filter(|e| e.kind == "dir")
        .map(|e| e.path.as_str());
    for dir in dirs.chain(["/"]) {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let mut want: Vec<&str> = m
            .iter()
            .filter_map(|e| e.path.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .collect();
        // The manifest of a mount leaves out the root's lost+found.
        if dir == "/" {
            want.push("lost+found");
        }
        want.sort_unstable();
        let mut got: Vec<String> = fs
            .readdir(fs.lookup(dir).unwrap())
            .unwrap()
            .iter()
            .map(|d| String::from_utf8_lossy(&d.name).into_owned())
            .collect();
        got.sort();
        assert_eq!(got, want, "{dir}: listing");
    }
    drop(fs);
    assert_eq!(
        before,
        common::sha256_file(&img),
        "the image changed while it was read"
    );
}

/// The control for the replay above: with a byte changed in every journal
/// entry the reference lists, no entry authenticates, and the files written
/// before the unclean stop are not served.
#[test]
fn an_unclean_encrypted_filesystem_is_not_served_from_unauthenticated_entries() {
    let name = format!("{UNCLEAN}.img");
    let sectors: Vec<u64> = read_text(&format!("{UNCLEAN}.journal-headers.txt"))
        .lines()
        .filter_map(|l| l.trim().strip_prefix("written at"))
        .map(|l| {
            l.rsplit("(sector ")
                .next()
                .unwrap()
                .trim_end_matches(')')
                .parse()
                .unwrap()
        })
        .collect();
    assert!(
        !sectors.is_empty(),
        "the reference listed no journal entries"
    );
    let dir = ScratchDir::new("encrypted-unclean-replay");
    let path = dir.copy_fixture(&name);
    {
        let mut image = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut byte = [0];
        for sector in sectors {
            // Byte 100 is inside the entry's encrypted body.
            let offset = SeekFrom::Start(sector * 512 + 100);
            image.seek(offset).unwrap();
            image.read_exact(&mut byte).unwrap();
            byte[0] ^= 0x20;
            image.seek(offset).unwrap();
            image.write_all(&byte).unwrap();
        }
    }
    if let Ok(fs) = Filesystem::open(FileDevice::open(&path).unwrap()) {
        let got = fs.lookup("/unclean/file-7");
        assert!(got.is_err(), "served without its journal: inode {got:?}");
    }
}
