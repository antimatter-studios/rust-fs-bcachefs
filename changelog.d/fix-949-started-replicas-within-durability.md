### Fixed

- The checker accepts a started filesystem whose one device has a durability of 2 and `metadata_replicas` of 2, and checks the rest of it instead of stopping at the superblock. More metadata replicas than the durability is still reported.
