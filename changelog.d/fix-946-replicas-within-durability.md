### Fixed

- The checker accepts a never-started image whose one device has a durability of 2 and `metadata_replicas` of 2, which the newest reference starts and checks clean. More metadata replicas than the durability is still reported.
