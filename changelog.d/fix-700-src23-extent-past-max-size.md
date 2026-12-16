### Fixed

- The checker reports an extent past the end of an inode whose `i_size` is within 511 bytes of 2^64, as the reference checker does.
