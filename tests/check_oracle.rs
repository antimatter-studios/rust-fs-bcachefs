//! The checker against the reference checker, on damaged copies of a
//! fixture, INSIDE the harness guest only (`chore test:vm`); anywhere else
//! it fails naming that. Nothing skips. Wherever the reference finds a
//! problem, this crate's checker must find one too.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::{ScratchDir, ScratchImage};

use fs_bcachefs::bkey::{self, BkeyFormat};
use fs_bcachefs::btree::{btree_id, NodePtr};
use fs_bcachefs::check::check;
use fs_bcachefs::superblock::Superblock;
use fs_core::FileDevice;

fn fixture(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(".vm-share/fixtures")
        .join(name);
    assert!(
        p.exists(),
        "{} is missing: build the fixtures with `chore fixtures`",
        p.display()
    );
    p
}

/// The chroot the reference tools live in (scripts/vm-setup.sh).
const REF_ROOT: &str = "/srv/ref-trixie";

/// The reference tools' chroot sees `dir` at the same absolute path: the
/// test runner (scripts/test-scratch-run.sh, with FLTH_GUEST=1) bind-mounts
/// the run's scratch root there. The same directory, not merely one of the
/// same name, so an image path means the same thing on both sides.
fn assert_seen_by_reference(dir: &ScratchDir) {
    use std::os::unix::fs::MetadataExt;
    let ours = std::fs::metadata(dir.path()).unwrap();
    let inside = dir
        .path()
        .strip_prefix("/")
        .map(|rel| Path::new(REF_ROOT).join(rel));
    let same = matches!(
        inside.as_ref().map(std::fs::metadata),
        Ok(Ok(theirs)) if theirs.dev() == ours.dev() && theirs.ino() == ours.ino()
    );
    assert!(
        same,
        "{} is not visible inside {REF_ROOT}: run these tests through scripts/test-scratch-run.sh in the guest",
        dir.path().display()
    );
}

/// A damaged copy of the fixture in a private scratch directory, removed
/// when the returned image is dropped, which the reference tools' chroot
/// sees at the same path.
fn damaged(name: &str, damage: impl FnOnce(&mut Vec<u8>, u64)) -> ScratchImage {
    assert!(
        Path::new("/usr/local/bin/bcachefs-ref").exists(),
        "the reference checker is not here: this runs inside the harness guest (`chore test:vm`)"
    );
    let src = fixture("default.img");
    let sb = Superblock::read(&FileDevice::open(&src).unwrap()).unwrap();
    let r = sb
        .btree_roots()
        .unwrap()
        .into_iter()
        .find(|r| r.btree_id == btree_id::DIRENTS)
        .unwrap();
    let k = bkey::decode(
        &r.key,
        &BkeyFormat {
            key_u64s: 5,
            nr_fields: 6,
            bits: [0; 6],
            field_offset: [0; 6],
        },
    )
    .unwrap();
    let node = NodePtr::from_key(&k).unwrap().ptrs[0].offset * 512;
    let mut b = std::fs::read(&src).unwrap();
    damage(&mut b, node);
    let dir = ScratchDir::new("check-oracle");
    assert_seen_by_reference(&dir);
    let file = format!("{name}.img");
    std::fs::write(dir.join(&file), &b).unwrap();
    dir.into_image(file)
}

/// Whether the reference checker found anything: a failing status, or an
/// error it reported and fixed nothing about (`-n`).
fn reference_finds_a_problem(img: &Path) -> (bool, String) {
    let out = Command::new("bcachefs-ref")
        .args(["fsck", "-n", img.to_str().unwrap()])
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    // Any line naming an error, but not the options line, whose
    // `errors=`/`fix_errors=` is no finding.
    let named = text.lines().any(|l| {
        !l.trim_start().starts_with("with options") && (l.contains("error") || l.contains("fixing"))
    });
    (!out.status.success() || named, text)
}

#[test]
fn where_the_reference_finds_damage_this_checker_does_too() {
    let cases = [
        damaged("node-header", |b, node| b[(node + 40) as usize] ^= 0xff),
        damaged("node-first-bset", |b, node| {
            // Find the first bset that holds keys and damage its first key.
            let at = node as usize;
            let mut off = 512;
            while u16::from_le_bytes([b[at + off + 16 + 22], b[at + off + 16 + 23]]) == 0 {
                off += 512;
            }
            b[at + off + 16 + 24 + 8] ^= 0xff;
        }),
    ];
    for img in &cases {
        let (theirs, text) = reference_finds_a_problem(img);
        assert!(
            theirs,
            "{}: the reference found nothing, so this case proves nothing:\n{text}",
            img.display()
        );
        let ours = check(&FileDevice::open(img).unwrap()).unwrap();
        assert!(
            !ours.clean(),
            "{}: the reference found damage this checker did not:\n{text}",
            img.display()
        );
    }
    // And on an undamaged copy, both are clean. A scratch copy: the
    // reference tools run in a chroot that sees the run's scratch root and
    // /share, not /repo.
    let clean = damaged("undamaged", |_, _| {});
    let (theirs, text) = reference_finds_a_problem(&clean);
    assert!(
        !theirs,
        "the reference finds a problem in the fixture:\n{text}"
    );
    assert!(check(&FileDevice::open(&clean).unwrap()).unwrap().clean());
}
