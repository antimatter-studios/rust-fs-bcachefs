### Fixed

- **The checker judges each compression type's accounting counter against the extents (#616).** A counter whose extents, sectors before or sectors after compression differ from what the extents stored with that type add up to was reported clean; the reference checker reports "accounting mismatch for compression", and this checker now reports it as `accounting_mismatch`. A filesystem with an extent of more than one pointer, or a compressed indirect extent, is not judged: how those count has not been observed.
