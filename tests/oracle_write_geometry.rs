//! Crafted freespace and superblock-layout geometry (#...): a writer must
//! refuse a free run or layout offset that cannot fit the device before it
//! writes anything, rather than extending the image, wrapping a sector or
//! overwriting metadata.
#![cfg(feature = "write")]

use crate::common;

use common::ScratchDir;
use fs_bcachefs::bkey::{key_type, Bkey, Bpos};
use fs_bcachefs::btree::{self, btree_id};
use fs_bcachefs::superblock::{Superblock, SB_HEADER_BYTES};
use fs_bcachefs::write::Writer;
use fs_bcachefs::{Error, Filesystem};
use fs_core::{BlockDevice, BlockRead, FileDevice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const ALLOC: u8 = 4;
const FREESPACE: u8 = 11;
const SET: u8 = 25;
const ALLOC_V4: u8 = 27;

fn scratch(tag: &str) -> (ScratchDir, std::path::PathBuf) {
    let dir = ScratchDir::new(tag);
    let img = dir.copy_fixture("write-study/base.img");
    (dir, img)
}

fn deleted(pos: Bpos) -> Bkey {
    Bkey {
        key_type: key_type::DELETED,
        size: 0,
        version_hi: 0,
        version_lo: 0,
        pos,
        value: Vec::new(),
    }
}

fn image_len(img: &std::path::Path) -> u64 {
    std::fs::metadata(img).unwrap().len()
}

/// A file device that records any write attempted past its own end, even if
/// the write would otherwise be refused or wrap back inside the image.
struct CheckedDevice {
    inner: FileDevice,
    past_end: Arc<AtomicBool>,
}

impl BlockRead for CheckedDevice {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> fs_core::Result<()> {
        self.inner.read_at(offset, buf)
    }
    fn size_bytes(&self) -> u64 {
        self.inner.size_bytes()
    }
}

impl BlockDevice for CheckedDevice {
    fn write_at(&self, offset: u64, buf: &[u8]) -> fs_core::Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.inner.size_bytes())
        {
            self.past_end.store(true, Ordering::SeqCst);
        }
        self.inner.write_at(offset, buf)
    }
    fn flush(&self) -> fs_core::Result<()> {
        self.inner.flush()
    }
    fn is_writable(&self) -> bool {
        self.inner.is_writable()
    }
    fn set_len(&self, new_len: u64) -> fs_core::Result<()> {
        self.inner.set_len(new_len)
    }
}

fn checked_device(img: &std::path::Path) -> (CheckedDevice, Arc<AtomicBool>) {
    let past_end = Arc::new(AtomicBool::new(false));
    (
        CheckedDevice {
            inner: FileDevice::open_rw(img).unwrap(),
            past_end: Arc::clone(&past_end),
        },
        past_end,
    )
}

/// Run `op` over a checked device: it must either refuse before changing the
/// image, or write only inside the device; a panic is a failure too.
fn bounded_or_unchanged(
    img: &std::path::Path,
    before: &[u8; 32],
    before_len: u64,
    op: impl FnOnce(CheckedDevice) -> Result<(), Error>,
) {
    let (dev, past_end) = checked_device(img);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| op(dev)));
    match outcome {
        Err(_) => panic!("a write over crafted geometry panicked"),
        Ok(Err(_)) => {
            assert_eq!(
                image_len(img),
                before_len,
                "a refused write changed the image length"
            );
            assert_eq!(
                &common::sha256_file(img),
                before,
                "a refused write changed the image bytes"
            );
        }
        Ok(Ok(())) => assert_eq!(
            image_len(img),
            before_len,
            "a write over crafted geometry extended the image past its device"
        ),
    }
    assert!(
        !past_end.load(Ordering::SeqCst),
        "a write past the device end was attempted"
    );
}

fn replace_freespace_with(img: &std::path::Path, crafted: Bkey) {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    let mut keys: Vec<Bkey> = btree::walk(&dev, &sb, FREESPACE)
        .unwrap()
        .into_iter()
        .filter(|k| k.key_type == SET && k.pos.inode == 0)
        .map(|k| deleted(k.pos))
        .collect();
    keys.push(crafted);
    drop(dev);
    let mut w = Writer::open(common::UnsyncedDevice::open_rw(img)).unwrap();
    w.insert(FREESPACE, keys).unwrap();
}

fn nbuckets(img: &std::path::Path) -> u64 {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    sb.members().unwrap()[0].nbuckets
}

#[test]
fn a_freespace_run_ending_past_nbuckets_is_refused_before_a_node_write() {
    let (_dir, img) = scratch("geom-past-end");
    let n = nbuckets(&img);
    replace_freespace_with(
        &img,
        Bkey {
            key_type: SET,
            size: 1,
            version_hi: 0,
            version_lo: 0,
            pos: Bpos {
                inode: 0,
                offset: n + 1,
                snapshot: 0,
            },
            value: Vec::new(),
        },
    );
    let before = common::sha256_file(&img);
    let len = image_len(&img);
    bounded_or_unchanged(&img, &before, len, |dev| {
        let mut w = Writer::open(dev)?;
        w.compact_root(btree_id::DIRENTS)
    });
}

