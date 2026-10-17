### Fixed

- **The checker reports a key of a type its btree does not hold.** A key of
  a type the reference tools never write into the `logged_ops` or
  `accounting` btree is a finding, as the reference checker's `invalid bkey`
  is, rather than passing unchecked.
