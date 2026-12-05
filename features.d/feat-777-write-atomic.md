## Interfaces

| `fs.bcachefs write --atomic PATH`: staged beside PATH through the journal and put in place by one rename in one journal entry, so a crash leaves the old file or the new one; keeps mode, owner and xattrs; refuses (exit 3, nothing written) a file with several names or one whose removal does not fit one journal entry (`--features cli`) | Supported | Unreleased (#777) | #777 | `tests/cli/test-write.sh`, `oracle_write_local.rs` (`an_atomic_write_*`) |
