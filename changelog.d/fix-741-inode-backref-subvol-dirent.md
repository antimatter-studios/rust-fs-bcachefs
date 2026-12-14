### Fixed

- The structural checker judges an entry whose type is a subvolume as the
  wrong back-reference for the inode that names it, unless the inode is
  that subvolume's root. Before, a `DT_SUBVOL` entry was exempt, so an
  inode whose `bi_dir`/`bi_dir_offset` named one was not judged at all:
  the reference names `inode points to dirent that does not point back`,
  and this checker called the image clean — the data-loss direction. A
  valid entry naming a subvolume names the subvolume's id, never the
  inode that names the entry.
