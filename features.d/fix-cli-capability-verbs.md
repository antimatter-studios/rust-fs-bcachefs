## Interfaces

| Feature | State | Since | Tracking | Checked by |
|---|---|---|---|---|
| `fs.bcachefs mkdir --parents`, `truncate`, `write --at` and `xattr` listing and reading (`--features cli`); refusals leave the image byte-identical and exit 3 for driver limits, 4 for state refusals | Experimental | Unreleased (#906) | | `tests/cli/test-capabilities.sh`, `tests/cli/test-write.sh` |
