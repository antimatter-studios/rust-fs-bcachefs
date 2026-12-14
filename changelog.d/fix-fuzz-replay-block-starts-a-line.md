### Fixed

- The fuzz-decoder replay progress is written once, starting on a line of its
  own. With `--nocapture` the progress and libtest's verdict share one stream,
  and libtest writes ` ... ` and `ok` as separate calls, so a progress line
  printed between them landed inside the verdict: run 49362596907 read `test
  every_key_seed_decodes_as_its_kind ... okreplaying superblock/crc64`, the
  tier no longer found that outcome at the end of its line, and the `unit (no
  tools, no fixtures)` job refused the log with `tests/fuzz_decoders.rs ran 8
  tests but 7 outcomes were found`.
