### Fixed

- **An alloc key at a snapshot is reported.** The checker now reports an
  `alloc_v4` key whose snapshot field is not zero as `bkey_snapshot_nonzero`,
  as the reference checker does; it used to call such an image clean.
