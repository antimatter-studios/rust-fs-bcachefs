//! A write that fails leaves the file as it was (#168). On a full
//! filesystem of 4096-byte blocks, a small write to an existing file grew
//! it, then failed when committing the change needed a bucket for a node it
//! could not get: `write_at` returned an error and the file had changed
//! anyway. A caller told its write failed has to be able to trust that
//! nothing was written.
#![cfg(feature = "write")]

use crate::common;

use common::fixture;
use fs_bcachefs::inode::ROOT_INO;
use fs_bcachefs::write::Writer;
use fs_bcachefs::Filesystem;
use fs_core::{BlockDevice, BlockRead, FileDevice};

/// The image file without its fsyncs. Filling block4k takes thousands of
/// commits, and every one ends in `sync_data`: on a loaded CI host that was
/// 37 of the oracle tier's 45 minutes. What this test checks is what the
/// next open reads, which the page cache serves whether or not the bytes
/// reached the disk, so the flushes prove nothing here.
struct Unsynced(FileDevice);

impl BlockRead for Unsynced {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> fs_core::Result<()> {
        self.0.read_at(offset, buf)
    }
    fn size_bytes(&self) -> u64 {
        self.0.size_bytes()
    }
}

impl BlockDevice for Unsynced {
    fn write_at(&self, offset: u64, buf: &[u8]) -> fs_core::Result<()> {
        self.0.write_at(offset, buf)
    }
    fn flush(&self) -> fs_core::Result<()> {
        Ok(())
    }
    fn is_writable(&self) -> bool {
        self.0.is_writable()
    }
    fn set_len(&self, new_len: u64) -> fs_core::Result<()> {
        self.0.set_len(new_len)
    }
    fn can_grow(&self) -> bool {
        self.0.can_grow()
    }
}

fn open_rw(img: &std::path::Path) -> Writer<Unsynced> {
    Writer::open(Unsynced(FileDevice::open_rw(img).unwrap())).unwrap()
}

fn scratch(name: &str, test: &str) -> common::ScratchImage {
    let img = common::ScratchDir::new("failed-write").into_image(format!("{test}.img"));
    common::copy_sparse(fixture(name), &img);
    img
}

fn read(img: &std::path::Path, path: &str) -> Vec<u8> {
    let fs = Filesystem::open(FileDevice::open(img).unwrap()).unwrap();
    fs.read(fs.lookup(path).unwrap()).unwrap()
}

#[test]
fn a_write_refused_for_space_leaves_the_file_unchanged() {
    let img = scratch("block4k.img", "full-then-write");
    let path = "/many/file-0213.txt";
    let before = read(&img, path);

    // Fill the filesystem until a create is refused for space.
    let mut w = open_rw(&img);
    let mut made = 0;
    while w
        .create_file(
            ROOT_INO,
            format!("fill-{made}").as_bytes(),
            &[7u8; 9000],
            0o644,
        )
        .is_ok()
    {
        made += 1;
        assert!(made < 100_000, "the filesystem never filled");
    }
    drop(w);
    assert!(made > 0, "nothing could be created on a copy of block4k");

    // A small write past the end of the file, which needs room it cannot get.
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    let ino = fs.lookup(path).unwrap();
    drop(fs);
    let mut w = open_rw(&img);
    let result = w.write_at(ino, before.len() as u64 - 1, &[0xAB; 11]);
    drop(w);

    let after = read(&img, path);
    match result {
        Err(_) => assert_eq!(
            after,
            before,
            "write_at returned an error but the file changed ({} bytes, was {})",
            after.len(),
            before.len()
        ),
        // Had the write found room it must have written exactly that.
        Ok(()) => {
            let mut want = before.clone();
            want.truncate(before.len() - 1);
            want.extend_from_slice(&[0xAB; 11]);
            assert_eq!(
                after, want,
                "the write succeeded but did not write what it was given"
            );
        }
    }
}
