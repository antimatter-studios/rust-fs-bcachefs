### Fixed

- The checker counts the indirect extents a reflink pointer's front and back padding reach when it checks each one's refcount, so it reports the wrong refcount the reference reports after a pad is set.
