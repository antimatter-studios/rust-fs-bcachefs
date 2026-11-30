# The three API layers

`volume::Volume<D>` implements rust-fs-core's `OpenVolume`, `VolumeAPI`,
`PrimitiveAPI`, and `FileAPI`. Its shared salvage adapter is
`salvage::adapter::BcachefsSalvage`. The native `Filesystem`, `primitive` functions,
and `Salvage` remain public. All three layers take a read-only `BlockRead`;
experimental writes use the separate `write` feature.

## Volume API

| Operation | Entry point |
|---|---|
| Recognize a bcachefs device and report declared size when available | `OpenVolume::probe` |
| Open a filesystem for normal file access | `OpenVolume::open` |
| Open damaged media with a parsable superblock header | `OpenVolume::open_for_salvage` |
| Read geometry, available superblock copies, and support information | `VolumeAPI` |
| Report superblock damage, broken live-tree pointers, and an unclean shutdown | `VolumeAPI::health` |

Both shared opens refuse encrypted volumes and report whether the master
key is sealed. They refuse multi-device volumes and report the device count.
The probe recognizes the format independently of those open restrictions.
The native `Filesystem::open` also refuses multi-device volumes. It reads
supported encrypted extents, including LZ4. For a sealed master key, use
`Filesystem::open_with_passphrase`; opening without a passphrase reports
that one is required.

## Primitive API

The shared `PrimitiveAPI::structures` exposes the locations and integrity
of superblock copies, the layout at sector 7, journal buckets, and live
btree roots. Use the native functions for format-specific evidence.

| Evidence | Entry point |
|---|---|
| Each located superblock copy, including unreadable or damaged copies | `primitive::survey_superblocks` |
| Node header, per-bset checksum verdicts, and decodable keys | `primitive::inspect_node` |
| Older and live node versions in a caller-supplied byte range | `primitive::scan_nodes` and `primitive::live_nodes` |
| Readable journal entries, torn or stale entries, and the roots they record | `primitive::survey_journal` |

A scan records unreadable ranges. Its callback can stop it and obtain the
offset at which to resume. Strict readers still enforce the integrity and
geometry needed for normal file access.

### Salvage

`PrimitiveAPI::adapter` returns the shared `BcachefsSalvage`; use
`Volume::bcachefs_salvage` to access its native `Salvage` implementation.
Candidate scans retain the inode, snapshot, and node evidence that
distinguishes live, superseded, and deleted candidates. Extent walks report
stored locations and encoding. Directory reconstruction records parent claims,
including orphans and conflicts, and damage reports retain readable evidence
around failed reads.

Native materialization writes a plan to a caller-supplied sink and reports
each range's provenance. A missing range can be zero-filled to preserve file
offsets. Its report still marks it as missing, and `is_complete()` returns
false. Genuine holes have their own zero-range provenance. Native salvage
plans report reflinked data as missing. Both salvage interfaces require a
single-device, unencrypted volume. The shared adapter lacks cluster-addressed
plan steps and alternate geometry hypotheses. `BcachefsSalvage::refusal`
reports why a directly constructed adapter cannot work with its source.

## File API

On a strict open, `FileAPI` exposes the root, directory entries with original
name bytes, metadata with link counts, positioned file reads, and symlink
target bytes. It refuses namespace operations on a salvage-only open. Use the
native `Filesystem` for direct subvolume and snapshot traversal, casefolded
or raw-byte lookup, extended attributes, and whole-file reads. The native
reader replays the journal in memory when it needs newer roots.

## Contract tests

- [Primitive oracle](../tests/oracle_primitive.rs) compares superblock, inode,
  and journal evidence with the reference and checks a resumed node scan.
- [Salvage oracle](../tests/oracle_salvage.rs) checks candidate provenance,
  missing ranges, refusal reasons, and materialized bytes.
- [Shared conformance](../tests/oracle_conformance.rs) exercises the core
  helpers on healthy and damaged copies of reference fixtures.
