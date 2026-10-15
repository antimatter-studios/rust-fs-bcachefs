### Fixed

- **Oracle image copies no longer fill the disk (#235).** A test that
  copied a fixture image left the copy behind in a PID-named temp directory.
  The copy now lives in a scratch directory removed on return and unwind.
