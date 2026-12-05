### Fixed

- The checker reports `inode_has_access_acl_flag_wrong` for an inode whose has-access-ACL flag (bi_flags bit 13) is set while it has no xattr that could be its ACL, as the reference checker does; it had called such an image clean (#772).
