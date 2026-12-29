//! Free-space and backpointer damage (#163), planted on a copy of a fixture
//! through the writer's raw `insert`. Each case names the problem kind this
//! crate gives it and the finding the reference checker prints for it, as
//! the differential baseline records them (fuzz/differential-baseline.tsv).
//! The layouts are docs/clean-room.md's, "Allocating space". No reference
//! source.

use std::collections::BTreeMap;
use std::path::Path;

use fs_bcachefs::bkey::{Bkey, Bpos};
use fs_bcachefs::btree;
use fs_bcachefs::superblock::Superblock;
use fs_bcachefs::write::Writer;
use fs_core::FileDevice;

const ALLOC: u8 = 4;
const FREESPACE: u8 = 11;
const BACKPOINTERS: u8 = 13;
const BUCKET_GENS: u8 = 14;
const SET: u8 = 25;
const ALLOC_V4: u8 = 27;
const BACKPOINTER: u8 = 28;
const BUCKET_GENS_KEY: u8 = 30;
/// An alloc_v4 key's flags (byte 0 of word 1; bit 0 need_discard, bit 1
/// need_inc_gen), generation, oldest generation and data type.
const ALLOC_FLAGS: usize = 8;
const ALLOC_GEN: usize = 12;
const ALLOC_OLDEST_GEN: usize = 13;
const ALLOC_DATA_TYPE: usize = 14;

/// Each case: its name, the kind this crate reports, and the reference
/// checker's finding (compared without case).
pub const CASES: &[(&str, &str, &str)] = &[
    (
        "set",
        "bucket_incorrectly_set_in_freespace_btree",
        "bucket incorrectly set in freespace btree",
    ),
    (
        "hole",
        "hole_in_alloc_btree_missing_in_freespace_btree",
        "hole in alloc btree missing in freespace btree",
    ),
    (
        "unset",
        "bucket_incorrectly_unset_in_freespace_btree",
        "bucket incorrectly unset in freespace btree",
    ),
    (
        "nonexistent-device",
        "freespace_entry_for_nonexistent_bucket",
        "entry in freespace btree for nonexistant dev:bucket",
    ),
    (
        "backpointer",
        "backpointer_for_nonexistent_alloc_key",
        "backpointer for nonexistent alloc key",
    ),
];

