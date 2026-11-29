## Reading

| Partly overwritten incompressible encrypted extents | Read, authenticating the stored sectors before selecting the live range | Unreleased (#761) | #699 | `oracle_encrypted_reads.rs` |
| Unclean encrypted filesystems (master key unsealed) | Read after authenticated journal replay | Unreleased (#761) | #699 | `oracle_encrypted_reads.rs` |
| Encrypted filesystems | Read with an unsealed master key or a passphrase | Unreleased (#761) | #699 | `oracle_encrypted_passphrase.rs`, `test-passphrase.sh` |
| Encrypted LZ4 extents | Read after authenticating the ciphertext | Unreleased (#761) | #699 | `oracle_encrypted_compressed.rs`, `oracle_encrypted_reads.rs` |
