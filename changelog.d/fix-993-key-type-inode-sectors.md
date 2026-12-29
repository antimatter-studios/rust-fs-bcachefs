### Fixed

- The checker counts an `error` extent's size in its inode's sector total, as the reference checker does, instead of reporting `inode_i_sectors_wrong` after an inline extent's key type changes to `error` (#993).
