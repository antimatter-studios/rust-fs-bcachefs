//! What this reader must refuse rather than misread, shown on fixture
//! copies this crate has altered with its own writer: a second snapshot
//! of the root inode, and extents of one file that overlap. Neither can be
//! made by the reference tools in the guest yet (no kernel with bcachefs
//! for snapshots; the reference never writes an overlap), so the writer's
//! raw `insert` stands in. The checker must name both too.
#![cfg(feature = "write")]

use crate::common;

use common::fixture;
use fs_bcachefs::bkey::{key_type, Bkey};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::check;
use fs_bcachefs::inode::ROOT_INO;
use fs_bcachefs::superblock::Superblock;
use fs_bcachefs::write::Writer;
use fs_bcachefs::{Error, Filesystem};
use fs_core::FileDevice;

fn scratch(name: &str, test: &str) -> common::ScratchImage {
    let img = common::ScratchDir::new("refused-local").into_image(format!("{test}.img"));
    common::copy_sparse(fixture(name), &img);
    img
}

/// Every leaf key of one btree of the image.
fn keys(img: &std::path::Path, id: u8) -> Vec<Bkey> {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    btree::walk(&dev, &sb, id).unwrap()
}

/// Either form of inline data: the 1.39 `inline_data` and the 1.40
/// `inline_data_v2` (#969).
fn is_inline(k: &Bkey) -> bool {
    matches!(k.key_type, key_type::INLINE_DATA | key_type::INLINE_DATA_V2)
}

fn insert(img: &std::path::Path, id: u8, key: Bkey) {
    let mut w = Writer::open(FileDevice::open_rw(img).unwrap()).unwrap();
    w.insert(id, vec![key]).unwrap();
}

#[test]
fn a_root_inode_at_a_second_snapshot_is_refused_and_named() {
    let img = scratch("write-study/base.img", "second-snapshot");
    Filesystem::open(FileDevice::open(&img).unwrap()).expect("the fixture opens as it is");
    let root = keys(&img, btree_id::INODES)
        .into_iter()
        .find(|k| k.pos.inode == 0 && k.pos.offset == ROOT_INO && k.key_type == key_type::INODE_V3)
        .expect("the root inode key");
    // The same inode, as a snapshot would leave it: at another snapshot id.
    let mut copy = root.clone();
    copy.pos.snapshot = 1;
    insert(&img, btree_id::INODES, copy);

    match Filesystem::open(FileDevice::open(&img).unwrap()) {
        Err(Error::Unsupported(m)) if m.contains("snapshot") => {}
        other => panic!(
            "a filesystem with two snapshots of its root was not refused: {:?}",
            other.map(|_| ())
        ),
    }
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report.problems.iter().any(|p| p.kind == "snapshots"),
        "the checker did not name the second snapshot: {:?}",
        report.problems
    );
}

#[test]
fn overlapping_extents_are_refused_by_the_reader_and_named_by_the_checker() {
    let img = scratch("write-study/base.img", "overlap");
    let first = keys(&img, btree_id::EXTENTS)
        .into_iter()
        .find(is_inline)
        .expect("an inline extent in the fixture");
    let ino = first.pos.inode;
    {
        let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
        fs.read(ino).expect("the file reads as it is");
    }
    // A second extent one sector further on and two sectors long: it
    // covers the sector the first one holds.
    let mut second = first.clone();
    second.pos.offset = first.pos.offset + 1;
    second.size = 2;
    second.value = vec![b'x'; 8];
    insert(&img, btree_id::EXTENTS, second);

    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    match fs.read(ino) {
        Err(Error::Corrupt(m)) if m.contains("overlap") => {}
        other => panic!(
            "overlapping extents were not refused: {:?}",
            other.map(|b| b.len())
        ),
    }
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report.problems.iter().any(|p| p.kind == "extent_overlap"),
        "the checker did not name the overlap: {:?}",
        report.problems
    );
}

