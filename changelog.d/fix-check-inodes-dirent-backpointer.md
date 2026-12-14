### Fixed

- The checker judges a subvolume root inode's back-reference, which it
  used to call clean: an entry of type `subvol` that names another
  subvolume, instead of the subvolume whose root the inode is, is
  `inode_points_to_wrong_dirent` (#700).
