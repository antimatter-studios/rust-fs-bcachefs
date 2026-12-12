//! Salvage's plan and materialize verbs (src/salvage/materialize.rs) on the
//! steps a reference-formatter fixture's own files never produce: lost,
//! reflinked, undecodable and inline pieces, unwritten extents, pieces past
//! the size, source ranges past the device or longer than one read,
//! checksummed extents that decode short or not at all, and a sink that
//! refuses its bytes. Each plan is read from `default.img`.

use crate::common;

use common::fixture;
use fs_bcachefs::extent::{Crc, DataExtent, Ptr};
use fs_bcachefs::salvage::{
    ExtentPiece, ExtentWalk, PieceKind, Plan, PlanStep, RangeSource, Salvage, WalkEnd,
};
use fs_core::{BlockRead, FileDevice};
use std::io;

fn device() -> (Salvage, FileDevice) {
    let dev = FileDevice::open(fixture("default.img")).unwrap();
    let s = Salvage::open(&dev).unwrap();
    (s, dev)
}

fn extent(sector: u64, crc: Option<Crc>) -> DataExtent {
    DataExtent {
        file_start: 0,
        len: 1,
        ptr: Ptr {
            dev: 0,
            offset: sector,
            gen: 0,
            flags: 0,
        },
        crc,
        skip: 0,
    }
}

/// A one-sector crc entry with no checksum and no compression, or with the
/// checksum type given.
fn crc(csum_type: u8) -> Crc {
    Crc {
        compressed_size: 1,
        uncompressed_size: 1,
        offset: 0,
        nonce: 0,
        csum_type,
        compression_type: 0,
        csum_hi: 0,
        csum_lo: 0,
    }
}

fn piece(file_offset: u64, length: u64, kind: PieceKind) -> ExtentPiece {
    ExtentPiece {
        file_offset,
        length,
        kind,
        snapshot: 1,
        live: true,
        checksum_ok: true,
        node_offset: 0,
        journal_seq: 0,
        key_at: 0,
        key_bytes: 0,
        inline_at: None,
    }
}

fn data(e: DataExtent, unwritten: bool) -> PieceKind {
    PieceKind::Data {
        device_offset: e.ptr.offset * 512,
        stored_bytes: 512,
        compression: 0,
        csum_type: e.crc.map_or(0, |c| c.csum_type),
        extent: e,
        data_skip: 0,
        unwritten,
        poisoned: false,
    }
}

fn walk(size: u64, pieces: Vec<ExtentPiece>) -> ExtentWalk {
    ExtentWalk {
        ino: 4096,
        snapshot: 1,
        size,
        pieces,
        holes: Vec::new(),
        conflicts: Vec::new(),
        unreadable: Vec::new(),
        end: WalkEnd::Incomplete,
    }
}

#[test]
fn a_plan_names_every_piece_kind_and_fills_the_gaps_with_zeros() {
    let (s, _dev) = device();
    let w = walk(
        10_000,
        vec![
            piece(100, 50, PieceKind::Inline(b"inline".to_vec())),
            piece(150, 512, data(extent(8, None), true)),
            piece(662, 512, data(extent(8, None), false)),
            piece(1174, 512, data(extent(8, Some(crc(0))), false)),
            piece(1686, 10, PieceKind::Zeros),
            piece(1696, 20, PieceKind::Lost),
            piece(1716, 30, PieceKind::Reflink { index: 7 }),
            piece(1746, 40, PieceKind::Undecodable("a bad value".into())),
            // Runs past the size: clipped.
            piece(9_990, 100, PieceKind::Zeros),
            // Starts past the size: dropped.
            piece(20_000, 5, PieceKind::Lost),
        ],
    );
    let plan = s.plan(&w);
    assert_eq!(plan.length(), 10_000);
    let steps = &plan.steps;
    assert_eq!(steps[0], PlanStep::Zeros { length: 100 });
    match &steps[1] {
        PlanStep::Literal(b) => {
            assert_eq!(b.len(), 50);
            assert_eq!(&b[..6], b"inline");
            assert!(b[6..].iter().all(|&x| x == 0));
        }
        other => panic!("inline piece planned as {other:?}"),
    }
    assert_eq!(steps[2], PlanStep::Zeros { length: 512 }, "unwritten");
    assert_eq!(
        steps[3],
        PlanStep::Source {
            offset: 8 * 512,
            length: 512
        }
    );
    assert!(matches!(
        steps[4],
        PlanStep::Extent {
            skip: 0,
            length: 512,
            ..
        }
    ));
    assert_eq!(steps[5], PlanStep::Zeros { length: 10 });
    match &steps[6] {
        PlanStep::Missing { length: 20, why } => assert!(why.contains("lost"), "{why}"),
        other => panic!("lost piece planned as {other:?}"),
    }
    match &steps[7] {
        PlanStep::Missing { length: 30, why } => assert!(why.contains("index 7"), "{why}"),
        other => panic!("reflink piece planned as {other:?}"),
    }
    assert_eq!(
        steps[8],
        PlanStep::Missing {
            length: 40,
            why: "a bad value".into()
        }
    );
    // The gap to the clipped piece, the clipped piece, and nothing after.
    assert_eq!(
        steps[9],
        PlanStep::Zeros {
            length: 9_990 - 1_786
        }
    );
    assert_eq!(steps[10], PlanStep::Zeros { length: 10 });
    assert_eq!(steps.len(), 11);
}