#[test]
fn an_older_inode_encoding_is_unsupported_not_missing() {
    let img = scratch("write-study/base.img", "inode-v2");
    let ino = 777_777u64;
    // A v2 inode where there was none: the filesystem now holds an inode
    // this reader does not decode, which is not "no such inode".
    insert(
        &img,
        btree_id::INODES,
        Bkey {
            key_type: key_type::INODE_V2,
            size: 0,
            version_hi: 0,
            version_lo: 0,
            pos: fs_bcachefs::bkey::Bpos {
                inode: 0,
                offset: ino,
                snapshot: u32::MAX,
            },
            value: vec![0u8; 48],
        },
    );
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    match fs.inode(ino) {
        Err(Error::Unsupported(m)) if m.contains("inode_v2") => {}
        other => panic!("an inode_v2 key was not refused by name: {other:?}"),
    }
}

#[test]
fn an_error_extent_reads_as_lost_data_and_is_named_by_the_checker() {
    let img = scratch("write-study/base.img", "error-extent");
    let first = keys(&img, btree_id::EXTENTS)
        .into_iter()
        .find(is_inline)
        .expect("an inline extent in the fixture");
    let ino = first.pos.inode;
    // The same range, marked as permanently lost (a zero-byte value since
    // 1.34, S1 11.6).
    let mut lost = first.clone();
    lost.key_type = key_type::ERROR;
    lost.value = Vec::new();
    insert(&img, btree_id::EXTENTS, lost);

    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    match fs.read(ino) {
        Err(Error::Io(m)) if m.contains("lost") => {}
        other => panic!(
            "an error extent did not read as lost data: {:?}",
            other.map(|b| b.len())
        ),
    }
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report.problems.iter().any(|p| p.kind == "data_lost"),
        "the checker did not name the lost range: {:?}",
        report.problems
    );
}

/// `key`'s first pointer word with its device and generation replaced.
fn repoint(key: &Bkey, dev: u8, gen: u8) -> Bkey {
    let mut k = key.clone();
    let mut p = 0;
    while p + 8 <= k.value.len() {
        let w = u64::from_le_bytes(k.value[p..p + 8].try_into().unwrap());
        if w == 0 {
            break;
        }
        match w.trailing_zeros() {
            0 => {
                let w = (w & 0x0000_ffff_ffff_ffff) | u64::from(dev) << 48 | u64::from(gen) << 56;
                k.value[p..p + 8].copy_from_slice(&w.to_le_bytes());
                return k;
            }
            1 => p += 8,
            2 => p += 16,
            _ => break,
        }
    }
    panic!("no pointer in {key:?}");
}

/// The first allocated (non-inline) extent of the fixture and its pointer.
/// The base image's one file is stored inline, so these tests use the
/// write study's `create-large` image, whose 300000-byte file is not.
fn an_extent(img: &std::path::Path) -> (Bkey, fs_bcachefs::extent::Ptr) {
    let k = keys(img, btree_id::EXTENTS)
        .into_iter()
        .find(|k| k.key_type == key_type::EXTENT)
        .expect("an allocated extent in the fixture");
    let ptr = fs_bcachefs::extent::DataExtent::from_key(&k).unwrap().ptr;
    (k, ptr)
}

#[test]
fn a_pointer_to_another_device_is_refused_and_named() {
    let img = scratch("write-study/create-large.img", "pointer-device");
    let (k, ptr) = an_extent(&img);
    insert(&img, btree_id::EXTENTS, repoint(&k, 1, ptr.gen));
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    match fs.read(k.pos.inode) {
        Err(Error::Corrupt(m)) if m.contains("device 1") => {}
        other => panic!(
            "a pointer to device 1 was read: {:?}",
            other.map(|b| b.len())
        ),
    }
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.kind == "extent_pointer" && p.detail.contains("device")),
        "{:?}",
        report.problems
    );
}

#[test]
fn a_stale_pointer_is_refused_and_named() {
    let img = scratch("write-study/create-large.img", "pointer-stale");
    let (k, ptr) = an_extent(&img);
    {
        let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
        fs.read(k.pos.inode)
            .expect("the file reads with its own generation");
    }
    insert(
        &img,
        btree_id::EXTENTS,
        repoint(&k, ptr.dev, ptr.gen.wrapping_add(1)),
    );
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    match fs.read(k.pos.inode) {
        Err(Error::Corrupt(m)) if m.contains("stale") => {}
        other => panic!("a stale pointer was read: {:?}", other.map(|b| b.len())),
    }
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.kind == "extent_pointer" && p.detail.contains("stale")),
        "{:?}",
        report.problems
    );
}

