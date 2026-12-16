### Fixed

- The checker reports an alloc key with a nonzero stripe refcount on a superblock, journal, btree, user or need_discard bucket as `alloc_key_data_type_bad`, as the reference checker does.
