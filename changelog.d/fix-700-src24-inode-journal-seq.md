### Fixed

- A journalled insert into an unclean filesystem continues from the roots and keys a replay reads: it appends to a node past the bsets a replayed entry records instead of overwriting them, and the next journal entry records the root the node now needs (#893).
