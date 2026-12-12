//! The read-only filesystem's API (src/fs.rs) on calls the path and content
//! oracles do not make: the device's usage against the reference formatter's
//! geometry and freespace record, an inode's raw fields, byte paths, entries
//! that name a subvolume, and the refusals for a path or listing through a
//! file, a missing inode or subvolume, and a range past the end of a file.

use crate::common;

use common::{fixture, read_text};
use fs_bcachefs::fs::Node;
use fs_bcachefs::inode::{Dirent, ROOT_INO};
use fs_bcachefs::{Error, Filesystem};
use fs_core::{BlockRead, FileDevice};

fn open() -> Filesystem<FileDevice> {
    Filesystem::open(FileDevice::open(fixture("default.img")).unwrap()).unwrap()
}

/// The reference show-super's value for `key`, as its first word.
fn super_field(key: &str) -> String {
    read_text("default.super.txt")
        .lines()
        .find_map(|l| l.trim().strip_prefix(key).map(|v| v.trim().to_string()))
        .unwrap_or_else(|| panic!("no {key} in default.super.txt"))
}

#[test]
fn usage_is_the_members_buckets_and_the_freespace_btrees_runs() {
    let fs = open();
    let u = fs.usage().unwrap();
    // Bucket size: "32.0k".
    let bucket_kib: f64 = super_field("Bucket size:")
        .trim_end_matches('k')
        .parse()
        .unwrap();
    assert_eq!(u.bucket_bytes, (bucket_kib * 1024.0) as u64);
    let buckets: u64 = super_field("Buckets:").parse().unwrap();
    let first: u64 = super_field("First bucket:").parse().unwrap();
    assert_eq!(u.total_bytes, (buckets - first) * u.bucket_bytes);
    // Every `set` run the reference lister printed for device 0.
    let free: u64 = read_text("default.freespace.txt")
        .lines()
        .filter(|l| l.contains(" type set 0:"))
        .map(|l| {
            let mut words = l.split_whitespace();
            words.find(|w| *w == "len").unwrap();
            words.next().unwrap().parse::<u64>().unwrap()
        })
        .sum();
    assert!(free > 0, "the reference lists no free buckets");
    assert_eq!(u.free_bytes, free * u.bucket_bytes);
    assert!(u.free_bytes <= u.total_bytes);
    assert!(u.total_bytes <= fs.device().size_bytes());
}

#[test]
fn an_inodes_raw_fields_agree_with_its_decoded_ones() {
    let fs = open();
    let n = fs.resolve("/hello.txt").unwrap();
    let inode = fs.inode_at(n).unwrap();
    let raw = fs.inode_raw_at(n).unwrap();
    assert_eq!(raw.size, inode.size);
    assert_eq!(((raw.flags >> 36) & 0xffff) as u32, inode.mode);
    let root = fs.inode_raw_at(fs.root()).unwrap();
    assert_eq!(((root.flags >> 36) & 0o170000) as u32, 0o040000);
    let err = fs
        .inode_raw_at(Node {
            ino: 0x7fff_ffff_0000,
            snapshot: n.snapshot,
        })
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err}");
}

#[test]
fn a_byte_path_resolves_like_its_string() {
    let fs = open();
    for path in ["/", "/big", "/big/odd.bin", "//big//text.log/", "/dir/sub"] {
        assert_eq!(
            fs.resolve_bytes(path.as_bytes()).unwrap(),
            fs.resolve(path).unwrap(),
            "{path}"
        );
    }
    assert_eq!(fs.resolve_bytes(b"/").unwrap(), fs.root());
    assert_eq!(fs.root().ino, ROOT_INO);
    let err = fs.resolve_bytes(b"/big/\xff\xfe").unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err}");
}

#[test]
fn a_path_or_listing_through_a_file_is_refused() {
    let fs = open();
    let file = fs.lookup("/hello.txt").unwrap();
    let err = fs.resolve("/hello.txt/anything").unwrap_err();
    assert!(
        matches!(&err, Error::NotFound(p) if p.contains("hello.txt/anything")),
        "{err}"
    );
    let err = fs.readdir(file).unwrap_err();
    assert!(err.to_string().contains("is not a directory"), "{err}");
    assert!(matches!(
        fs.lookup("/no-such-name").unwrap_err(),
        Error::NotFound(_)
    ));
}

#[test]
fn a_missing_inode_is_not_found_by_every_call_that_takes_one() {
    let fs = open();
    let ino = 0x7fff_ffff_0000;
    for err in [
        fs.inode(ino).map(|_| ()).unwrap_err(),
        fs.readdir(ino).map(|_| ()).unwrap_err(),
        fs.xattrs(ino).map(|_| ()).unwrap_err(),
        fs.read(ino).map(|_| ()).unwrap_err(),
        fs.read_range(ino, 0, 16).map(|_| ()).unwrap_err(),
    ] {
        assert!(
            matches!(&err, Error::NotFound(w) if w.contains(&ino.to_string())),
            "{err}"
        );
    }
}

#[test]
fn a_range_at_or_past_the_end_is_empty_and_one_across_it_is_short() {
    let fs = open();
    let ino = fs.lookup("/big/odd.bin").unwrap();
    let size = fs.inode(ino).unwrap().size;
    let whole = fs.read(ino).unwrap();
    assert_eq!(whole.len() as u64, size);
    assert!(fs.read_range(ino, size, 10).unwrap().is_empty());
    assert!(fs.read_range(ino, u64::MAX, 10).unwrap().is_empty());
    let tail = fs.read_range(ino, size - 7, 4096).unwrap();
    assert_eq!(tail, &whole[whole.len() - 7..]);
    let mid = fs.read_range(ino, 513, 1000).unwrap();
    assert_eq!(mid, &whole[513..1513]);
    // An empty file has nothing at any offset.
    let empty = fs.lookup("/empty").unwrap();
    assert!(fs.read(empty).unwrap().is_empty());
    assert!(fs.read_range(empty, 0, 10).unwrap().is_empty());
}

#[test]
fn an_entry_naming_a_subvolume_enters_its_root_and_any_other_stays_in_the_snapshot() {
    let fs = open();
    let root = fs.root();
    let plain = Dirent {
        dir: ROOT_INO,
        name: b"hello.txt".to_vec(),
        inum: 1234,
        d_type: 8,
    };
    assert_eq!(
        fs.child(root, &plain).unwrap(),
        Node {
            ino: 1234,
            snapshot: root.snapshot
        }
    );
    // Subvolume 1 is the root subvolume: its root is the root directory.
    let sv = Dirent {
        d_type: 16,
        inum: 1,
        ..plain.clone()
    };
    assert_eq!(fs.child(root, &sv).unwrap(), root);
    assert_eq!(fs.subvolume(1).unwrap(), root);
    let missing = Dirent {
        d_type: 16,
        inum: 999,
        ..plain
    };
    let err = fs.child(root, &missing).unwrap_err();
    assert!(
        matches!(&err, Error::NotFound(w) if w == "subvolume 999"),
        "{err}"
    );
}
