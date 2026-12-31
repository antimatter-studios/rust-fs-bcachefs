//! Integration cases backed by recorded oracle fixtures, including the C ABI.

#[cfg(feature = "ffi")]
#[path = "capi.rs"]
mod capi;
#[path = "oracle_aged.rs"]
mod oracle_aged;
#[path = "oracle_alloc_damage.rs"]
mod oracle_alloc_damage;
#[path = "oracle_bgcompress.rs"]
mod oracle_bgcompress;
#[path = "oracle_blacklist.rs"]
mod oracle_blacklist;
#[cfg(feature = "ffi")]
#[path = "oracle_capi.rs"]
mod oracle_capi;
#[cfg(all(feature = "write", feature = "ffi"))]
#[path = "oracle_capi_write.rs"]
mod oracle_capi_write;
#[path = "oracle_casefold.rs"]
mod oracle_casefold;
#[path = "oracle_check.rs"]
mod oracle_check;
#[path = "oracle_check_alloc.rs"]
mod oracle_check_alloc;
#[path = "oracle_check_alloc_v4.rs"]
mod oracle_check_alloc_v4;
#[path = "oracle_check_dirent_hash.rs"]
mod oracle_check_dirent_hash;
#[path = "oracle_check_inode_count.rs"]
mod oracle_check_inode_count;
#[path = "oracle_check_inode_metadata.rs"]
mod oracle_check_inode_metadata;
#[path = "oracle_check_journal_length.rs"]
mod oracle_check_journal_length;
#[path = "oracle_check_key_field_bytes.rs"]
mod oracle_check_key_field_bytes;
#[path = "oracle_check_key_fields.rs"]
mod oracle_check_key_fields;
#[path = "oracle_check_key_positions.rs"]
mod oracle_check_key_positions;
#[path = "oracle_check_key_types.rs"]
mod oracle_check_key_types;
#[path = "oracle_check_namespace.rs"]
mod oracle_check_namespace;
#[path = "oracle_check_overflow.rs"]
mod oracle_check_overflow;
#[path = "oracle_check_replicas_accounting.rs"]
mod oracle_check_replicas_accounting;
#[path = "oracle_check_snapshots.rs"]
mod oracle_check_snapshots;
#[path = "oracle_collisions.rs"]
mod oracle_collisions;
#[path = "oracle_conformance.rs"]
mod oracle_conformance;
#[path = "oracle_crafted_extent_size.rs"]
mod oracle_crafted_extent_size;
#[path = "oracle_crafted_inode_size.rs"]
mod oracle_crafted_inode_size;
#[path = "oracle_cursor.rs"]
mod oracle_cursor;
#[path = "oracle_cursor_end.rs"]
mod oracle_cursor_end;
#[path = "oracle_encode.rs"]
mod oracle_encode;
#[path = "oracle_encrypted.rs"]
mod oracle_encrypted;
#[path = "oracle_encrypted_compressed.rs"]
mod oracle_encrypted_compressed;
#[path = "oracle_encrypted_journal.rs"]
mod oracle_encrypted_journal;
#[path = "oracle_encrypted_passphrase.rs"]
mod oracle_encrypted_passphrase;
#[path = "oracle_encrypted_reads.rs"]
mod oracle_encrypted_reads;
#[path = "oracle_encrypted_unclean.rs"]
mod oracle_encrypted_unclean;
#[path = "oracle_encrypted_wide_macs.rs"]
mod oracle_encrypted_wide_macs;
#[path = "oracle_extent_entries.rs"]
mod oracle_extent_entries;
#[path = "oracle_failed_write.rs"]
mod oracle_failed_write;
#[path = "oracle_formats.rs"]
mod oracle_formats;
#[path = "oracle_fs.rs"]
mod oracle_fs;
#[path = "oracle_fs_api.rs"]
mod oracle_fs_api;
#[path = "oracle_inline_limit.rs"]
mod oracle_inline_limit;
#[path = "oracle_inode_fields.rs"]
mod oracle_inode_fields;
#[path = "oracle_journal.rs"]
mod oracle_journal;
#[path = "oracle_journal_roots.rs"]
mod oracle_journal_roots;
#[path = "oracle_journal_window.rs"]
mod oracle_journal_window;
#[path = "oracle_kernel.rs"]
mod oracle_kernel;
#[path = "oracle_materialize.rs"]
mod oracle_materialize;
#[path = "oracle_node_flags.rs"]
mod oracle_node_flags;
#[path = "oracle_node_header.rs"]
mod oracle_node_header;
#[path = "oracle_node_written.rs"]
mod oracle_node_written;
#[path = "oracle_path_components.rs"]
mod oracle_path_components;
#[path = "oracle_pointers.rs"]
mod oracle_pointers;
#[path = "oracle_primitive.rs"]
mod oracle_primitive;
#[path = "oracle_probes.rs"]
mod oracle_probes;
#[path = "oracle_read_range.rs"]
mod oracle_read_range;
#[path = "oracle_reconcile.rs"]
mod oracle_reconcile;
#[path = "oracle_refused.rs"]
mod oracle_refused;
#[path = "oracle_refused_local.rs"]
mod oracle_refused_local;
#[path = "oracle_salvage.rs"]
mod oracle_salvage;
#[path = "oracle_strhash.rs"]
mod oracle_strhash;
#[path = "oracle_subvolume_dirent.rs"]
mod oracle_subvolume_dirent;
#[path = "oracle_subvolume_states.rs"]
mod oracle_subvolume_states;
#[path = "oracle_superblock.rs"]
mod oracle_superblock;
#[path = "oracle_superblock_copies.rs"]
mod oracle_superblock_copies;
#[path = "oracle_tree.rs"]
mod oracle_tree;
#[path = "oracle_unlink_xattrs.rs"]
mod oracle_unlink_xattrs;
#[path = "oracle_unwritten.rs"]
mod oracle_unwritten;
#[path = "oracle_volume.rs"]
mod oracle_volume;
#[path = "oracle_write_cursor.rs"]
mod oracle_write_cursor;
#[path = "oracle_write_geometry.rs"]
mod oracle_write_geometry;
#[path = "oracle_write_large_offset.rs"]
mod oracle_write_large_offset;
#[path = "oracle_write_local.rs"]
mod oracle_write_local;
#[path = "oracle_write_partial.rs"]
mod oracle_write_partial;
#[path = "oracle_write_pieces.rs"]
mod oracle_write_pieces;
#[path = "oracle_write_sparse.rs"]
mod oracle_write_sparse;
#[path = "oracle_write_study.rs"]
mod oracle_write_study;
#[path = "oracle_write_superblock.rs"]
mod oracle_write_superblock;
#[path = "oracle_write_unwritten.rs"]
mod oracle_write_unwritten;
#[path = "oracle_xattr.rs"]
mod oracle_xattr;
#[path = "oracle_xattr_slots.rs"]
mod oracle_xattr_slots;
