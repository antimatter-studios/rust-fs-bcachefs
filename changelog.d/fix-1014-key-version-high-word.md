### Fixed

- The checker compares a key's low version word with the recorded maximum, as the reference does, so a nonzero high version word alone no longer reports `bkey_version_in_future` (#1014).
