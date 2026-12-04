## Checking

| `fsck.bcachefs` on the has-access-ACL flag: an inode whose bi_flags bit 13 is set with no xattr outside the `user.` and `trusted.` namespaces is reported as `inode_has_access_acl_flag_wrong`; `has_default_acl` is not judged, its bit being unknown | Partial | Unreleased (#781) | #772 | `check.rs` unit test, `oracle_check_namespace.rs` |
