//! The scratch directory guard removes its copies on a normal return and
//! while a panic unwinds, and removes nothing but its own path (#235).

mod common;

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
    let sibling = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "rust-fs-bcachefs-guard-sibling-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(sibling.join("keep.img"), b"keep").unwrap();
    drop(ScratchDir::new("guard-own"));
    assert!(
        sibling.join("keep.img").exists(),
        "a guard removed a path it did not own"
    );
    std::fs::remove_dir_all(&sibling).unwrap();
}
