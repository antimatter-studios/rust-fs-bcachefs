### Added

- `fs.bcachefs TARGET write --atomic PATH` replaces a file so that a crash leaves either the old file or the new one, never a mix and never no file. It implies `--journal`: the new contents are staged under a temporary name beside PATH and one rename, one journal entry, puts them in place, keeping the old file's mode, owner and extended attributes. A temporary name a crash left is removed by the next `--atomic` write of PATH. Until the rename the temporary file is root's alone (mode 0600), and only a temporary file marked for PATH is ever removed. It refuses with exit 3, writing nothing, a file with several names, a file whose removal does not fit one journal entry or whose data is reflinked, a file with an extended attribute this tool cannot write or a data option of its own, and a temporary name taken by anything else. The new file's modification and change times are the time of the write, its access and creation times are new, and inode flags are not carried over. `write` without `--atomic` still rewrites the file in place, as before.

### Fixed

- A rename within one directory whose new name hashes into the run of names ending at the old one no longer leaves the renamed file unreachable: the old name's slot keeps a whiteout. This affected `mv` and the import's publish.
