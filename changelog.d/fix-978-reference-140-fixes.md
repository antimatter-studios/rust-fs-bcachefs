### Fixed

- **Inline data v2 is accepted only in the extents btree.** The checker now
  reports key type 40 (`inline_data_v2`) as invalid in every btree except
  extents, as reference 1.40 does, while type 40 remains valid there.

### Tests

- **The oracle tests follow reference 1.40's measured verdicts.** The key-type
  matrix, smaller-device size, journal-bucket thresholds, printed wording and
  upstream exit statuses are updated with the evidence recorded in
  `docs/clean-room.md`.
