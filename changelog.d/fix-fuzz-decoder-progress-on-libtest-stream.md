### Fixed

- The fuzz-decoder tests print their progress on the same stream libtest writes
  its own lines to, so the CI runner cannot splice the two: `test … ...` goes to
  stdout, and the progress line went to stderr, where the runner's merge of the
  two streams produced `test every_inode_seed_round_trips_byte_for_byte ...
  replaying oksuperblock` and `/test every_key_seed_decodes_as_its_kind ...
  crc64ok` in run 49267836615. Two of the eight outcomes were unreadable, and
  the unit tier refused the log with `ran 8 tests but 6 outcomes were found`.
