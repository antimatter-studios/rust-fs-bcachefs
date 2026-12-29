# Accounting counters: what each one counts, and what measures it

Issue #701 asks that every accounting counter this checker judges has a stated contribution
rule, and that the rule was read from the reference checker (the newest bcachefs-tools release or snapshot
resolved at run time, `fsck -n`)
and not from this crate. This page is the map from counter to rule to the test that holds it.
A test named here compares this checker with the reference on a changed copy of a
reference-made image, so the rule cannot drift to what our own reader happens to say. The
guest tests run under `chore test:vm`; the unit tests run anywhere.

The reference prints `accounting mismatch for <counter>: got <a> should be <b>`; this checker
reports `accounting_mismatch`, `accounting_underflow` or `reflink_refcount` for the same cause.

| Counter | What contributes | Absent or malformed input | Guest test (this checker against the reference) |
|---|---|---|---|
| bucket dirty, cached and stripe sectors (`alloc_v4`) | the reserved superblock spans, journal, btree nodes and live sectors of extents in the bucket. A compressed piece contributes its rounded-up share of stored sectors. The measured single-device fixtures have zero cached and stripe sectors. | a bucket with sectors and no alloc key, or the wrong data type; an `alloc_v4` value whose size does not fit its fields | `both_checkers_reject_a_bucket_counter_that_disagrees_with_the_bucket`, `both_checkers_reject_a_metadata_bucket_with_a_wrong_or_missing_alloc_key`, `both_checkers_reject_alloc_v4_values_that_do_not_fit_their_fields`, `both_checkers_reject_a_wrong_alloc_stripe_sector_count`, `a_shared_extent_sector_is_reported_when_bucket_totals_balance` |
| stale references (backpointers, bucket generation) | sum the sectors of backpointers at the bucket's generation. With an alloc key, judge the stale reference when that sum is neither zero nor the dirty-sector count, excluding superblock and journal buckets. | a backpointer in a bucket with no alloc key; a `bucket_gens` key that no longer covers its buckets | `both_checkers_judge_a_backpointer_generation_beside_its_bucket`, `both_checkers_judge_a_stale_backpointer_by_the_bucket_it_is_in`, `both_checkers_report_buckets_a_changed_bucket_gens_key_no_longer_covers` |
| device accounting (`dev_data_type`) | from the first usable bucket, each alloc key of that data type contributes one bucket, its dirty sectors, and its unused sectors when partly occupied. Usable buckets without an allocated type contribute only to the free bucket count. | a counter with a byte past its data type, or five counters | `a_device_accounting_out_of_step_with_the_alloc_keys_is_reported` (`oracle_check_alloc.rs`), `both_checkers_reject_a_dev_data_type_key_with_five_counters` |
| replicas | sectors by replica set and data type. The measured single-device case uses the dirty sectors of the alloc keys. | a key naming a missing device, requiring no copies, or an unknown data type | `oracle_check_replicas_accounting.rs` (four cases), `both_checkers_reject_replicas_counters_that_disagree_with_allocations` |
| underflow (any counter) | a merged total below zero is an underflow, except on an `inum` key (kind 8), whose sign the reference does not judge | a negative total through the writer, on every counter of the key | `both_checkers_reject_a_negative_accounting_counter`, `both_checkers_accept_a_negative_inum_accounting_counter`; unit `a_negative_total_is_an_underflow_except_on_an_inum_key` |
| `nr_inodes` | the inodes the filesystem holds | a key with a snapshot, an offset, no counter or four counters | `oracle_check_inode_count.rs`, `both_checkers_reject_an_nr_inodes_key_with_*` |
| per-snapshot btree counters (keys, bytes, data sectors) | each key at the exact snapshot contributes one key and 40 bytes plus its value length. Deleted keys, ordinary whiteouts and extent whiteouts are excluded. A `hash_whiteout` contributes one key and 40 bytes. Dirents and inline data contribute zero data sectors. | a counter of a btree with no id | `both_checkers_reject_a_per_snapshot_key_count_out_of_step`, `both_checkers_count_hash_whiteouts_in_snapshot_accounting`, `both_checkers_reject_a_per_snapshot_counter_of_a_btree_with_no_id`, `a_changed_per_snapshot_data_sector_counter_is_reported` |
| per-btree node counts | node count times node size in sectors, total node count and interior node count | a changed dirents node count | `a_btree_accounting_out_of_step_with_its_nodes_is_reported`, `a_changed_dirents_node_count_is_reported` |
| compression totals | each extent stored with that compression type: one extent, the crc entry's uncompressed and compressed sizes | each word changed alone, and all three together (PR #850) | `both_checkers_reject_a_compression_counter_out_of_step` (PR #850); unit `a_compression_counter_is_what_its_extents_add_up_to` |
| `reflink_v` refcount | every `reflink_p` pointer to it, over `idx - front_pad .. idx + size + back_pad` | `front_pad` and `back_pad` each set to 1 (PR #851) | `both_checkers_count_a_reflink_pointers_pads_in_the_refcount` (PR #851) |

## Damaged nodes

A node the reference reads as clean must not produce an accounting finding here, and a node it
refuses must. The measured cases are the `inum` totals (kind 8) above, which an earlier version of
this checker called underflows on damaged nodes the reference accepted, and
`where_the_reference_finds_damage_this_checker_does_too`, which damages the dirents node itself.

## What is not measured

The compression check is limited to the measured single-pointer case. The reference
contribution of a compressed indirect extent or an extent with multiple pointers
is open. Data-sector contributions for snapshot key types other than dirents and
inline data are also open. The bucket-counter measurements cover single-device
fixtures without an erasure-coded stripe.

The original reference observations and control cases are recorded in
[the clean-room notes](clean-room.md#a-buckets-sector-counters-srccheckbucket_sectorsrs-380),
including [stale backpointers](clean-room.md#a-stale-backpointer-s3-s4-s8-433-563),
[replica sectors](clean-room.md#replicas-counters-against-held-sectors-s3-497),
[snapshot keys](clean-room.md#per-snapshot-btree-counters-163-2026-10-27),
[hash whiteouts](clean-room.md#hash-whiteout-snapshot-counts-415-644-2026-11-16),
and [compression](clean-room.md#a-compression-counter-against-its-extents-616).
