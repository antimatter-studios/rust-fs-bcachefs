### Added
- `fs.bcachefs mkdir --parents` (`-p`) creates every missing directory on the way at 0755 and reports `path` and the directories `created`; a chain already there writes nothing, and a file, symlink, long name or empty path is refused before the image is opened for writing.
- `fs.bcachefs truncate PATH SIZE` sets a regular file's length through the driver's truncate and reports `path` and `size`; shrinking releases blocks past the new end and growing reads back zeros.
- `fs.bcachefs write --at BYTES PATH` writes stdin into an existing regular file at that byte position, growing past its end with zeros, and reports `path`, `at`, `bytes` and `size`.
- `fs.bcachefs xattr PATH [NAME]` lists a path's extended attributes (name and value size, sorted by name bytes) or reads one named attribute's raw bytes, with `-o FILE` and `--text`.

### Fixed
- A `NotFound` library error from a write verb is reported with the shared `not_found` kind (#906).
