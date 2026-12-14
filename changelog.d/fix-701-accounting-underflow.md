### Fixed

- **A negative per-inode accounting total is no longer reported as an
  underflow.** The checker reported `accounting_underflow` on an `inum`
  accounting key whose total was below zero, which the reference checker
  accepts. Other accounting totals are still judged.
