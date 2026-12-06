//! The scratch directory guard removes its copies on a normal return and
//! while a panic unwinds, and removes nothing but its own path (#235).

use crate::common;

use common::ScratchDir;

#[test]
fn a_scratch_directory_is_removed_on_normal_return() {
    let path = {
        let dir = ScratchDir::new("guard-normal");
        std::fs::write(dir.join("image.img"), vec![0u8; 4096]).unwrap();
        assert!(dir.join("image.img").exists());
        dir.path().to_path_buf()
    };
    assert!(!path.exists(), "{} outlived its guard", path.display());
}

#[test]
fn a_scratch_directory_is_removed_while_a_panic_unwinds() {
    let path = std::sync::Mutex::new(None);
    let result = std::panic::catch_unwind(|| {
        let dir = ScratchDir::new("guard-unwind");
        std::fs::write(dir.join("image.img"), vec![0u8; 4096]).unwrap();
        *path.lock().unwrap() = Some(dir.path().to_path_buf());
        panic!("the test body failed");
    });
    assert!(result.is_err());
    let path = path.into_inner().unwrap().unwrap();
    assert!(
        !path.exists(),
        "{} outlived an unwinding guard",
        path.display()
    );
}

#[test]
fn a_scratch_directory_removes_only_its_own_path() {
    let sibling_owner = ScratchDir::new("guard-sibling");
    let sibling = sibling_owner.path();
    std::fs::write(sibling.join("keep.img"), b"keep").unwrap();
    drop(ScratchDir::new("guard-own"));
    assert!(
        sibling.join("keep.img").exists(),
        "a guard removed a path it did not own"
    );
}

#[test]
fn simultaneous_same_tag_directories_do_not_remove_each_others_images() {
    let first = ScratchDir::new("same-tag");
    std::fs::write(first.join("first.img"), b"first").unwrap();
    let second = ScratchDir::new("same-tag");
    std::fs::write(second.join("second.img"), b"second").unwrap();
    assert_ne!(first.path(), second.path());
    drop(second);
    assert_eq!(std::fs::read(first.join("first.img")).unwrap(), b"first");
}

#[test]
fn an_image_returned_by_a_helper_keeps_its_directory_alive() {
    fn image() -> common::ScratchImage {
        let image = ScratchDir::new("returned-image").into_image("image.img");
        std::fs::write(&image, b"kept until the caller finishes").unwrap();
        image
    }
    let image = image();
    let directory = image.parent().unwrap().to_path_buf();
    assert_eq!(
        std::fs::read(&image).unwrap(),
        b"kept until the caller finishes"
    );
    drop(image);
    assert!(!directory.exists());
}

#[test]
fn owned_directories_use_the_runners_root() {
    let expected = std::env::var_os("FS_BCACHEFS_TEST_SCRATCH_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")));
    let dir = ScratchDir::new("runner-root");
    assert_eq!(dir.path().parent(), Some(expected.as_path()));
}

#[test]
fn an_image_path_cannot_escape_its_owner() {
    let dir = ScratchDir::new("guard-boundary");
    assert!(std::panic::catch_unwind(|| dir.join("../outside.img")).is_err());
    assert!(std::panic::catch_unwind(|| dir.join("/outside.img")).is_err());
    assert!(dir.path().is_dir());
}

#[test]
fn image_comparison_reports_the_first_difference_across_chunks() {
    use sha2::{Digest, Sha256};

    const CHUNK: usize = 1 << 20;
    let dir = ScratchDir::new("image-comparison");
    let expected = dir.join("expected.img");
    let actual = dir.join("actual.img");
    let expected_bytes = vec![0x5a; CHUNK + 64];
    std::fs::write(&expected, &expected_bytes).unwrap();
    std::fs::write(&actual, &expected_bytes).unwrap();
    common::assert_files_equal(&expected, &actual, "equal images");
    let expected_digest: [u8; 32] = Sha256::digest(&expected_bytes).into();
    assert_eq!(common::sha256_file(&expected), expected_digest);

    let mut changed = expected_bytes;
    changed[CHUNK + 17] = 0xa5;
    std::fs::write(&actual, changed).unwrap();
    let failure = std::panic::catch_unwind(|| {
        common::assert_files_equal(&expected, &actual, "different images");
    })
    .unwrap_err();
    let message = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failure.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic");
    assert!(
        message.contains(&format!("offset {}", CHUNK + 17)),
        "the difference offset was not reported: {message}"
    );
}

