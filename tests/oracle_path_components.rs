//! Path resolution treats `.` and `..` as lexical components (#986): a
//! directory entry literally named `..` must not redirect a lookup.
#![cfg(feature = "write")]

use crate::common;

use fs_bcachefs::bkey::{key_type, Bkey};
use fs_bcachefs::btree::btree_id;
use fs_bcachefs::inode::{name_hash, Dirent, ROOT_INO};
use fs_bcachefs::write::{pos, Writer};
use fs_bcachefs::Filesystem;
use fs_core::FileDevice;

fn scratch(test: &str) -> common::ScratchImage {
    let img = common::ScratchDir::new("path-components").into_image(format!("{test}.img"));
    common::copy_sparse(common::fixture("default.img"), &img);
    img
}

#[test]
fn dot_and_dotdot_are_lexical_components_not_stored_dirents() {
    let img = scratch("lexical-dots");
    let mut w = Writer::open(FileDevice::open_rw(&img).unwrap()).unwrap();
    let d = w.mkdir(ROOT_INO, b"d", 0o755).unwrap();
    let sub = w.mkdir(d, b"sub", 0o755).unwrap();
    let wrong = w.mkdir(ROOT_INO, b"wrong", 0o755).unwrap();
    let file = w.create_file(d, b"file", b"lexical", 0o644).unwrap();
    let wrong_file = w.create_file(wrong, b"file", b"misleading", 0o644).unwrap();
    drop(w);
    assert_ne!(sub, 0);
    assert_ne!(file, wrong_file);

    // Plant a `..` dirent in `/d` pointing at `/wrong`. A lexical lookup of
    // `/d/..` is the root; one that looks up the stored name reaches `/wrong`.
    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    let dir = fs.inode(d).unwrap();
    let slot = name_hash(dir.hash_type(), dir.hash_seed, b"..").expect("known hash");
    drop(fs);
    let malicious = Bkey {
        key_type: key_type::DIRENT,
        size: 0,
        version_hi: 0,
        version_lo: 0,
        pos: pos(d, slot),
        value: Dirent {
            dir: d,
            name: b"..".to_vec(),
            inum: wrong,
            d_type: 4,
        }
        .encode_value(),
    };
    let mut w = Writer::open(FileDevice::open_rw(&img).unwrap()).unwrap();
    w.insert(btree_id::DIRENTS, vec![malicious]).unwrap();
    drop(w);

    let fs = Filesystem::open(FileDevice::open(&img).unwrap()).unwrap();
    assert_eq!(
        fs.resolve("/d/..").unwrap().ino,
        ROOT_INO,
        "a stored `..` dirent redirected `/d/..`"
    );
    let n = fs.resolve("/d/sub/../file").unwrap();
    assert_eq!(n.ino, file, "lexical parent of /d/sub is /d");
    assert_eq!(fs.read_at(n).unwrap(), b"lexical");
    assert_eq!(fs.resolve("/d/./file").unwrap().ino, file);
    assert_eq!(fs.resolve("/../../d/file").unwrap().ino, file);
}
