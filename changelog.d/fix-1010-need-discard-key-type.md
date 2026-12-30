### Fixed

- The checker reads an alloc key's need_discard flag from the flags byte (word 1 byte 0, bit 0) instead of the write clock, so a bucket left waiting for discard whose need_discard key is missing or changed is reported as the reference reports it (#1010).