#[test]
fn a_directory_hashed_with_another_string_hash_is_refused_by_the_writer_and_scanned_by_the_reader()
{
    use fs_bcachefs::inode::{InodeV3Raw, HASH_TYPE_SIPHASH, ROOT_INO};
    let img = scratch("write-study/base.img", "str-hash");
    let root = keys(&img, btree_id::INODES)
        .into_iter()
        .find(|k| k.pos.inode == 0 && k.pos.offset == ROOT_INO && k.key_type == key_type::INODE_V3)
        .expect("the root inode key");
    let mut raw = InodeV3Raw::parse(&root.value).unwrap();
    assert_eq!(raw.hash_type(), HASH_TYPE_SIPHASH);
    // The root, declaring another string hash (1: whichever of crc32c and
    // crc64 that is, it is not SipHash).
    raw.flags = (raw.flags & !(0xf << 20)) | (1 << 20);
    insert(
        &img,
        btree_id::INODES,
        Bkey {
            value: raw.encode(),
            ..root.clone()
        },
    );

    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    assert_eq!(fs.inode(ROOT_INO).unwrap().hash_type(), 1);
    fs.lookup("/d")
        .expect("a name in a directory with another hash is still found");
    drop(fs);
    let mut w = Writer::open(FileDevice::open_rw(&img).unwrap()).unwrap();
    match w.create_file(ROOT_INO, b"misplaced", b"", 0o644) {
        Err(Error::Unsupported(m)) if m.contains("hash") => {}
        other => panic!("a name was placed in a directory with another hash: {other:?}"),
    }
}

#[test]
fn a_reflink_pointer_to_nothing_is_an_error_and_the_checker_and_the_writer_refuse_one() {
    let img = scratch("write-study/base.img", "reflink-p");
    let inline = keys(&img, btree_id::EXTENTS)
        .into_iter()
        .find(is_inline)
        .expect("an inline extent in the fixture");
    let ino = inline.pos.inode;
    // The same range as a reflink copy leaves it (S1 9.1.6.2): a pointer
    // into the reflink btree, which holds the data (#7: the kernel oracle's
    // reflink, tests/oracle_kernel.rs). This image has no reflink btree, so
    // index 0 points at nothing: the reader must fail, not read zeros.
    insert(
        &img,
        btree_id::EXTENTS,
        Bkey {
            key_type: key_type::REFLINK_P,
            value: vec![0; 16],
            ..inline
        },
    );

    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    assert_eq!(fs.lookup("/d/existing").unwrap(), ino);
    match fs.read(ino) {
        Err(Error::Corrupt(m)) if m.contains("reflink_p") => {}
        other => panic!(
            "a reflink_p to nothing was not an error: {:?}",
            other.map(|b| b.len())
        ),
    }
    let dir = fs.lookup("/d").unwrap();
    drop(fs);
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report.problems.iter().any(|p| p.kind == "reflink_missing"),
        "the checker did not name the pointer to nothing: {:?}",
        report.problems
    );
    // There is no shared extent to drop a reference to (#140): the writer
    // refuses, rather than freeing the pointer and leaving nothing behind.
    let mut w = Writer::open(FileDevice::open_rw(&img).unwrap()).unwrap();
    match w.unlink(dir, b"existing") {
        Err(Error::Corrupt(m)) if m.contains("reflink_p") => {}
        other => panic!("the writer freed a reflink_p to nothing: {other:?}"),
    }
}

