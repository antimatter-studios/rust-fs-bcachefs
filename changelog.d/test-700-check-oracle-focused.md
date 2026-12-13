### Fixed

- The checker no longer reports a missing need_discard key where the reference
  checker accepts a whiteout, an error key or an unnamed type-40 key (#743). A
  deleted key is still reported.
