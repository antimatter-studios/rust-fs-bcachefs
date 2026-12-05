### Fixed

- **A bit set past a btree node's checksum is reported.** A node's checksum field is 16 bytes, and crc32c fills four of them. The checker and the salvage evidence now refuse a node whose field has any other bit set, as the reference checker does (`btree node read error ... checksum error`), instead of calling the image clean.
