### Fixed

- `rm`, `rmdir`, `mv`, and both forms of `ln` now name legacy SipHash
  (`siphash_old`) when refusing to change a directory that uses it (#867).
