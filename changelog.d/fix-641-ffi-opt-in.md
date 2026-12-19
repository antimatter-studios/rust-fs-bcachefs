### Changed

- **The C ABI is behind an `ffi` feature, off by default** (#641). `capi`
  and `capi_write` and rust-fs-core's `ffi` module beneath them compile only
  with `features = ["ffi"]`, so a Rust crate depending on this one no longer
  links a second copy of core's `fs_core_*` symbols. A consumer of the C ABI
  (the static library and `include/fs_bcachefs.h`) must now ask for `ffi`;
  `chore staticlib` does. The crate adopts rust-fs-core 0.7.1, and the time
  conversion `volume` needs lives in `src/epoch.rs`, outside the C ABI.