#[test]
fn an_empty_walk_plans_its_whole_size_as_zeros() {
    let (s, _dev) = device();
    let plan = s.plan(&walk(4096, Vec::new()));
    assert_eq!(plan.steps, vec![PlanStep::Zeros { length: 4096 }]);
    assert_eq!(s.plan(&walk(0, Vec::new())), Plan::default());
}

#[test]
fn every_step_writes_its_length_and_says_where_it_came_from() {
    let (s, dev) = device();
    let size = dev.size_bytes();
    let mut first = vec![0u8; 512];
    dev.read_at(8 * 512, &mut first).unwrap();
    let plan = Plan {
        steps: vec![
            PlanStep::Source {
                offset: 8 * 512,
                length: 512,
            },
            PlanStep::Literal(b"abc".to_vec()),
            PlanStep::Zeros { length: 7 },
            PlanStep::Missing {
                length: 5,
                why: "nothing has it".into(),
            },
            // A zero-length step writes nothing and records no range.
            PlanStep::Zeros { length: 0 },
            // Past the end of the device: zeros, reported missing.
            PlanStep::Source {
                offset: size - 100,
                length: 200,
            },
        ],
    };
    let mut out = Vec::new();
    let report = s.materialize(&dev, &plan, &mut out).unwrap();
    assert_eq!(report.written, 512 + 3 + 7 + 5 + 200);
    assert_eq!(out.len() as u64, report.written);
    assert_eq!(&out[..512], &first[..]);
    assert_eq!(&out[512..515], b"abc");
    assert!(out[515..].iter().all(|&b| b == 0));

    let sources: Vec<_> = report.ranges.iter().map(|r| r.source.clone()).collect();
    assert_eq!(sources.len(), 5, "{sources:?}");
    assert_eq!(sources[0], RangeSource::Source(8 * 512));
    assert_eq!(sources[1], RangeSource::Literal);
    assert_eq!(sources[2], RangeSource::Zeros);
    assert_eq!(sources[3], RangeSource::Missing("nothing has it".into()));
    match &sources[4] {
        RangeSource::Missing(why) => assert!(why.contains("run past the device"), "{why}"),
        other => panic!("a read past the device came from {other:?}"),
    }
    let offsets: Vec<u64> = report.ranges.iter().map(|r| r.output_offset).collect();
    assert_eq!(offsets, vec![0, 512, 515, 522, 527]);
    assert!(!report.is_complete());
    assert_eq!(report.missing().count(), 2);
}

#[test]
fn a_source_longer_than_one_read_is_copied_in_chunks() {
    let (s, dev) = device();
    let length = (1u64 << 20) + 4096;
    let plan = Plan {
        steps: vec![PlanStep::Source { offset: 0, length }],
    };
    let mut out = Vec::new();
    let report = s.materialize(&dev, &plan, &mut out).unwrap();
    assert_eq!(report.written, length);
    assert!(report.is_complete());
    assert_eq!(report.ranges.len(), 2);
    assert_eq!(report.ranges[0].source, RangeSource::Source(0));
    assert_eq!(report.ranges[1].source, RangeSource::Source(1 << 20));
    let mut want = vec![0u8; length as usize];
    dev.read_at(0, &mut want).unwrap();
    assert_eq!(out, want);
}

