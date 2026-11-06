## Checking

| `inode_v3` values read through their last field | Supported: bytes after the last field are not read, as the reference checker does not read them; a field count of 0 is accepted | Unreleased (#PR) | #435 | `tests/check_oracle.rs`, `src/inode.rs` unit tests |