/// Plant `case` in `img`, and return the text this crate's report of it
/// must carry in its detail.
pub fn plant(img: &Path, case: &str) -> String {
    let dev = FileDevice::open(img).unwrap();
    let sb = Superblock::read(&dev).unwrap();
    let member = sb.members().unwrap()[sb.dev_idx as usize].clone();
    let first = u64::from(member.first_bucket);
    let walk = |id: u8| btree::walk(&dev, &sb, id).unwrap();
    let alloc: BTreeMap<u64, Bkey> = walk(ALLOC)
        .into_iter()
        .filter(|k| k.key_type == ALLOC_V4 && k.pos.inode == 0)
        .map(|k| (k.pos.offset, k))
        .collect();
    let runs: Vec<Bkey> = walk(FREESPACE)
        .into_iter()
        .filter(|k| k.key_type == SET && k.pos.inode == 0)
        .collect();
    let start = |k: &Bkey| k.pos.offset - u64::from(k.size);
    // A run of two or more whose first bucket has never had an alloc key.
    let fresh = || {
        runs.iter()
            .find(|k| k.size >= 2 && !alloc.contains_key(&start(k)))
            .expect("the fixture has a freespace run starting at a bucket with no alloc key")
            .clone()
    };
    // A bucket strictly inside a run of three or more, with no alloc key: the
    // plant splits the run around it. A high one is chosen because the writer
    // takes buckets for the nodes it rewrites lowest first; the lowest free
    // bucket would be taken by the plant itself (fresh fixtures build for PR
    // #888, where default.img's run started at 173 and the ALLOC rewrite gave
    // that bucket a btree alloc key).
    let interior = || {
        for run in runs.iter().rev() {
            let (start, end) = (start(run), run.pos.offset);
            if run.size < 3 {
                continue;
            }
            if let Some(b) = ((start + 1)..(end - 1))
                .rev()
                .find(|b| !alloc.contains_key(b))
            {
                return (run.clone(), b);
            }
        }
        panic!("the fixture has a freespace run holding an interior bucket with no alloc key");
    };
    // A bucket that must still have no alloc key once the plant is written.
    let mut empty = None;
    // A bucket that must still be free in its alloc key and held by no run.
    let mut planted_free = None;
    let (writes, want): (Vec<(u8, Bkey)>, String) = match case {
        // A run grown by one bucket, onto a bucket in use.
        "set" => {
            let run = runs
                .iter()
                .find(|k| {
                    let s = start(k);
                    s > first
                        && alloc
                            .get(&(s - 1))
                            .is_some_and(|a| a.value[ALLOC_DATA_TYPE] != 0)
                })
                .expect("the fixture has a freespace run just above a bucket in use");
            let bucket = start(run) - 1;
            let grown = Bkey {
                size: run.size + 1,
                ..run.clone()
            };
            (vec![(FREESPACE, grown)], format!("bucket {bucket},"))
        }
        // A run shrunk by its first bucket, which has no alloc key.
        "hole" => {
            let run = fresh();
            let s = start(&run);
            let shrunk = Bkey {
                size: run.size - 1,
                ..run
            };
            (
                vec![(FREESPACE, shrunk)],
                format!("buckets {s}..{}:", s + 1),
            )
        }
        // A bucket inside a run, with an alloc key of data type free, and
        // no freespace run holding it.
        "unset" => {
            let (run, s) = interior();
            let run_start = start(&run);
            planted_free = Some(s);
            let model = alloc
                .values()
                .find(|a| a.value.len() >= 56 && a.value[ALLOC_DATA_TYPE] != 0)
                .expect("the fixture has an alloc key in use");
            let gen = walk(BUCKET_GENS)
                .into_iter()
                .find(|k| {
                    k.key_type == BUCKET_GENS_KEY && k.pos.inode == 0 && k.pos.offset == s >> 8
                })
                .map_or(0, |k| k.value[(s & 0xff) as usize]);
            let mut v = model.value.clone();
            // Free, as the reference leaves a discarded bucket: no journal
            // sequence, no sectors, need_discard and need_inc_gen clear.
            v[0..8].fill(0);
            v[ALLOC_FLAGS] &= !3;
            v[ALLOC_GEN] = gen;
            v[ALLOC_OLDEST_GEN] = gen;
            v[ALLOC_DATA_TYPE] = 0;
            v[16..24].fill(0);
            v[48..56].fill(0);
            let free = Bkey {
                pos: Bpos {
                    inode: 0,
                    offset: s,
                    snapshot: 0,
                },
                value: v,
                ..model.clone()
            };
            let left = Bkey {
                pos: Bpos {
                    offset: s,
                    ..run.pos
                },
                size: (s - run_start) as u32,
                ..run.clone()
            };
            let right = Bkey {
                size: (run.pos.offset - (s + 1)) as u32,
                ..run
            };
            (
                vec![(ALLOC, free), (FREESPACE, right), (FREESPACE, left)],
                format!("bucket {s}: free"),
            )
        }
        // A copy of a run on a device the filesystem does not have.
        "nonexistent-device" => {
            let run = runs.first().expect("the fixture has a freespace run");
            let moved = Bkey {
                pos: Bpos {
                    inode: 1,
                    ..run.pos
                },
                ..run.clone()
            };
            let want = format!("freespace run {} ", moved.pos);
            (vec![(FREESPACE, moved)], want)
        }
        // A copy of a backpointer in a bucket with no alloc key: the
        // highest free one, as the writer takes buckets for the nodes this
        // insert rewrites lowest first. The lowest would be given an alloc
        // key by the plant itself (merge-queue run 40766030184, where
        // default.img's lowest run started at bucket 341).
        "backpointer" => {
            let bp = walk(BACKPOINTERS)
                .into_iter()
                .find(|k| k.key_type == BACKPOINTER && k.pos.inode == 0)
                .expect("the fixture has a backpointer");
            let s = runs
                .iter()
                .rev()
                .map(|k| k.pos.offset - 1)
                .find(|b| !alloc.contains_key(b))
                .expect("the fixture has a free bucket with no alloc key");
            empty = Some(s);
            let moved = Bkey {
                pos: Bpos {
                    offset: (s * u64::from(member.bucket_size)) << 16,
                    ..bp.pos
                },
                ..bp
            };
            let want = format!("backpointer {}:", moved.pos);
            (vec![(BACKPOINTERS, moved)], want)
        }
        _ => panic!("unknown free-space case {case}"),
    };
    drop(dev);
    let mut w = Writer::open(FileDevice::open_rw(img).unwrap()).unwrap();
    for (id, k) in writes {
        w.insert(id, vec![k]).unwrap();
    }
    drop(w);
    if let Some(b) = empty {
        let dev = FileDevice::open(img).unwrap();
        let sb = Superblock::read(&dev).unwrap();
        assert!(
            !btree::walk(&dev, &sb, ALLOC)
                .unwrap()
                .iter()
                .any(|k| k.pos.inode == 0 && k.pos.offset == b),
            "{case}: the plant's own writes gave bucket {b} an alloc key"
        );
    }
    if let Some(b) = planted_free {
        let dev = FileDevice::open(img).unwrap();
        let sb = Superblock::read(&dev).unwrap();
        let alloc_key = btree::walk(&dev, &sb, ALLOC)
            .unwrap()
            .into_iter()
            .find(|k| k.key_type == ALLOC_V4 && k.pos.inode == 0 && k.pos.offset == b);
        assert!(
            alloc_key
                .as_ref()
                .is_some_and(|k| k.value.get(ALLOC_DATA_TYPE) == Some(&0)),
            "{case}: the plant's own writes did not leave bucket {b} free: {alloc_key:?}"
        );
        let held = btree::walk(&dev, &sb, FREESPACE)
            .unwrap()
            .into_iter()
            .any(|k| {
                k.key_type == SET && k.pos.inode == 0 && {
                    let end = k.pos.offset;
                    let start = end - u64::from(k.size);
                    b >= start && b < end
                }
            });
        assert!(
            !held,
            "{case}: the plant's own writes still hold bucket {b} in a freespace run"
        );
    }
    want
}
