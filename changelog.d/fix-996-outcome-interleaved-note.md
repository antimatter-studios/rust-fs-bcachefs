### Fixed

- The CI test outcome list counts a test whose `... ok` line has a caught panic's `note: run with ...` stderr note interleaved at its end, rather than refusing the log as one outcome short (merge-queue run 52441519360).
