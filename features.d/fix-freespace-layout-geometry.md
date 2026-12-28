## Writing (`--features write`)

| Untrusted freespace and superblock-layout geometry checked before a write: a free run past the member's buckets or over superblock metadata, or a layout copy past the device or overlapping another, is refused with the image unchanged | Refused | Unreleased (#984) | | `oracle_write_geometry.rs` |
