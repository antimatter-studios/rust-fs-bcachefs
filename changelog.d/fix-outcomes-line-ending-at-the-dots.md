### Fixed

- A test whose own output starts on the line after its name is counted. libtest
  prints `test NAME ...` and ends the line there when the output begins below
  it, and the reader only recognised a pending test when a space followed the
  dots, so one test was never pending and the count then refused the log: run
  49255070937 failed the `unit (no tools, no fixtures)` job with
  `tmp/logs/unit.log: unittests src/lib.rs ran 181 tests but 180 outcomes were
  found`, the missing test being
  `journal::encrypted_tests::an_encrypted_entry_without_a_key_is_refused`.
