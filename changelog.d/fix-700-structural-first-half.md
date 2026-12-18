### Fixed

- The checker reports a cleanly shut down superblock whose btree root points at a bucket past the device's last, as `btree_root_ptr_past_last_bucket`, and reads no further, as the reference does; it no longer falls back to the journal's copy of the root and calls the image clean.