#[test]
fn a_freespace_run_with_a_huge_u64_position_is_refused() {
    let (_dir, img) = scratch("geom-huge-run");
    replace_freespace_with(
        &img,
        Bkey {
            key_type: SET,
            size: 1,
            version_hi: 0,
            version_lo: 0,
            pos: Bpos {
                inode: 0,
                offset: u64::MAX,
                snapshot: 0,
            },
            value: Vec::new(),
        },
    );
    let before = common::sha256_file(&img);
    let len = image_len(&img);
    bounded_or_unchanged(&img, &before, len, |dev| {
        let mut w = Writer::open(dev)?;
        w.compact_root(btree_id::DIRENTS)
    });
}

#[test]
fn a_freespace_run_covering_superblock_bucket_zero_does_not_overwrite_it() {
    let (_dir, img) = scratch("geom-bucket-zero");
    let dir = Filesystem::open(FileDevice::open(&img).unwrap())
        .unwrap()
        .lookup("/d")
        .unwrap();
    // Give buckets 0..35 no alloc key, and add a free run covering them:
    // bucket 0 holds the primary superblock copy.
    {
        let dev = FileDevice::open(&img).unwrap();
        let sb = Superblock::read(&dev).unwrap();
        let alloc_deletes: Vec<Bkey> = btree::walk(&dev, &sb, ALLOC)
            .unwrap()
            .into_iter()
            .filter(|k| {
                k.key_type == ALLOC_V4 && k.pos.inode == 0 && (0..35).contains(&k.pos.offset)
            })
            .map(|k| deleted(k.pos))
            .collect();
        let runs: Vec<Bkey> = btree::walk(&dev, &sb, FREESPACE)
            .unwrap()
            .into_iter()
            .filter(|k| k.key_type == SET && k.pos.inode == 0)
            .collect();
        assert!(!alloc_deletes.is_empty());
        drop(dev);
        let mut w = Writer::open(common::UnsyncedDevice::open_rw(&img)).unwrap();
        w.insert(ALLOC, alloc_deletes).unwrap();
        let _ = runs;
        // Add a new run key beside the existing ones, covering 0..35.
        w.insert(
            FREESPACE,
            vec![Bkey {
                key_type: SET,
                size: 35,
                version_hi: 0,
                version_lo: 0,
                pos: Bpos {
                    inode: 0,
                    offset: 35,
                    snapshot: 0,
                },
                value: Vec::new(),
            }],
        )
        .unwrap();
    }
    // One full bucket, so no LRU root is made first and the allocation
    // takes bucket 0 itself.
    let data = vec![0xA5u8; 65536];
    let before = common::sha256_file(&img);
    let len = image_len(&img);
    let (dev, past_end) = checked_device(&img);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut w = Writer::open(dev)?;
        w.create_file(dir, b"covered-sb", &data, 0o644)
    }));
    match outcome {
        Err(_) => panic!("a write over bucket zero panicked"),
        Ok(Err(_)) => {
            assert_eq!(image_len(&img), len);
            assert_eq!(&common::sha256_file(&img), &before);
        }
        Ok(Ok(_)) => {
            assert_eq!(image_len(&img), len, "the write extended the device");
            let fs = Filesystem::open(FileDevice::open(&img).unwrap())
                .expect("the write left the filesystem unreadable");
            let got = fs
                .read(fs.lookup("/d/covered-sb").unwrap())
                .expect("the written file reads back");
            assert_eq!(got, data, "writing into bucket 0 overwrote its data");
        }
    }
    assert!(
        !past_end.load(Ordering::SeqCst),
        "a write past the device end was attempted"
    );
}

fn patch_layout_offset(img: &std::path::Path, offset: u64) {
    use std::io::{Read, Seek, SeekFrom, Write};
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    let sectors = sb.layout.sb_offsets.clone();
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(img)
        .unwrap();
    for sector in sectors {
        let copy = Superblock::read_at(&dev, sector).unwrap();
        let len = SB_HEADER_BYTES + copy.u64s as usize * 8;
        let mut bytes = vec![0u8; len];
        file.seek(SeekFrom::Start(sector * 512)).unwrap();
        file.read_exact(&mut bytes).unwrap();
        let nr = bytes[0x102] as usize;
        assert!(nr > 0, "layout has no copies");
        bytes[0x108 + (nr - 1) * 8..0x108 + nr * 8].copy_from_slice(&offset.to_le_bytes());
        common::plant::restamp_superblock(&mut bytes);
        file.seek(SeekFrom::Start(sector * 512)).unwrap();
        file.write_all(&bytes).unwrap();
    }
    file.sync_all().unwrap();
}

#[test]
fn a_layout_offset_near_u64_max_is_refused_before_any_write() {
    let (_dir, img) = scratch("geom-layout-max");
    patch_layout_offset(&img, u64::MAX - 1);
    let before = common::sha256_file(&img);
    let len = image_len(&img);
    bounded_or_unchanged(&img, &before, len, |dev| {
        let mut w = Writer::open(dev)?;
        w.compact_root(btree_id::DIRENTS)
    });
}
