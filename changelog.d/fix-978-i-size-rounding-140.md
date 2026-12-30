### Fixed

- The checker no longer wraps an `i_size` near 2^64 when rounding it up to sectors, and the guest test expects reference 1.40's measured verdict (finding printed zero times) for the top nine sizes.
