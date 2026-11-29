//! The passphrase fixture is a complete filesystem (#327, part of #273).
//!
//! `encrypted-passphrase.img` is the image the passphrase unlock (#273) is
//! learned from, so it must hold the same tree as `encrypted.img`, not only
//! the formatter's initial superblocks (docs/clean-room.md, "Encryption:
//! the crypt field"). These tests check it was shut down cleanly and that
//! the reference implementation, given the recorded passphrase, reads the
//! source tree from it.

use crate::common;

use common::{fixture, fixtures_dir, manifest, read_text};
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

/// The image carries a clean field saying it was shut down cleanly, which
/// an image of superblocks only does not.
#[test]
fn the_passphrase_image_was_shut_down_cleanly() {
    let record = read_text("encrypted-passphrase.format.txt");
    let dev = FileDevice::open(fixture("encrypted-passphrase.img")).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    assert!(
        sb.is_clean(),
        "encrypted-passphrase.img is not marked clean: it holds no complete filesystem:\n{record}"
    );
}

/// The reference implementation, unlocked with the recorded passphrase and
/// mounted over a copy of the image, reads the same tree from it as the
/// source tree `encrypted.img` was formatted from.
#[test]
fn the_reference_reads_the_source_tree_with_the_recorded_passphrase() {
    let record = read_text("encrypted-passphrase.mounted.txt");
    assert!(
        fixtures_dir()
            .join("encrypted-passphrase.mounted.json")
            .exists(),
        "the reference implementation did not read encrypted-passphrase.img:\n{record}"
    );
    let view = |set: &str| -> Vec<String> {
        manifest(set)
            .into_iter()
            .map(|e| {
                format!(
                    "{} {} {:o} {:?} {:?} {:?}",
                    e.path, e.kind, e.mode, e.size, e.sha256, e.target
                )
            })
            .collect()
    };
    let (want, theirs) = (view("encrypted"), view("encrypted-passphrase.mounted"));
    assert!(!want.is_empty(), "the source tree's manifest names nothing");
    if let Some(i) = (0..want.len().max(theirs.len())).find(|&i| want.get(i) != theirs.get(i)) {
        panic!(
            "entry {i}: the source tree's {:?}, the reference mount's {:?}\n{record}",
            want.get(i),
            theirs.get(i)
        );
    }
}

#[test]
fn the_passphrase_opens_every_file_with_the_reference_bytes() {
    use fs_bcachefs::Filesystem;
    use sha2::{Digest, Sha256};

    let open_device = || FileDevice::open(fixture("encrypted-passphrase.img")).unwrap();
    let passphrase = std::fs::read(fixture("encrypted-passphrase.passphrase")).unwrap();
    let fs = Filesystem::open_with_passphrase(open_device(), &passphrase)
        .unwrap_or_else(|e| panic!("recorded passphrase: {e}"));
    let mut files = 0;
    for e in manifest("encrypted")
        .into_iter()
        .filter(|e| e.kind == "file")
    {
        let inode = fs.lookup(&e.path).unwrap();
        let data = fs.read(inode).unwrap();
        assert_eq!(Some(data.len() as u64), e.size, "{}: size", e.path);
        assert_eq!(
            Some(format!("{:x}", Sha256::digest(&data))),
            e.sha256,
            "{}: contents",
            e.path
        );
        files += 1;
    }
    assert!(files > 0);
    for (result, message) in [
        (Filesystem::open(open_device()), "passphrase is required"),
        (
            Filesystem::open_with_passphrase(open_device(), b"wrong"),
            "incorrect passphrase",
        ),
    ] {
        assert!(
            result
                .err()
                .is_some_and(|e| e.to_string().contains(message)),
            "expected {message}"
        );
    }
}

#[test]
fn the_c_abi_mounts_and_reads_the_sealed_image() {
    use fs_bcachefs::capi::*;
    use sha2::{Digest, Sha256};
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    let image = fixture("encrypted-passphrase.img");
    let path = CString::new(image.as_os_str().as_bytes()).unwrap();
    let passphrase =
        CString::new(std::fs::read(fixture("encrypted-passphrase.passphrase")).unwrap()).unwrap();
    unsafe {
        for (key, message) in [
            (std::ptr::null(), "passphrase is required"),
            (c"wrong".as_ptr(), "incorrect passphrase"),
        ] {
            assert!(fs_bcachefs_mount_with_passphrase(path.as_ptr(), key).is_null());
            let err = CStr::from_ptr(fs_bcachefs_last_error()).to_str().unwrap();
            assert!(err.contains(message), "{err}");
        }
        let fs = fs_bcachefs_mount_with_passphrase(path.as_ptr(), passphrase.as_ptr());
        assert!(
            !fs.is_null(),
            "{:?}",
            CStr::from_ptr(fs_bcachefs_last_error())
        );
        let mut files = 0;
        for e in manifest("encrypted")
            .into_iter()
            .filter(|e| e.kind == "file")
        {
            let name = CString::new(e.path.as_str()).unwrap();
            let size = usize::try_from(e.size.unwrap()).unwrap();
            let mut data = vec![0u8; size + 1];
            let got = fs_bcachefs_read_file(
                fs,
                name.as_ptr(),
                data.as_mut_ptr().cast(),
                0,
                data.len() as u64,
            );
            assert_eq!(got, size as i64, "{}: size", e.path);
            assert_eq!(
                Some(format!("{:x}", Sha256::digest(&data[..size]))),
                e.sha256,
                "{}: contents",
                e.path
            );
            files += 1;
        }
        fs_bcachefs_umount(fs);
        assert!(files > 0);
    }
}
