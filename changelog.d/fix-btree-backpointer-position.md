### Fixed

- **The checker reports a btree-node backpointer stored away from its node's physical pointer (#453).** A `DATA_BTREE` backpointer that names a node the checker can reach is now checked against that node's physical locations. Missing backpointers are not inferred from this check.