#[test]
fn a_checksummed_extent_is_read_through_its_crc_or_reported_missing() {
    let (s, dev) = device();
    let mut sector = vec![0u8; 512];
    dev.read_at(8 * 512, &mut sector).unwrap();
    let past_end = dev.size_bytes() / 512 + 10;
    let plan = Plan {
        steps: vec![
            // Decodes: its live window is written.
            PlanStep::Extent {
                extent: extent(8, Some(crc(0))),
                skip: 100,
                length: 50,
            },
            // Decodes, but to fewer bytes than the window asks.
            PlanStep::Extent {
                extent: extent(8, Some(crc(0))),
                skip: 500,
                length: 100,
            },
            // Stored past the end of the device.
            PlanStep::Extent {
                extent: extent(past_end, Some(crc(0))),
                skip: 0,
                length: 64,
            },
            // A checksum type the reader does not know.
            PlanStep::Extent {
                extent: extent(8, Some(crc(15))),
                skip: 0,
                length: 32,
            },
        ],
    };
    let mut out = Vec::new();
    let report = s.materialize(&dev, &plan, &mut out).unwrap();
    assert_eq!(report.written, 50 + 100 + 64 + 32);
    assert_eq!(&out[..50], &sector[100..150]);
    assert!(out[50..].iter().all(|&b| b == 0));
    assert_eq!(report.ranges[0].source, RangeSource::Extent(8 * 512));
    let why: Vec<String> = report.ranges[1..]
        .iter()
        .map(|r| match &r.source {
            RangeSource::Missing(w) => w.clone(),
            other => panic!("a failed extent came from {other:?}"),
        })
        .collect();
    assert!(
        why[0].contains("decodes to 512 bytes, short of 100"),
        "{}",
        why[0]
    );
    assert!(why[1].contains("past the end of the device"), "{}", why[1]);
    assert!(why[2].contains("checksum type 15"), "{}", why[2]);
}

/// A sink that takes `room` bytes and refuses the rest.
struct Full {
    room: usize,
}

impl io::Write for Full {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.room == 0 {
            return Err(io::Error::new(io::ErrorKind::StorageFull, "full"));
        }
        let n = buf.len().min(self.room);
        self.room -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn only_a_sink_that_refuses_its_bytes_fails_a_materialization() {
    let (s, dev) = device();
    let steps = [
        PlanStep::Source {
            offset: 0,
            length: 64,
        },
        PlanStep::Source {
            offset: dev.size_bytes(),
            length: 64,
        },
        PlanStep::Extent {
            extent: extent(8, Some(crc(0))),
            skip: 0,
            length: 64,
        },
        PlanStep::Extent {
            extent: extent(8, Some(crc(15))),
            skip: 0,
            length: 64,
        },
        PlanStep::Zeros { length: 64 },
        PlanStep::Literal(vec![1; 64]),
        PlanStep::Missing {
            length: 64,
            why: "gone".into(),
        },
    ];
    for step in steps {
        let plan = Plan {
            steps: vec![step.clone()],
        };
        let err = s
            .materialize(&dev, &plan, &mut Full { room: 0 })
            .expect_err(&format!("{step:?} wrote to a full sink"));
        assert_eq!(err.kind(), io::ErrorKind::StorageFull, "{step:?}");
    }
}

#[test]
fn read_extent_refuses_a_range_past_the_device_and_reads_one_inside_it() {
    let (s, dev) = device();
    let size = dev.size_bytes();
    let mut buf = [0u8; 16];
    s.read_extent(&dev, size - 16, &mut buf).unwrap();
    let err = s.read_extent(&dev, size - 8, &mut buf).unwrap_err();
    assert!(err.to_string().contains("run past the device"), "{err}");
    let err = s.read_extent(&dev, u64::MAX - 4, &mut buf).unwrap_err();
    assert!(err.to_string().contains("run past the device"), "{err}");
}
