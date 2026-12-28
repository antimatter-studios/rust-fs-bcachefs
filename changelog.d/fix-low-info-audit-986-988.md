### Fixed

- **Path resolution treats `.` and `..` as lexical components (#986).** A
  crafted image's stored `.`/`..` directory entries no longer redirect
  lookups and subvolume selection, and every CLI write path refuses dot
  components.
- **C ABI release entry points catch panics (#987).** `fs_bcachefs_umount`,
  `fs_bcachefs_dir_close` and `fs_bcachefs_rw_close` record a panic in the
  last error instead of unwinding across the C ABI boundary.
- **Encrypted-extent MAC comparison is constant-time and secrets are
  zeroized (#988).** `MasterKey` and CLI passphrase buffers are wiped after
  use, and the MAC tag comparison checks every stored byte.
