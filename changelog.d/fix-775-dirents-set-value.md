### Fixed

- **The checker reports a `set` key with a value in the dirents btree
  (#775).** A `set` key carries no value, and the reference checker deletes
  one with a value in dirents as an incorrect value size; this checker called
  the image clean. It is now reported as `bkey_val_size_nonzero`. A `set` key
  with no value is judged as before.
