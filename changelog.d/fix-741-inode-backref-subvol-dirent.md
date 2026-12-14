### Fixed

- The structural checker judges an entry whose type is a subvolume as the
  wrong back-reference for the inode that names it. Before, a `DT_SUBVOL`
  entry was exempt, so an inode whose `bi_dir`/`bi_dir_offset` named one
  was not judged at all: the reference names `inode points to dirent that
  does not point back`, and this checker called the image clean — the
  data-loss direction. `#741`'s 2026-12-14 night saw it on
  `kernel-rootsnap.img` seed 1664111, where a dirent's type was changed to
  a subvolume. A subvolume's root inode is still skipped, and a valid entry
  naming a subvolume names the subvolume's id, never the inode that names
  the entry.