/// The kernel image's reflinks, damaged two ways (#139): an indirect
/// extent whose refcount is one too many, and a pointer moved past
/// everything the reflink btree holds. The checker names each; on the
/// image as the kernel left it, it names neither (tests/oracle_check.rs).
#[test]
fn a_wrong_refcount_and_a_dangling_reflink_pointer_are_named_by_the_checker() {
    let kinds = |img: &std::path::Path| -> Vec<&'static str> {
        check::check(&FileDevice::open(img).unwrap())
            .unwrap()
            .problems
            .iter()
            .map(|p| p.kind)
            .collect()
    };

    let img = scratch("kernel.img", "reflink-refcount");
    let mut v = keys(&img, btree_id::REFLINK)
        .into_iter()
        .find(|k| k.key_type == key_type::REFLINK_V)
        .expect("an indirect extent in the kernel image");
    let count = u64::from_le_bytes(v.value[..8].try_into().unwrap());
    v.value[..8].copy_from_slice(&(count + 1).to_le_bytes());
    insert(&img, btree_id::REFLINK, v);
    let found = kinds(&img);
    assert!(found.contains(&"reflink_refcount"), "{found:?}");

    let img = scratch("kernel.img", "reflink-dangling");
    let end = keys(&img, btree_id::REFLINK)
        .iter()
        .map(|k| k.pos.offset)
        .max()
        .expect("the reflink btree's last key");
    let mut p = keys(&img, btree_id::EXTENTS)
        .into_iter()
        .find(|k| k.key_type == key_type::REFLINK_P)
        .expect("a reflink pointer in the kernel image");
    // The index is the low 56 bits of the first word (docs/clean-room.md,
    // "Reflinks"); past the last indirect extent, nothing is there.
    let word = u64::from_le_bytes(p.value[..8].try_into().unwrap());
    let moved = (word & !((1u64 << 56) - 1)) | (end + 1024);
    p.value[..8].copy_from_slice(&moved.to_le_bytes());
    insert(&img, btree_id::EXTENTS, p);
    let found = kinds(&img);
    assert!(found.contains(&"reflink_missing"), "{found:?}");
}

/// The key type the reference lister prints as `inline_data_v2`: small file
/// data behind a checksum of its own (#959).
const INLINE_DATA_V2: u8 = 40;

/// OBSERVED (#969): the 1.39 reference and this crate's writer still use the
/// plain `inline_data` key type 17, while the newest reference writes type 40.
/// A planted type 17 file reads back, is clean, and its key is judged like
/// type 40 when its size runs past its offset.
#[test]
fn a_planted_inline_data_key_of_type_17_is_still_read_and_judged() {
    let img = scratch("write-study/base.img", "inline-v1");
    let data = b"a 1.39 inline file\n";
    let root = Filesystem::open(FileDevice::open(&img).unwrap())
        .unwrap()
        .lookup("/")
        .unwrap();
    let mut w = Writer::open(FileDevice::open_rw(&img).unwrap()).unwrap();
    let ino = w.create_file(root, b"inline-v1", data, 0o644).unwrap();
    drop(w);
    let mut v1 = keys(&img, btree_id::EXTENTS)
        .into_iter()
        .find(|k| k.pos.inode == ino && k.key_type == key_type::INLINE_DATA)
        .expect("the writer stores a small file as key type 17");
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    assert_eq!(fs.read(ino).unwrap(), data);
    drop(fs);
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(report.clean(), "{:?}", report.problems);

    v1.size = u32::try_from(v1.pos.offset + 1).unwrap();
    insert(&img, btree_id::EXTENTS, v1);
    let report = check::check(&FileDevice::open(&img).unwrap()).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.kind == "bkey_size_exceeds_offset"),
        "the checker did not judge the type 17 key: {:?}",
        report.problems
    );
}

/// The file as the reference wrote it reads back; with one bit of its data or
/// of its stored checksum changed it is refused, never returned.
#[test]
fn checksummed_inline_data_is_verified_before_it_is_read() {
    for at in [8, 24] {
        let img = scratch("write-study/base.img", &format!("inline-v2-{at}"));
        let mut key = keys(&img, btree_id::EXTENTS)
            .into_iter()
            .find(|k| k.key_type == INLINE_DATA_V2)
            .expect("a checksummed inline extent in the fixture");
        let ino = key.pos.inode;
        let read = || {
            Filesystem::open(FileDevice::open(&img).unwrap())
                .unwrap()
                .read(ino)
        };
        assert_eq!(read().unwrap(), b"an existing file\n");
        key.value[at] ^= 1;
        insert(&img, btree_id::EXTENTS, key);
        match read() {
            Err(Error::BadChecksum { .. }) => {}
            other => panic!("byte {at} changed, and the read gave {other:?}"),
        }
    }
}
