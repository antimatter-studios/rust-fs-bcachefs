//! The checker against the reference checker, on damaged copies of a
//! fixture, INSIDE the harness guest only (`chore test:vm`); anywhere else
//! it fails naming that. Nothing skips. Wherever the reference finds a
//! problem, this crate's checker must find one too.

use std::path::{Path, PathBuf};
use std::process::Command;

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

fn damaged(name: &str, damage: impl FnOnce(&mut Vec<u8>, u64)) -> PathBuf {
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
    std::fs::create_dir_all("/share/check-oracle").unwrap();
    let p = PathBuf::from(format!("/share/check-oracle/{name}.img"));
    std::fs::write(&p, &b).unwrap();
    p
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
    // And on an undamaged copy, both are clean. A copy under /share: the
    // reference tools run in a chroot that sees /share and not /repo.
    let clean = damaged("undamaged", |_, _| {});
    let (theirs, text) = reference_finds_a_problem(&clean);
    assert!(
        !theirs,
        "the reference finds a problem in the fixture:\n{text}"
    );
    assert!(check(&FileDevice::open(&clean).unwrap()).unwrap().clean());
}

/// The snapshot damage `tests/oracle_check_snapshots.rs` makes (#220),
/// judged by the reference checker itself: a snapshot tree naming a
/// subvolume that is not there, skiplist entries that are not ancestors,
/// a snapshot naming a tree that is not there or not its own, and a parent
/// cycle. The reference finds each, and this checker names each.
#[cfg(feature = "write")]
#[test]
fn where_the_reference_finds_snapshot_damage_this_checker_names_it() {
    use fs_bcachefs::btree;
    use fs_bcachefs::write::Writer;

    /// Btrees and key types (docs/clean-room.md, "Snapshots and
    /// subvolumes -- read"), and the kernel image's snapshots: `sv`'s
    /// (...292), its snapshot `snap`'s (...293) and their parent (...294).
    const SNAPSHOTS: u8 = 9;
    const SNAPSHOT_TREES: u8 = 15;
    const KEY_SNAPSHOT: u8 = 22;
    const KEY_SNAPSHOT_TREE: u8 = 31;
    const INTERIOR: u64 = u32::MAX as u64 - 1;
    const SV: u64 = u32::MAX as u64 - 3;
    const SNAP: u32 = u32::MAX - 2;

    /// A copy of fixture `src` under /share, with the key at `0:offset` of
    /// btree `id` changed by `change` through the writer.
    fn rewritten(
        name: &str,
        src: &str,
        (id, key_type, offset): (u8, u8, u64),
        change: impl FnOnce(&mut Vec<u8>),
    ) -> PathBuf {
        assert!(
            Path::new("/usr/local/bin/bcachefs-ref").exists(),
            "the reference checker is not here: this runs inside the harness guest (`chore test:vm`)"
        );
        std::fs::create_dir_all("/share/check-oracle").unwrap();
        let p = PathBuf::from(format!("/share/check-oracle/{name}.img"));
        std::fs::copy(fixture(src), &p).unwrap();
        let dev = FileDevice::open(&p).unwrap();
        let sb = Superblock::read(&dev).unwrap();
        let mut k = btree::walk(&dev, &sb, id)
            .unwrap()
            .into_iter()
            .find(|k| k.pos.inode == 0 && k.pos.offset == offset && k.key_type == key_type)
            .unwrap_or_else(|| panic!("{src}: btree {id} has no key at 0:{offset}"));
        change(&mut k.value);
        let mut w = Writer::open(FileDevice::open_rw(&p).unwrap()).unwrap();
        w.insert(id, vec![k]).unwrap();
        p
    }
    let snapshot = |offset| (SNAPSHOTS, KEY_SNAPSHOT, offset);
    let put = |at: usize, x: u64, width: usize| {
        move |v: &mut Vec<u8>| v[at..at + width].copy_from_slice(&x.to_le_bytes()[..width])
    };

    let cases = [
        (
            rewritten(
                "snap-tree-missing-subvol",
                "default.img",
                (SNAPSHOT_TREES, KEY_SNAPSHOT_TREE, 1),
                put(0, u64::MAX, 8),
            ),
            "snapshot_tree_to_missing_subvol",
        ),
        (
            rewritten(
                "snap-skiplist-other-tree",
                "kernel.img",
                snapshot(INTERIOR),
                put(32, u64::MAX, 8),
            ),
            "snapshot_bad_skiplist",
        ),
        (
            rewritten(
                "snap-skiplist-sibling",
                "kernel.img",
                snapshot(SV),
                put(28, SNAP.into(), 4),
            ),
            "snapshot_bad_skiplist",
        ),
        (
            rewritten(
                "snap-tree-missing",
                "kernel-rootsnap.img",
                snapshot(INTERIOR),
                put(16, 1, 8),
            ),
            "snapshot_to_bad_snapshot_tree",
        ),
        (
            rewritten("snap-tree-wrong", "kernel.img", snapshot(SV), put(20, 1, 4)),
            "snapshot_to_bad_snapshot_tree",
        ),
        (
            rewritten(
                "snap-parent-cycle",
                "kernel.img",
                snapshot(INTERIOR),
                put(4, SV, 4),
            ),
            "snapshot_to_bad_snapshot_tree",
        ),
    ];
    for (img, kind) in &cases {
        let (theirs, text) = reference_finds_a_problem(img);
        assert!(
            theirs,
            "{}: the reference found nothing, so this case proves nothing:\n{text}",
            img.display()
        );
        let ours = check(&FileDevice::open(img).unwrap()).unwrap();
        assert!(
            ours.problems.iter().any(|p| p.kind == *kind),
            "{}: the reference found damage this checker did not name as {kind}: {:?}\n{text}",
            img.display(),
            ours.problems
        );
    }
}

/// The snapshot cases damage their images through the writer: without it
/// they would vanish, and a case that does not run fails.
#[cfg(not(feature = "write"))]
#[test]
fn the_snapshot_cases_need_the_write_feature() {
    panic!("the snapshot cases need --features write, as scripts/guest-suite.sh runs them");
}
