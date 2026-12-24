### Added

- Small files stored as `inline_data_v2` keys, which filesystems of format version 1.40 hold, are read, salvaged, rewritten and removed. Their checksum is verified first: a file whose inline data does not match it is refused.