/// The copy holds the source's bytes, its length even when it ends in zeros, and
/// no allocated blocks for its zero blocks (#504).
#[test]
fn a_sparse_copy_holds_the_same_bytes_in_fewer_blocks() {
    use std::os::unix::fs::MetadataExt;

    // APFS leaves no hole for a gap of a few MiB; this is the size of a fixture.
    const LEN: usize = 64 * 1024 * 1024;
    let dir = common::ScratchDir::new("sparse-copy");
    let (src, dst) = (dir.join("full.img"), dir.join("sparse.img"));
    let mut source = std::fs::File::create(&src).unwrap();
    let zeroes = vec![0; 1024 * 1024];
    for _ in 0..LEN / zeroes.len() {
        std::io::Write::write_all(&mut source, &zeroes).unwrap();
    }
    use std::io::{Seek, SeekFrom, Write};
    for (offset, byte) in [
        (0, 1),
        (1024 * 1024 - 1, 2),
        (1024 * 1024, 3),
        (3 * 1024 * 1024 + 17, 4),
    ] {
        source.seek(SeekFrom::Start(offset)).unwrap();
        source.write_all(&[byte]).unwrap();
    }
    source.sync_all().unwrap();
    drop(source);

    common::copy_sparse(&src, &dst);
    common::assert_files_equal(&src, &dst, "the sparse copy differs");
    let (full, sparse) = (
        std::fs::metadata(&src).unwrap().blocks(),
        std::fs::metadata(&dst).unwrap().blocks(),
    );
    assert!(
        sparse * 8 < full,
        "the copy holds {sparse} blocks against the source's {full}"
    );

    // A copy over an existing longer file leaves nothing of it.
    std::fs::write(&dst, vec![0xffu8; LEN + 4096]).unwrap();
    common::copy_sparse(&src, &dst);
    common::assert_files_equal(&src, &dst, "an old file survives");
}

/// A source with holes is copied through its data ranges (`SEEK_DATA`): the
/// copy holds the same bytes, unaligned data and a trailing hole included,
/// and no more blocks than the source has data (#759).
#[test]
fn a_sparse_copy_of_a_sparse_source_reads_only_its_data() {
    use std::io::{Seek, SeekFrom, Write};
    use std::os::unix::fs::MetadataExt;

    const LEN: u64 = 64 * 1024 * 1024;
    let dir = common::ScratchDir::new("sparse-source");
    let (src, dst) = (dir.join("holes.img"), dir.join("copy.img"));
    let mut source = std::fs::File::create(&src).unwrap();
    for (offset, bytes) in [
        (0u64, vec![1u8; 4096]),
        (5 * 1024 * 1024 + 123, vec![2u8; 10_000]),
        (33 * 1024 * 1024 - 7, vec![3u8; 14]),
        (40 * 1024 * 1024, vec![0u8; 8192]),
        (48 * 1024 * 1024 + 1, vec![4u8; 1]),
    ] {
        source.seek(SeekFrom::Start(offset)).unwrap();
        source.write_all(&bytes).unwrap();
    }
    source.set_len(LEN).unwrap();
    source.sync_all().unwrap();
    drop(source);

    common::copy_sparse(&src, &dst);
    common::assert_files_equal(&src, &dst, "the copy of a sparse source differs");
    assert_eq!(std::fs::metadata(&dst).unwrap().len(), LEN);
    let (source_blocks, copy_blocks) = (
        std::fs::metadata(&src).unwrap().blocks(),
        std::fs::metadata(&dst).unwrap().blocks(),
    );
    assert!(
        copy_blocks <= source_blocks,
        "the copy holds {copy_blocks} blocks against the source's {source_blocks}"
    );
}
