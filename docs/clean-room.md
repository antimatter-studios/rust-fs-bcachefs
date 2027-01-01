# Clean-room record

This crate reads bcachefs. bcachefs's implementation (the kernel's
`fs/bcachefs` and the userspace tools) is GPL-2.0; this crate is MIT. To keep
it that way, the on-disk format is learned only from:

1. **prose documentation** of the format, and
2. **black-box observation**: hexdumps of images the reference tools made, and
   the reference tools' own printed output about those images.

This record originally claimed that no GPL source was read by anyone writing
this crate. That claim was false: the audit recorded in "The clean-room
incident (#891)" below found that agents had read GPL source on five tasks,
and that one change on `main` came from an exposed agent. That change has
been reverted and the rule is now enforced as a strict clean room. The
reference tools are built and run only inside the disposable Linux test VM
(`scripts/vm-setup.sh`), are never linked or copied here, and are named by
role: the **reference formatter**
(`format`), the **reference superblock printer** (`show-super`), the
**reference lister** (`list`), the **reference checker** (`fsck`), the
**reference key editor** (`kvdb`, which reads and sets btree keys by field
name), and the **reference implementation**: the tools' userspace copy of
the filesystem mounted through FUSE (`fusemount`), which ages the `aged`
fixture inside the VM by ordinary file operations.

Every source used is listed below with what it told us. A fact that could not
be learned this way is an **open question**, not a guess.

## Sources

| # | Source | Kind | What it told us |
|---|---|---|---|
| S1 | "bcachefs: Principles of Operation", https://bcachefs.org/bcachefs-principles-of-operation.pdf (first read 2026-10-06 at title page "Revision 1.39.7+915c4e1"; re-read 2026-10-12 at "Revision 1.39.7+efec39c"; re-read 2026-11-22 at "Revision 1.39.7+9471c2c", re-read 2026-12-15 at "Revision 1.40.1+ef1adad", PDF SHA-256 `7debd1425016aef7f1b64b537bb2e352a2a6a25077cd4da339012a9453236e38` -- see "The specification's own licence" and "S1's revisions" below) | prose documentation | Superblock at sector 8 (4 KiB), layout copy at 3584 bytes; superblock carries UUIDs, label (32 bytes), block size, btree node size, device count, version and minimum version, seq, typed variable-length fields (journal, members_v2, clean, ...); 28 btrees by name; `struct bpos {u64 inode; u64 offset; u32 snapshot}` and `struct bkey {u8 u64s; u8 format; u8 type; u8 pad; bversion; u32 size; bpos p}` as documented C declarations; packed keys use a per-node `bkey_format` with a base offset and bit width for six fields (inode, offset, snapshot, size, version_hi, version_lo) and keep a 3-byte header; extent key positions are the END of the extent; btree node = header (checksum, magic, seq, flags with btree id and level, min/max key, format, first bset) followed by `btree_node_entry` bsets; extent values are a list of entries whose type is the position of the first set bit of the first word; crc32/crc64/crc128 entry sizes (8/16/24 bytes); pointer has a device, a sector offset and a generation (the offset's 44 bits are S4's: efec39c no longer gives a width); list of key types and metadata versions in order. |
| S2 | bcachefs-tools `INSTALL.md` at v1.39.7 (build instructions only) | prose documentation | The reference tools' build dependencies, minimum Rust and the `BCACHEFS_FUSE=1` switch for their FUSE mount, used only to build the oracle inside the VM. Contains no format information. |
| S3 | Reference tools v1.39.7, run in the test VM | black-box oracle | `show-super`, `list`, `fsck` output for each fixture; recorded in `.vm-share/fixtures/*.json` and `*.txt` beside the images. |
| S4 | Hexdumps of fixture images, and candidate computations over their bytes (checksum conventions) | black-box observation | See the per-structure notes below. |
| S5 | The LZ4 block format description, https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md (BSD-2-Clause documentation of a public format) | prose documentation | Token, literal-length and match-length encoding, little-endian 16-bit offsets, overlapping matches: the decoder in `src/compress.rs` is written from it. |
| S6 | Published check values: CRC-32C of "123456789" (0xe3069283), CRC-64/WE of "123456789" (0x62ec59e3f1a4f00a), XXH64 of the empty input with seed 0 (0xef46db3751d8e999) | public reference values | Unit-test anchors for the checksum implementations. |
| S8 | The reference implementation mounted through FUSE in the test VM (tools v1.39.7 built with `BCACHEFS_FUSE=1`, per S2), driven by ordinary file operations (`scripts/guest-age.py`) | black-box oracle | The `aged` and `aged-unclean` fixtures: what a running filesystem writes (inline data, narrow key formats, nodes of many bsets, link counts, an unclean shutdown), with the inode numbers and link counts the mount reported. |
| S9 | J.-P. Aumasson and D. J. Bernstein, "SipHash: a fast short-input PRF" (2012), https://www.aumasson.jp/siphash/siphash.pdf, and its published test vector | prose documentation | The SipHash-2-4 algorithm `src/siphash.rs` is written from. |
| S10 | The package repository index at https://apt.bcachefs.org/ and its `Packages` metadata (package names, versions, dependencies), fetched 2026-10-07 | metadata | That the reference kernel module is packaged for DKMS and needs kernel headers 6.16 or newer, and (fetched again 2026-10-09) that the `trixie` suite carries `bcachefs-kernel-dkms` 1:1.39.7, the tools' pinned version. Since #110 a Debian 13 container on the CI runner installs that package, as an oracle at arm's length: DKMS builds the module in the container, which is discarded with its source, and the module runs in a VM QEMU boots there (`scripts/kernel-oracle.sh`). Since #825 the pinned files come from the repository's pool, checked against the SHA-256 its index recorded for them (the index names only the newest release, and dropped 1:1.39.7 when 1:1.40.0 came out on 2026-12-12). When the pool stopped serving those files (#874), the reference stopped being pinned at all: every run reads the indexes of the `bcachefs-tools-release` and `bcachefs-tools-snapshot` suites (`scripts/oracle/reference-version.sh`), takes the newest version across them, downloads each package from the path the index names and checks it against the SHA-256 the index records (`scripts/oracle/install-reference-debs.sh`), and prints the version and digest it used. No package was opened on a workstation. |
| S7 | `bcachefs-tools` GitHub API metadata (tag list, `Cargo.toml` `rust-version` field only) | metadata | Which release to pin (v1.39.7) and the minimum Rust to build it with in the VM. Read again 2026-12-16 for #874, the `rust-version` field only: 1.85.0 at v1.39.7, 1.89.0 at v1.40.2,; the oracle image installs the package since #897 and builds nothing. No source file was opened. |
| S11 | Y. Nir and A. Langley, "ChaCha20 and Poly1305 for IETF Protocols", RFC 8439 (2018), https://www.rfc-editor.org/rfc/rfc8439 | public specification | The ChaCha20 state (constants, key, 32-bit block counter in word 12, 96-bit nonce in words 13..15), the Poly1305 MAC, and its one-time key as the first 32 bytes of a ChaCha20 block; test vectors 2.4.2 and 2.6.2 anchor `src/crypt.rs`. See "Encryption: btree nodes". |
| S12 | OpenSSL 3.6.5 (2026-09-29), `enc -chacha20`, run 2026-10-17 | independent cipher oracle | The final two ChaCha20 blocks for a zero key and IV `feffffff4433221188776655ccbbaa99`, encrypting 128 zero bytes, anchor the counter-boundary regression in `src/crypt.rs` (#318). Only cipher output was used; no filesystem format fact was inferred. |

## The specification's own licence

S1 is produced from the bcachefs-tools repository: its title page carries
the tools' revision ("1.39.7+915c4e1"), and it reproduces a few C
declarations from the implementation's headers (`struct bpos`, `struct
bkey`). That repository's code is GPL-2.0.

Reading it is not a GPL violation. The GPL is a copyright licence: it sets
conditions on copying, modifying and distributing the covered work, and
none on reading it. What copyright protects is *expression* -- the text of
the code and the prose -- not the facts a specification states: an offset,
a bit width, a field order, the name of a type or a feature bit. A reader
written from a specification is the ordinary clean-room route, and this
repository follows it. The exposure to manage is transcription, not
reading, so the rule for S1 is:

- **Facts, names and numbers only.** A field's position, width, order and
  name may be taken from S1 and are recorded in the per-structure notes.
- **Never transcribe.** No declaration, comment, table or passage of prose
  from S1 is copied into this crate's code, comments or docs. The Rust types
  here are field-level restatements of documented facts -- a `bpos` has
  three members in a documented order -- and nothing more.
- **Identifiers are the format's, not the implementation's.** Where this
  crate uses a name S1 uses (`bkey_format`, `btree_ptr_v2`, `inode_v3`,
  `KEY_FORMAT_CURRENT`), it is because that name is how the reference tools
  and their documentation refer to the on-disk thing, and matching the
  oracle's vocabulary is what makes the oracle tests legible.
- **Everything else is observation** (S3, S4, S8), as the notes record.

This is the authors' understanding of the position, not legal advice.

The *dependency graph* is held to the same standard mechanically:
`chore lint` runs `cargo deny check licenses` against `deny.toml`, which
allows MIT, Apache-2.0, BSD, ISC, Zlib and 0BSD and fails on anything else.

## S1's revisions

S1 is regenerated from the tools repository, so it changes under the URL.
This record was written against revision 1.39.7+915c4e1 (2026-10-06),
re-checked against 1.39.7+efec39c (2026-10-12, #157), reviewed against
1.39.7+9471c2c (2026-11-22, #699), and re-read against 1.40.1+ef1adad
(2026-12-12, #861):

- Every section cited here exists in efec39c under the same number (1.3,
  2.7, 5.5.5, 6.12, 7.1, 7.7, 9.1.2.1, 9.1.3, 9.1.3.1, 9.1.3.3, 9.1.6,
  9.1.6.2, 9.1.7, 9.1.12, 9.5.1, 9.7, 9.7.2, 9.7.5, 9.8.5, 11.2 to 11.6).
- Each fact taken from S1 still reads the same, with one exception: efec39c
  says a pointer gives a device, an offset and a generation, but no longer
  the offset's width. The 44 bits (`src/extent.rs`, bits 4..47) rest on S4,
  checked against the lister for every pointer of every fixture.
- New in efec39c, and bearing on open questions: the journal's blacklist
  entries (question 4), the snapshot tree's skiplist and ancestor bitmap
  (question 5), and encryption's key hierarchy and nonces (question 6, #159).
- The 9471c2c revision retains the encryption facts used here in 9.1.4.1
  and 9.1.4.3: scrypt derives a passphrase key that seals the master key;
  the magic verifies it; extent nonces include version, compression type,
  uncompressed size and a per-CRC offset; and data MACs are stored in CRC
  entries (80 bits by default, 128 with `wide_macs`). These prose facts do
  not specify the crypt-field byte layout or nonce word layout; those remain
  established only by the recorded S4 observations below.
- The ef1adad revision was checked on the facts recorded in the notes below
  that a re-read can settle: the primary superblock is still at sector 8
  (4 KiB from the device start) and the layout copy is still written 3584
  bytes from the start; the format is still described as "one of 28 btrees",
  with the same btree names as 9471c2c; and 9.1.4.1 still places a
  nonce's first 96 bits from the extent version, the next ones from the
  extent's compression type and uncompressed size, and the CRC offset after
  them, data MACs staying in CRC entries. Nothing this repository records
  reads differently. The committed hashes were rebuilt from ef1adad (46372
  words, 44834 phrases), and `s1-overlap.py check` finds no run of eight
  words shared with it.

`scripts/s1-overlap.py` pins ef1adad by its SHA-256 (#154, #699, #861), and
`.github/workflows/s1-watch.yml` fetches the PDF every week: when its
SHA-256 differs from the pin, it opens an issue (or comments on the open
one) to re-read the new revision against this record and move the pin.

## Per-structure notes

Each entry: the fact, and which source it came from. "Checked" means an
oracle test in `tests/oracle_*.rs` compares it against the reference tools for
all eight fixture sets.

### Superblock (`src/superblock.rs`) -- documented location, inferred layout

- At byte 4096; the layout copy at 3584 (S1). Little-endian throughout (S4).
- Offsets (S4, checked against the superblock printer): csum[16] @0x00;
  version u16 @0x10 and oldest-version u16 @0x12, each `major << 10 | minor`
  (1.39 = 0x427; the version names are S1's version history); magic[16]
  @0x18; internal UUID @0x28; external UUID @0x38; label[32] @0x48; offset
  u64 @0x68; seq u64 @0x70; block_size u16 (sectors) @0x78; dev_idx u8
  @0x7a; nr_devices u8 @0x7b; u64s u32 @0x7c (length of the fields in
  u64s); time base @0x80..0x90; flags[8] u64 @0x90; features[2] @0xd0;
  compat[2] @0xe0; embedded layout @0xf0; fields from 0x2f0.
- Layout: magic[16], type u8, sb_max_size_bits u8 (sectors, log2), nr u8,
  5 pad, then 61 u64 sector offsets (S4; "up to 61 backup locations" is S1).
- Fields: u32 u64s, u32 type, body. Type numbers follow S1's list order,
  confirmed by the printer's "Sections" line.
- Checksum: covers byte 16 to the end of the fields. Type from flags[0] bits
  2..5 (inferred): 1 = standard crc32c, 2 = CRC-64/WE (ECMA-182 polynomial,
  MSB first, init and xorout all ones), 7 = XXH64 seed 0 -- each found by
  computing candidates over a fixture (S4, S6) and checked.
- Options (inferred, checked): btree_node_size = flags[0] bits 12..27
  (sectors); metadata/data checksum option = flags[0] bits 40..43 / 44..47
  (none 0, crc32c 1, crc64 2, xxhash 3); compression option = flags[1] bits
  4..7 (none 0, lz4 1, gzip 2, zstd 3).
- Feature names: the printer lists the names of set bits in ascending order;
  pairing them gave lz4 0, gzip 1, zstd 2, new_siphash 7, ... (checked).
- members_v2: u16 member size, 6 pad, then per member uuid, nbuckets u64,
  first_bucket u16, bucket_size u16, 4 unread bytes, last_mount u64 (S4,
  checked).
- clean: flags u32, two u16 clocks, journal_seq u64, then journal entries
  (u16 u64s, u8 btree_id, u8 level, u8 type, 3 pad); type 1 = btree_root,
  matching S1's journal entry list order (S4, checked by walking the roots).

### Keys (`src/bkey.rs`) -- documented members, inferred byte order

- `bpos` and `bkey` members are S1's documented declarations. On disk the
  bpos is snapshot u32, offset u64, inode u64 (reverse of the documented
  order); an unpacked key is u64s, format (1 = unpacked), type, pad,
  version (12 bytes), size u32, bpos (S4, checked).
- **The version (#358, fixed by #361)** of an unpacked key is its 12
  bytes read as one little-endian integer: version_lo u64 at key bytes
  4..12, then version_hi u32 at 12..16. S3 and S4: a hexdump of
  `encrypted-compressed.img` (the `fixtures` artifact of run 39160355497)
  read against the reference lister's output for it. The extent key the
  lister printed as `2147483649:437:U32_MAX len 437 ver 1` holds 1 at
  byte 4. Observed: version_lo at bytes 4..12. Read this way, all 44
  extent keys on the image carry the version the lister printed
  (`every_extent_key_version_agrees_with_the_lister`), and
  `bkey::tests::an_unpacked_key_version_decodes_as_the_lister_printed_it`
  pins the hexdumped key. Inferred, not observed: version_hi at bytes
  12..16, from reading the 12 bytes as one integer. Every version the
  lister printed on that image (1 to 41, 65577 and 65578) is below 2^32,
  so no observed key has a high part. Until #361 the bytes were read
  version_hi first, which gave version_lo 0 for every extent key on the
  image, and so the wrong extent nonce.
- Packed keys (format 0): the node's bkey_format is key_u64s u8, nr_fields
  u8, bits[6] u8, field_offset[6] u64 (S1 names the fields; S4 the layout,
  confirmed by the lister's `formats` mode). Fields are taken from the most
  significant bit of the key's words downward (S4; checked on byte-aligned
  formats only -- see open questions).
- Key type numbers follow S1's list order: extent 6, dirent 10,
  btree_ptr_v2 18, inode_v3 29 (checked); also named from that order,
  not yet seen in a fixture: error 2 (reads are I/O errors, S1 9.1.2.1),
  inode 8 and inode_v2 23 (older encodings, refused by name),
  extent_whiteout 36 (reads as a hole on a filesystem without snapshots),
  reflink_p 15 and reflink_v 16 (checked, see "Reflinks" below). S1's
  order also puts indirect_inline_data at 19, which no image has shown.

### Btree nodes (`src/btree.rs`) -- documented structure, inferred layout

- Header: csum[16], magic u64 @16, flags u64 @24, min_key @32, max_key @52,
  8 unread bytes @72, bkey_format @80, first bset @136. Bset: seq u64,
  journal_seq u64, flags u32 (low 4 bits: checksum type), version u16, u64s
  u16, keys. Later bsets are `btree_node_entry`s: csum[16] then a bset,
  starting on block boundaries, with the node's seq (S1 structure; S4
  layout, checked by key-for-key agreement with the lister).
- Node magic = 0x90135c78b99e07f5 XOR the first 8 bytes of the internal UUID
  (S4: the XOR is constant across every fixture).
- Checksum: from byte 16 of the record to the end of its keys; type 1
  standard crc32c, 2 CRC-64/WE, 7 XXH64 (S4, checked).
- The first bset may be empty, and what follows it is then padding no
  checksum covers. The formatter `1.40.2+git20261223145341.b25ace8dde4f`
  writes every node so (#961, S4; the fixtures artifact of CI run
  51384328166, 2026-12-23): in all 12 nodes of `default.img` and all 12 of
  `encrypted.img`, the bset at 136 has u64s 0, its record ends at byte 160,
  bytes 160..512 are zero, and the keys start in the record at 512. In
  `default.img` the crc32c over bytes 16..160 is the stored one on all 12.
  Earlier builds mix both kinds: 14 of the 33 nodes in the `default.img` of
  CI run 49638124482 have an empty first bset, and 19 have keys in it. A
  test that damages a node takes its byte from the node's headers
  (`tests/common/node_records.rs`), not from a fixed offset.
- btree_ptr_v2 value: mem_ptr u64 (unread), seq u64, sectors_written u16,
  flags u16, min_key, then extent pointers (S1 names; S4 layout).
- Btree ids follow S1's list order: extents 0, inodes 1, dirents 2
  (checked).
- The root key of every btree (in the clean field, and in the journal's
  root entries) is at SPOS_MAX, the all-ones position, on every fixture
  (S4, 14 to 16 roots each): the rightmost node covers everything up to
  the end of the key space. The cursor records the root key's position as
  the btree's end rather than assuming it (`tests/oracle_cursor_end.rs`).
- On every clean fixture the clean field and the journal's newest flush
  entry record the same root for every btree (S4,
  `tests/oracle_journal_roots.rs`, #166). The reference opened, and checked
  clean, images whose clean-field root had been damaged (S8, the
  differential run, #164), so the reader takes the journal's roots when a
  clean-field root does not read: its key does not decode, its node does
  not read, or the node is another btree's or level's. Which copy the
  reference prefers when both read and disagree is not observed, and the
  reader keeps the clean field's then.
- A btree can have no root recorded at all: every formatter-made fixture
  records none for xattrs (3), and `aged`, which has xattrs, does (S4). The
  reference lister lists such a btree as empty, with no error
  (`write-study/base.xattrs.txt`, S3), so the reader takes a missing root
  as a btree holding nothing. For the journal's root entries the same is
  INFERRED by analogy; no fixture has shown it.

### Inodes and dirents (`src/inode.rs`) -- documented fields, inferred encoding

- Inodes are keyed by number in the bpos OFFSET field (S3: the lister
  prints `0:4096:U32_MAX`). Root is 4096 (S3).
- inode_v3: journal_seq u64, hash_seed u64, flags u64 (bits 24..31 number of
  varint fields, bits 20..23 hash type, bits 36..51 mode), then sectors u64,
  size u64, version u64, then varints in the lister's field order with each
  time taking two varints (S3 + S4, checked for mode, size, sectors, uid,
  gid, nlink, atime, ctime, mtime on every inode).
- Varint: length = trailing one bits of the first byte + 1; 9 bytes = next 8
  verbatim; else little-endian bytes >> length (S4, checked).
- Each time field's second varint is refused by the reference checker when
  nonzero (#992). Nightly differential run 51939544212 (`lz4.img` seed
  1665107, node at byte 3145728 re-stamped) changed that second varint from
  0 to 41; this crate called the image clean and reference checker
  `1.40.2+git20261226002404.7aea659be4c2` printed
  `check_inodes...inode unpack error at field 0 (bi_atime)` (and
  `inode_unpack_error 1`). A black-box probe of that reference on a copy of
  the fixture, changing only one varint at a time and re-stamping the bset,
  refused every nonzero value tried (1, 2, 40, 41, 42, 127, 128,
  999999999, 1000000000, 2^63, U64_MAX) at `bi_atime`, and the same at
  `bi_ctime`, `bi_mtime` and `bi_otime`; a zero encoded non-canonically in
  two bytes was accepted, so the value, not the varint's length, is judged.
  Reference checker 1.39.7 accepted a nonzero second atime varint on the
  same image, so this is the newest reference's measured unpack rule. The
  fixtures and this crate's writer store 0 in every second time varint.
- Dirent value: inode u64, DT_* type u8, NUL-padded name (S4, checked).
- Casefolded directories (#54; the `casefold` set, formatted with
  `--casefold`, S3 + S4). The superblock printer shows `casefold: 1`; every
  inode carries flag bit 10, which the lister prints as
  `has_case_insensitive` (no inode of any other image has it); `bi_casefold`
  stays 0. Each dirent's type byte has bit 7 set (0x88 for a file), then
  come two zero bytes, the name's length and the folded name's length
  (u16 each), the name as given, the folded name, and zero padding; the
  lister prints both, `Hello.TXT (casefold hello.txt)`. The folded form
  is full case folding after canonical decomposition, as far as the set
  shows: `Straße.txt` folds to `strasse.txt`, `ÉCOLE` to `e`, U+0301,
  `cole`. A dirent's slot is SipHash-2-4 of the folded name, keyed and
  shifted as for any name (all 51 entries), and the reference mount
  finds `HELLO.txt` as `Hello.TXT` (S8). The reader finds an ASCII name
  by its lowercase, which is its folded form in every case seen, and
  matches any other name as stored, by a scan; the writer refuses a
  casefolded directory (checked: tests/oracle_casefold.rs).
- One path's metadata, as `fs.bcachefs stat` reports it (#251). The four
  times are the first varint of each pair, in the order the lister prints
  them, `bi_atime`, `bi_ctime`, `bi_mtime`, `bi_otime` (S3: every inode of
  every `<set>.inodes.txt`). `otime` is reported as the creation time
  (`btime`), as its name says; the mount's lstat carries no creation time,
  so it is judged against the lister only: `btime - mtime` must equal
  `bi_otime - bi_mtime` for every stat'd path of four fixture sets, the
  time precision being 1. Generation and sectors are judged against the
  lister's `bi_generation` and `bi_sectors` the same way. The allocated
  bytes are `bi_sectors` times 512, judged against the reference mount's
  `st_blocks` (512-byte units) for the aged set and every path of the
  kernel tree, with the owner, link count and the other three times
  (tests/cli/test-stat-tree.sh, tests/cli/stat-oracle.py). bi_flags is the
  flags word's low 20 bits; only bit 10 has a name the lister has printed
  (`has_case_insensitive`), so every other set bit is reported as hex.
  The reference checker 1.39.7 has printed one more (S3, #772): for an
  inode of a mutated `block4k` image it printed `flags=has_access_acl(15302000)`,
  whose low 20 bits hold bit 13 alone, and named the inode "has
  BCH_INODE_has_access_acl set but no acl xattr"
  (`inode_has_access_acl_flag_wrong`). The checker names that flag when
  the inode has no xattr outside the `user.` and `trusted.` namespaces,
  since the ACL namespace's number has not been seen. Still open: that
  number, and the bit of `has_default_acl`. A
  device node's numbers are open question 21. No reference source was read.
- A stored time is a SIGNED count from the time base, two's complement
  (S3, #251). The formatter copies each file's times from its source tree,
  made moments before the base: the `default` set's `/link` stores
  `bi_atime=18446744073627977305`, which is 2^64 - 81574311, beside
  `bi_otime=210425689`. Read unsigned it is a time in the year 2611; read
  signed it is 81.6 ms before the base and 0.29 s before the inode's
  creation. The CLI tier requires every time of the four stat'd sets to
  fall within a day of the superblock's "Time of last write"
  (tests/cli/test-stat-tree.sh). The C ABI's `fs_bcachefs_stat_times`
  still reads the count unsigned (#307); it is judged on the aged set only,
  whose times all follow the base.

### Extents and data (`src/extent.rs`, `src/fs.rs`, `src/compress.rs`)

- Entry types by lowest set bit (S1); bit layouts in `src/extent.rs` found by
  hexdump against the lister's printed fields (S3, S4), checked by reading
  every file of every fixture byte for byte.
- crc128 is kind 3, three words (S3, S4: the `crc128` fixture, formatted
  with `--encoded_extent_max=1M` on 512k buckets, gave six incompressible
  extents of 832 and 1024 sectors and one lz4 extent of 2048, each a 9-u64
  key). Bits 4..16 and 17..29 are the compressed and uncompressed sizes
  less one (13 bits, S1's 8192 sectors); bits 56..59 the checksum type and
  60..63 the compression type; the second word holds the checksum the
  lister prints after the colon (the low half), the third the high half,
  0 for every checksum seen. Bits 30..42 are the offset (S8, S4: the
  `crc128-overwrite` image, a 1 MiB file written through the reference
  mount with the same options, then 4K of it overwritten: the extent's
  part after the overwrite, `offset 16`, differs from the part before
  only in 16 << 30, and the file reads back to the mount's SHA-256). Bits
  43..55 are then the 13-bit nonce S1 gives encryption alone; 0 in every
  entry seen, and a non-zero value is refused.
- A read through a writable mount can remove that offset (S8, #577). The
  fixture build's `crc128-overwrite` listing after the overwrite held
  `offset 16` in merge-queue run 41789838751, and in run 41795639102 two
  entries of 8 and 1008 sectors, each at offset 0 with a checksum of its own,
  and one journal entry more to replay (24 keys against 18). The build read
  the file through its writable mount just before killing that mount. In the
  guest on an arm64 host, 2026-11-04, with no other change: a read then a
  15-second wait before the kill gave the 8 and 1008 entries 4 times of 4; a
  15-second wait with no read gave `offset 16` 4 times of 4; the read just
  before the kill gave `offset 16` 8 times of 8. So the read makes the
  reference narrow the entry (observed), and the narrowing reaches the image
  only if its journal entry is written before the kill (inferred from the
  extra journal entry and the wait). How often that happens on a CI runner
  was not measured. The build now settles and lists the image before anything
  reads the file, reads it through a read-only mount of a copy, and fails if
  the entry is missing: all 6 runs of the step kept `offset 16`, and with a
  read and a wait put back the step failed, listing those same 8 and 1008
  entries with the checksums run 41795639102 recorded.
- The flags entry is kind 6, one word, and bit 7 is `poisoned` (S8, S4: the
  `poison` image). A data sector of a settled image was corrupted and the
  file read through the reference mount: the read failed, and the
  extent's value became `0xc0`, then its crc32 and pointer, which the
  lister prints as `flags: poisoned` (its reconcile entry was dropped). A
  later mount with reconcile on moved the file's other extents and left
  that one. The reference checker passes the image.
- Data checksums: type 5 = crc32c from zero, not inverted; 6 = CRC-64/WE
  from zero, not inverted; 7 = XXH64 seed 0 (S4, checked).
- Compression numbering in crc entries: gzip 2, lz4 3, zstd 4,
  incompressible 5 (S3 + S4, checked). lz4 = bare LZ4 block; zstd = u32
  length + standard frame; gzip = raw deflate (S4, checked).
- Small files and symlink targets were stored as ordinary extents, not
  inline data, by this formatter (S3). A mounted filesystem stores small
  files as `inline_data` keys (type 17, S1's list order) in the extents
  btree: the value is the file's bytes zero-padded to a whole u64 (the
  lister's `datalen` is the value length), and the key covers `size`
  sectors ending at its position like any extent (S3, S4, S8; checked by
  reading every file of `aged`).
- How much is inline (#79): S1 (9.1.7) says the end of a file being
  written is stored inline when smaller than min(block_size / 2, 1024)
  bytes. The write study's `inline-*` images (one file of every size from
  1 to 2100 bytes, written through the reference mount) put the bound
  inclusive: on 512-byte blocks files of 1 to 256 bytes are inline only;
  a longer file has its full blocks in extents and its final partial block
  inline when that holds 1 to 256 bytes (1025 bytes: an extent of 2
  sectors, then inline data of 1), else nothing inline. On 4096-byte
  blocks 1 to 1024 bytes are inline and 1025 to 2100 are extents only.
  The inline key covers one block (8 sectors on 4096-byte blocks), and
  the inode's `bi_sectors` counts it with the extents' sectors (S8,
  checked for every size by tests/oracle_inline_limit.rs). A file grown
  from 100 to 3000 bytes holds no inline data afterwards (S8).

### Checksummed inline data (key type 40, #959)

Measured on fixtures built by reference `1.40.2+git20261223145341.b25ace8dde4f`
(CI run 51384328166), from the lister's print and the bytes of the same keys
(S3, S4). That reference's format version is 1.40, printed as
`inline_data_csum`, and every inline key of its images is of type 40, printed
as `inline_data_v2`. The value is:

- byte 0: the checksum type, 5 in every key, printed as `crc32c`;
- bytes 1..8: zero in every key. The lister prints `offset 0` for each; which
  bytes hold an offset is an open question, so a nonzero one is refused;
- bytes 8..24: the checksum, little-endian, the unused high bytes zero;
- bytes 24 on: the data, zero-padded to a whole u64. The lister's `datalen` is
  this padded length.

The checksum is this crate's type 5 (crc32c from zero, not inverted) over the
padded data: it held for 3613 of 3613 keys of `kernel`, `aged`, `probe` and
`write-study/inline-default`. No other checksum type and no encrypted key was
looked at.

### What an aged filesystem added (`aged`, S8)

- Feature bits 5 = `journal_seq_blacklist_v3` and 8 = `inline_data`, by the
  same pairing as the other names (S3, checked).
- Clean shutdown: superblock flags[0] bit 1. The printer's `Clean: 1` and
  `Clean: 0` images (aged, aged-unclean) differ in flags[0] in that bit
  alone, and it is set on every formatter-made image (S3, S4, inferred).
  The reader refuses an image without it: its roots are stale until the
  journal is replayed (open question 4).
- Link counts: a file stores one less than its link count (three names,
  stored 2); a directory stores its number of subdirectories, and the mount
  reports that plus 2 (S3 against S8's `st_nlink` for every inode, checked).
- Leaf nodes with packed formats narrower than 64/64/32 and non-zero field
  offsets (`fields 16:2147485236, 8:1, 32:0, 8:0`; the lister's `formats`
  mode, recorded as `aged.<btree>.formats.txt`), and nodes of up to 78
  bsets with deletions among them: every key the lister prints is read,
  in order, with the same type, position and size (checked).

### Journal and replay (`src/journal.rs`) -- documented behaviour, inferred layout

- Documented (S1 9.7, 11.2): a ring of buckets of `jset`s with increasing
  sequence numbers; sub-entries typed in the listed order (btree_keys 0,
  btree_root 1, ..., log 9, overwrite 10, ...); btree roots recorded on
  every write; recovery replays from the newest flush entry's `last_seq`
  to that entry; entries after the last flush are not replayed; btree
  data from never-committed sequence numbers is ignored.
- `journal_v2` field (type 9): `(first bucket u64, count u64)` pairs; the
  journal's buckets are at `bucket * bucket_size` sectors (S4: every entry
  the reference lists is found at the sector it names, checked).
- jset: csum[16], magic u64 @16 (= 0x245235c1a3625032 XOR the internal
  UUID's first 8 bytes; constant across every entry, inferred), seq u64
  @24, version u32 @32, flags u32 @36 (low 4 bits checksum type; bit 5 set
  on the entries the reference calls `flush 0`), u64s u32 @40, last_seq
  u64 @48, sub-entries @56; the checksum covers bytes 16 to the end of the
  sub-entries; each entry is padded to the block size (S4, every header
  field checked against `list_journal -H` for all 201 entries).
- Sub-entry header: the same 8 bytes as the clean field's entries; keys
  are unpacked bkeys (S4; every `btree_keys` key of the replay window
  checked against `list_journal -d` by btree, position and size).
- Btree ids beyond dirents follow S1's list order; those the journals
  touch (alloc 4, lru 10, freespace 11, need_discard 12, backpointers 13,
  deleted_inodes 16, logged_ops 17, accounting 20) are checked.
- Replay in memory: the roots are the newest flush entry's `btree_root`
  entries, each with its level; bsets whose journal sequence (bset bytes
  8..16) is above that entry are ignored; the replayed keys, leaf and
  interior (the journal carries level-1 pointer updates when nodes split),
  replace the keys at their positions in the nodes they fall within, a
  deleted key or whiteout removing one. Checked: the uncleanly unmounted
  `aged-unclean` reads exactly as the reference sees it after its own
  replay, every path, listing and file byte.
- An encrypted filesystem's entries carry a MAC instead of a checksum and
  are encrypted from byte 44: see "Encryption: journal entries" (#338).
### Refused filesystems

- Encryption: the formatter's `--encrypted --no_passphrase` adds a `crypt`
  field (type 2, S1's field order; the printer's `Sections` line) and the
  btree nodes no longer parse (S3, S4). The reader reads the field (see
  "Encryption: the crypt field" below) and refuses to open an image whose
  master key a passphrase seals, saying so (#270); passphrase unsealing
  remains open question 6 (#273). With an unsealed key its btree nodes are
  decrypted and read (#271, "Encryption: btree nodes"), and so are its
  uncompressed data extents (#272, "Encryption: data extents").
- Multiple devices: each member's superblock carries `nr_devices` 2 (the
  printer's `Devices`, checked); the reader refuses it.

### Encryption: the crypt field (`src/crypt.rs`) -- documented purpose, observed layout

- S1 (9.1.4.1) says what the field is for: a random 256-bit master key
  kept in the superblock, sealed by a 256-bit key derived from the
  passphrase through scrypt with parameters stored in the crypt field,
  and a magic value stored with the master key that verifies the
  passphrase. It gives no byte layout.
- The reference formatter's help (S3, `reference-help.txt`) names three
  options: `--encrypted`, `--passphrase_file` (a file holding the
  passphrase) and `--no_passphrase` (the master key is stored unencrypted
  in the superblock). The fixture build makes one image each way from the
  same tree: `encrypted` with `--no_passphrase`, and
  `encrypted-passphrase` with `--passphrase_file`, the passphrase's exact
  bytes (no trailing newline) recorded beside it as
  `encrypted-passphrase.passphrase`.
- The superblock printer shows nothing of the field but its name in the
  `Sections` line (S3, `encrypted`).
- `encrypted` (S4, hexdump of the image in the fixtures artifact of CI run
  39018127117, 2026-10-17): the field is 8 u64s, so its body is 56 bytes.
  Bytes 0..16 are zero; bytes 16..24 are the ASCII `bch**key`; bytes
  24..56 are 32 bytes of no evident structure. Taken together with the
  help's "stored unencrypted", bytes 16..24 are the magic S1 describes and
  24..56 the master key, both in the clear. That those 32 bytes are the
  key is established by decrypting every btree node with them (#271, see
  "Encryption: btree nodes" below).
- `encrypted-passphrase` (S3, S4, the fixtures artifact of CI run
  39021762764, 2026-10-17): the formatter exited 0, but wrote only its
  initial superblocks: the three copies carry seq 0 and four fields
  (ext, members_v2, crypt and members_v1, by S1's type numbers), there is
  no clean field or journal,
  and only 4 of the image's 16384 4K blocks are not zero. So the image
  holds a reference-made crypt field and nothing else; reading files from
  a passphrase image needs a complete one (#273). Its crypt field is also
  8 u64s, a 56-byte body: bytes 0..8 zero, bytes 8..16 `0e 00 03 00 04 00
  00 00`, bytes 16..56 of no evident structure, with no magic in the clear.
  S1 puts scrypt's parameters in this field, so bytes 8..16 are the
  candidates for them; their encoding is #273's to establish by
  computation, not read off these bytes.
- Since #327 the fixture build makes `encrypted-passphrase` in two steps
  instead (S3): formatted `--encrypted --no_passphrase` from the tree, as
  `encrypted` is, and then sealed by `set-passphrase`, given the recorded
  passphrase on standard input. The formatter run with `--passphrase_file`
  wrote no tree (it reports no files written, where with `--no_passphrase`
  it reports 313), and a guard in the build now fails when the image holds
  fewer than half of `encrypted`'s non-zero 4K blocks. The crypt field
  bytes above were first read from the superblocks-only image. The
  complete image has the same layout, confirmed below. `tests/oracle_encrypted_passphrase.rs` requires the image to be
  marked clean and the reference mount, unlocked from the passphrase file,
  to read the source tree from it.
- The superblock printer will not print this image without its
  passphrase: it reports `Error reading passphrase` and exits 1 (S3), where
  it prints `encrypted` in full. That refusal is the reference's own view
  that the key is sealed.
- The rule the reader applies (`CryptField::is_sealed`): a body of 56
  bytes whose bytes 16..24 read the magic holds an unsealed key; any other
  56-byte body holds a sealed one. A shorter body is corrupt, a longer one
  has not been observed and is refused. Checked by
  `tests/oracle_refused.rs` on both images, against the printer: it reads
  the unsealed one and refuses the sealed one for want of a passphrase.

- **Passphrase key and seal (#699).** The `encrypted-passphrase.img` in CI
  run 46254203269 has a crypt field starting with eight zero bytes and the
  little-endian words 14, 3, 4, 0. Candidate scrypt calculations on the
  recorded passphrase tested those numbers as work factors, directly and
  as exponents, with empty, fixed ASCII, and UUID-derived salts. Using
  `N = 2^14`, `r = 2^3`, `p = 2^4` and the seven bytes `bcache\0`
  yielded a 32-byte key. OpenSSL ChaCha20 with IV words
  `[0, 0, LE32(uuid[0..4]), LE32(uuid[4..8])]`, using the internal UUID,
  decoded the first eight sealed bytes to the known magic. Decrypting all
  40 bytes with the same keystream yielded a key that passes the btree
  and extent MACs and reads every file to the independent source SHA-256.
  Unobserved parameter combinations are refused before deriving a key.

### Encryption: btree nodes (`src/crypt.rs`, `src/btree.rs`) -- documented scheme, observed layout

- S1 (2.1.2, 9.1.4) gives the scheme in prose: ChaCha20 under the master
  key with a 128-bit nonce, separate domain separators for data and for
  the Poly1305 key (`BCH_NONCE_EXTENT`, `BCH_NONCE_POLY`; no values), a
  Poly1305 MAC stored where a checksum would be, 128 bits for metadata,
  and all metadata but the superblock encrypted and authenticated. It
  says nothing of how a btree node's nonce is made or which of its bytes
  are encrypted. The ciphers are RFC 8439's (S11): ChaCha20 (2.3, 2.4), the
  Poly1305 MAC (2.5) and its one-time key, the first 32 bytes of a
  ChaCha20 block (2.6). The implementations are RustCrypto's `chacha20`
  and `poly1305` crates (MIT OR Apache-2.0), checked against RFC 8439's
  vectors 2.4.2 and 2.6.2 in `src/crypt.rs`.
- The counter boundary (#318) is checked against OpenSSL (S12): with a
  zero key, IV `feffffff4433221188776655ccbbaa99`, and 128 zero input
  bytes, the first block starts at counter `0xffff_fffe` and the second
  at `0xffff_ffff`; all three nonce words are nonzero. The regression
  checks full and partial blocks, XOR with nonzero input, and refusal
  without changing input when a request exceeds that range. RustCrypto
  0.9.1's slice wrapper reserves the final block; the reader generates
  that block once through its core after checking the complete range,
  then discards the core. This uses S11's cipher without establishing
  anything about filesystem counter wrap or carry.
- Everything below is S4: candidate computations over `encrypted.img` (the
  fixtures artifact of CI run 39021762764, 2026-10-17), with the master key
  read from its crypt field, by a scratch program outside this repository
  that walked every node from the clean field's roots: 33 nodes, 192
  records (14 btrees have a root; 9 nodes hold no keys in their first
  record). A candidate was kept only where it reproduced the stored
  128-bit MAC of every record, or decrypted a header to the bounds its
  parent's pointer names. A wrong candidate matches a 128-bit MAC by
  chance with probability 2^-128.
- **In the clear**: the magic (bytes 16..24) of every node, which matches
  the unencrypted formula above; and every bset header, whose seq equals
  the parent pointer's, whose journal sequence numbers run 0..0x2b, and
  whose checksum type is 4 on all 192. S1's metadata MAC is 128 bits, so
  type 4 is read as ChaCha20/Poly1305 with a 128-bit MAC; no other type
  has been seen in a node and none is read as a MAC.
- **The nonce** is four little-endian u32 words loaded into ChaCha20's
  state words 12..15, word 0 being RFC 8439's 32-bit block counter: word 0
  the record's byte offset in the node (0 for the first record; 512 to
  28160 for the 159 later ones), words 1..2 the node's seq (low half
  first; the seqs are random 64-bit values), word 3 `0x2000_0000` XOR the
  bset's journal sequence number. Established by the MAC (next item): with
  word 0 any other candidate (the sector, the block) the later records'
  MACs do not reproduce, and without the journal sequence number only the
  33 first records' do (their journal sequence numbers are 0).
- **The MAC** is the record's first 16 bytes. It is Poly1305 over the
  record from byte 16 to the end of its keys, as stored (ciphertext, and
  the magic or the bset header in the clear), keyed with the first 32
  keystream bytes of the record's nonce with `0x8000_0000` XORed into word
  3. Of the 16 x 16 candidates `k << 28` for the data nonce's top nibble
  and `m << 28` for the Poly1305 key's, every pair with `k ^ m = 0xa`
  reproduces all 192 MACs (only the Poly1305 nonce enters the MAC) and no
  other pair reproduces any; `k` is then fixed by decryption.
- **The header**: bytes 24..136 (flags, min and max key, the 8 unread
  bytes, the key format) are encrypted with the first record's keystream
  from its start. Known plaintext fixed it: XORing bytes 32..72 with the
  min and max keys the parent's pointer names (the root key's position,
  for a root) gives keystream bytes 8..48 of the nonce with `k = 2` on all
  33 nodes, and with no other of the 16 values of `k`, at no offset in its
  first 4096 bytes. The decrypted flags name the btree id and level the
  parent says, on all 33.
- **The keys**: the first record's keys are encrypted with the same
  keystream from byte 128 (the 64-byte block after the header's 112
  bytes); a later record's keys from byte 0 of its own nonce's keystream.
  Every one of the 24 first records with keys, and the 159 later ones,
  decodes at that offset to keys that are well-formed, in order and
  inside the node's bounds (as the reader decodes them). The interior
  nodes' keys are the child pointers the walk followed.
- What is not observed, and refused rather than guessed: a journal
  sequence number of 2^28 or more (how its high bits share word 3 with the
  domain separator), a keystream running past the 32-bit block counter
  (whether it wraps or carries), and a node's MAC of any other width.
- The reader verifies each record's MAC before decrypting it, and refuses
  a record whose MAC does not reproduce as a bad checksum naming the MAC.
  With a master key it also refuses a node or bset that carries a checksum
  instead of a MAC: S1 (2.1.2) says all metadata is authenticated.
- Checked: `tests/oracle_encrypted.rs` lists every btree of `encrypted.img`
  key for key (type, position, size, in order) against the reference
  lister, which decrypts it with the same key, and refuses the image with
  one byte of a node changed. `src/btree.rs`'s unit tests read one real
  node of it (`tests/data/encrypted-backpointers-root-39021762764.bin`,
  two records, both kinds) and refuse it with a byte changed, without its
  key, and with another key. On the same image the scratch program's walk
  of inodes and dirents gave the same positions and sizes as the reference
  lister's listing of `default`, formatted from the same tree; its extents
  differ only where three extents were split at a bucket boundary.

### Encryption: data extents (`src/crypt.rs`, `src/fs.rs`) -- documented scheme, observed layout

- S1 (9.1.4.1, 9.1.4.3) gives the scheme in prose: an extent is encrypted
  under the master key with a 128-bit nonce built from the key's 96-bit
  version, the extent's compression type and its uncompressed size,
  together with a nonce offset kept in each crc entry; data and the
  Poly1305 key have separate domain separators (`BCH_NONCE_EXTENT`,
  `BCH_NONCE_POLY`; no values); and the MAC is kept in the crc entry, cut
  to 80 bits by default (`chacha20_poly1305_80`; the `wide_macs` option
  keeps 128). It gives no byte layout.
- Everything below is S4: computations over `encrypted.img` (the fixtures
  artifact of CI run 39021762764, 2026-10-17) by a scratch program outside
  this repository. It walked the extents btree with this crate's btree
  reader (#271), found each extent's file through the dirents, and XORed
  the extent's stored sectors with the same bytes of the tree the formatter
  was given, regenerated by `scripts/fixture-tree.py` (its 307 files match
  the SHA-256 in `default.json`, formatted from the same tree). The image
  has 441 data extents, all `extent` keys, each a crc64 entry and one
  pointer: 1 to 64 sectors, compressed size equal to uncompressed,
  compression type 0, nonce field 0 and offset 0 in every one. Their keys'
  versions run from 1 to 0x1b9, one per extent in the order the files were
  written, with the top 64 of the 96 bits zero.
- **The checksum type** of every crc entry is 3, and its 80 bits are the
  crc64 entry's checksum: the 16 high bits of its first word and its
  second word. S1 calls the default data MAC `chacha20_poly1305_80`;
  tests/oracle_encrypted.rs checks that the reference lister names type 3
  so on every extent.
- **The nonce** is `[0, version, 0, 0x1000_0000]`, word 0 being ChaCha20's
  block counter, so the keystream runs from the extent's first byte. The
  search: each of the four words drawn from zero, the version's three
  32-bit parts, the uncompressed and the compressed size, the size less
  one, the size times 512, and the size and compression type packed
  together at shifts of 4 to 28 bits, with each of the 16 top-nibble values
  XORed into any one word, compared with the first 32 keystream bytes of an
  extent of each of the six sizes the image has (64, 9, 55, 23, 1 and 8
  sectors). Every hit is the same 128-bit value, whose extent domain's top
  nibble is 1. With it, all 441 extents decrypt to the source tree byte for
  byte, the zeros after each file's end in its last sector included.
- What S1 names and the fixture does not show: the uncompressed size runs
  from 1 to 64 sectors with the nonce unchanged, so it does not enter an
  uncompressed extent's nonce; how it and the compression type enter a
  compressed extent's is #275's. Nor are a version of 2^32 or more (whether
  its high bits are word 2 or share word 3 with the domain), or a data MAC
  of another width observed. A non-zero nonce offset is, below (#331).
- **Incompressible extents (#356, part of #330)** take the uncompressed
  extent's nonce. S4: candidate computations over `encrypted-compressed.img`
  (formatted `--compression=lz4`; its random file's extents carry
  compression type 5, incompressible), with each key's version as the
  reference lister prints it. All 34 incompressible extents reproduce their
  stored 80-bit MAC with `[0, version, 0, 0x1000_0000]`, so neither the
  incompressible type nor their uncompressed sizes (13 to 64 sectors) enter
  it. Its 10 LZ4 extents reproduce theirs with no nonce tried: the version
  word, and each other word, XORed with every value below 2^22 (and those
  values bit-reversed), and any two words XORed with the compression type
  (0 to 15) and one of the uncompressed or compressed size, less one or
  times 512, each shifted 0 to 31 bits. An LZ4 extent stays refused until
  its nonce is found.
- **LZ4 extent nonces (#699).** In the fixture from CI run 46254203269,
  the 4 KiB overwrite of `/text` has known bytes. Compressing those bytes
  with the independent LZ4 library gives a 37-byte block. Candidate shifts
  of the sizes and compression type in the uncompressed nonce matched its
  ciphertext only when the uncompressed sector count occupied word 0 at
  bit 22 and the compression type (3) occupied word 3 at bit 24.
  `[uncompressed_sectors << 22, version, 0, 0x1300_0000]` reproduces all
  nine LZ4 MACs in that image (including a split extent listed twice).
  The reader authenticates before decompressing and applies the live
  offset to the plaintext. Other compressed types, LZ4 CRC nonce offsets,
  and a sector count that cannot fit above bit 22 are refused.

- **A nonce offset (#331)** advances the block counter. S4: the
  `encrypted-compressed.img` of merge-queue run 39806426452 (2026-10-22)
  held the partly overwritten extent of #329 narrowed by the reference: key
  `2147483650:179:U32_MAX`, version 10, its crc entry 43 sectors
  compressed and uncompressed, offset 0, nonce field 21, compression type
  5, its pointer 21 sectors past the original extent's. (Other builds of
  the fixture keep the whole 64-sector entry at offset 21 and nonce 0, so
  the narrowing happens in some runs only, as for `crc128-overwrite`
  above.) Of seven placements of 21 --
  as word 0, times 8 and times 512 in word 0, as word 2, added to the
  version in word 1, and XORed into word 3, besides none -- only
  `[21 * 8, version, 0, 0x1000_0000]` reproduces its stored 80-bit MAC:
  the offset counts sectors, each eight 64-byte ChaCha20 blocks, so the
  narrowed bytes keep the keystream they had in the original extent.
  The fixture now syncs after the writable mount reads the manifest. In a
  three local harness builds with reference tools 1.39.7 this preserved an
  incompressible 43-sector entry with data offset 0 and nonce offset 21.
  The reference mount's SHA-256 for `/random` matched the independently
  regenerated source with its 4 KiB overwrite.
- **The MAC** is Poly1305 over the extent's stored bytes (the ciphertext,
  all of its compressed size), keyed with the first 32 keystream bytes of
  its nonce with `0x8000_0000` XORed into word 3, as for a btree node. Its
  first 8 bytes, little-endian, are the crc entry's second word and the
  next 2 its high 16 bits. Of the 16 values of the Poly1305 domain's top
  nibble, the MAC over the ciphertext or over the plaintext, and six ways
  of placing 80 of its 128 bits, only this one reproduces any stored MAC,
  and it reproduces all 441. A wrong candidate matches an 80-bit MAC by
  chance with probability 2^-80.
- The reader verifies an extent's MAC before decrypting it, and refuses a
  mismatch as a bad checksum naming the MAC. In an encrypted filesystem it
  refuses an extent with no MAC (S1 9.1.4: every data pointer carries
  one), and outside one an encrypted extent, for want of a key. It refuses
  what has not been observed rather than give it a guessed nonce: a
  compressed extent outside the observed LZ4 layout or a version of 2^32 or more. It accepts checksum types
  3 and 4. For partly overwritten incompressible data (#699), the MAC covers
  the entire range named by the crc entry. The reader decrypts that range
  with the crc nonce offset and then selects the live sectors with the crc
  data offset. The oracle compares the surviving bytes of the reference's
  overwritten random file against its mounted SHA-256.
- Checked: `tests/oracle_encrypted.rs` reads every file of `encrypted.img`
  against the SHA-256 in `encrypted.json`, which the fixture build writes
  from the tree it formats the image from. In the test VM the reference
  implementation, mounted over a copy of the image, reads the same tree
  (`encrypted.mounted.json`), and the reference checker passes the image.
  A byte changed in the first or last sector of an extent gets that file
  refused by the MAC while every other file reads. `src/crypt.rs`'s unit
  tests decrypt `hello.txt`'s real extent
  (`tests/data/encrypted-hello-extent-39021762764.bin`) and refuse it with
  a bit changed in its data, in either part of the stored MAC, in the
  version, or with another key.
- **The 128-bit MAC** (`wide_macs`, #335). S1 9.1.4.3 says the option
  keeps all 128 bits of the data MAC. `encrypted-wide-macs.img`, formatted
  `--wide_macs`, carries checksum type 4 (`chacha20_poly1305_128`) in every
  crc entry, by this crate's decoder and by the reference lister (#334).
  The reader takes the stored tag as the 80-bit layout carried on: the
  MAC's first 8 bytes, little-endian, in the crc entry's low checksum word
  and its next 8 in the high one. That placement is a hypothesis held to
  the reference's image, not yet a separate observation: it is kept only
  if `tests/oracle_encrypted_wide_macs.rs` reads every file of that image
  against the SHA-256 the reference mount recorded, which a wrong placement
  fails with probability 1 - 2^-128 per extent. `src/crypt.rs`'s unit test
  refuses a bit changed in either word, including the 48 bits the 80-bit
  MAC drops.

### Encryption: journal entries (`src/crypt.rs`, `src/journal.rs`) -- documented scheme, observed layout

- S1 (2.1.2) says all metadata but the superblock is encrypted and
  authenticated, and (9.1.4.3) that metadata MACs are 128 bits. It says
  nothing of a journal entry's nonce or of which of its bytes are
  encrypted. The ciphers are RFC 8439's (S11), as for nodes and extents.
- Everything below is S4: candidate computations over
  `encrypted-unclean.img` (#337; the fixtures artifact of CI run
  40550479459, 2026-10-27), with the master key read from its unsealed
  crypt field, by a scratch program outside this repository, against the
  reference journal lister's `list_journal -a -H` listing of the same
  image: 25 entries, sequence numbers 34 to 58, 12 of them flush entries.
- **In the clear**: the magic (bytes 16..24), which matches the
  unencrypted formula above; the seq (24..32), the version (32..36, 1063
  on all 25), the flags (36..40) and u64s (40..44): `56 + u64s * 8` is the
  lister's `bytes` for all 25, bit 5 of the flags is set exactly on its
  `flush 0` entries, and the checksum type, the low 4 bits, is 4 on all 25,
  read as for a node: ChaCha20 with a 128-bit Poly1305 MAC.
- **The nonce** is four little-endian u32 words, word 0 ChaCha20's block
  counter, as for a node: word 0 zero, word 1 the entry's sequence number,
  word 2 zero, word 3 `0x3000_0000`. Known plaintext fixed it: bytes 48..56
  hold last_seq, which the lister prints (0 for entry 35, 36 for entry 37).
  Of the candidates with word 0 in 0..3, the sequence number in words 1..2,
  0..1 or 2..3, and word 3 (or word 1) any of the 16 top-nibble values
  `k << 28`, any single bit or zero, with the keystream compared at every
  4-byte offset of its first block, one alone reproduces last_seq on both
  entries: the nonce above, with byte 48 at keystream byte 4. The keystream
  therefore starts at byte 44, the first byte after u64s.
- **Decrypted** from byte 44 to the entry's end with that nonce, every one
  of the 25 entries reads: bytes 44..48 are zero, last_seq is the one the
  lister prints, and the sub-entries (the unencrypted layout above) walk
  to exactly the entry's end; the keys of the replay window's `btree_keys`
  entries are the lister's `list_journal -d` keys by btree, position and
  size.
- **The MAC** is the entry's first 16 bytes: Poly1305 over bytes 16 to the
  entry's end as stored (the clear header and the ciphertext), keyed with
  the first 32 keystream bytes of the entry's nonce with `0x8000_0000`
  XORed into word 3, as for a node. It reproduces all 25 stored MACs; a
  wrong candidate matches a 128-bit MAC by chance with probability 2^-128.
- What is not observed, and refused rather than guessed: a sequence
  number of 2^32 or more (whether its high half is word 2, as a node's
  seq's is), and a journal MAC of any other width.
- The reader verifies an entry's MAC before decrypting it. An entry whose
  MAC does not verify is not an entry, as one whose checksum does not hold
  is not: a ring holds stale and torn writes by design, and the replay
  window refuses a missing entry. With a master key it refuses an entry
  that carries a checksum instead of a MAC; without one, an entry that
  carries a MAC.
- Checked: `tests/oracle_encrypted_journal.rs` reads the journal of
  `encrypted-unclean.img` and compares every entry header (seq, bytes,
  last_seq, flush, sector) and every replayed `btree_keys` key with the
  reference's listing, checks every listed entry carries checksum type 4,
  and requires an entry with a byte of its ciphertext or of its MAC
  changed not to read. `src/journal.rs`'s unit tests read entry 48 of the
  same image (`tests/data/encrypted-unclean-jset-48-40550479459.bin`) and
  refuse it with a bit changed in its MAC, its clear header or its
  ciphertext, with another key, and without a key.

### What each write changes (the write study, `fixtures/write-study`, S8)

Each pair is the same settled base image before and after one operation
through the reference implementation's mount; every btree of both is dumped
by the reference lister (scripts/guest-write-study.sh). Keys that changed,
by operation (positions `inode:offset:snapshot`):

- **create a small file** (6 bytes): extents + `inline_data` at
  `ino:1`; inodes + the new `inode_v3` (`bi_dir` = parent, `bi_dir_offset`
  = the dirent's offset, a fresh `hash_seed`) and the parent's
  `bi_ctime`/`bi_mtime`/`journal_seq` updated; dirents + `dirent` at
  `parent:hash(name)`; accounting `nr_inodes` +1 and the per-btree
  counters of extents, inodes and dirents; logged_ops' `inode_alloc_cursor`
  `consumed` +1 and `idx` = the next inode number.
- **create an empty file**: as above without the extents key.
- **mkdir**: as create-empty, the inode 19 u64s (a directory carries one
  more field).
- **unlink**: the dirent, the inode and its inline data are deleted;
  accounting down; here the filesystem also allocated a node for the
  deleted_inodes btree (alloc, freespace, backpointers and the btree
  accounting changed with it).
- **rename** within a directory: one dirent deleted, one added at the new
  name's hash; the dirents counter's bytes change.
- **truncate to 0 / overwrite** of an inline file: the inline_data key is
  removed / replaced; the extents counter changes.
- **create a 300000-byte file**: ten `extent` keys of up to 64 sectors,
  alloc_v4 keys for the buckets used, freespace ranges shrunk, an lru
  entry, backpointers, accounting.
- The per-btree accounting key (`snapshot id=... btree=NAME a b 0`) holds
  the number of leaf keys and their total size in bytes (u64s * 8): every
  pair adds or removes exactly the keys it changed (inferred, every pair).

### Extended attributes (`src/xattr.rs`, S8)

- The xattrs btree (id 3, S1's order) holds one `xattr` key (type 11) per
  attribute at `inode:hash:snapshot`. Value: namespace u8, name length u8,
  value length le16, the name without its namespace prefix, the value,
  zero padding (S3 + S4: hexdumps against the lister's `name:value` and
  the mount's listing; checked for every path of aged and aged-unclean).
- Namespaces seen: 0 = `user.`, 3 = `trusted.`. Others are refused, not
  guessed (open question 6).
### The write path (`src/write.rs`, feature `write`) -- observed, then judged

- A change to a node is a new bset appended after its written part, at a
  block boundary: `btree_node_entry` csum[16], then the bset with the
  node's seq, a journal sequence, flags = checksum type | (start sector
  within the node << 16), the node's metadata version, u64s, keys (S8:
  the write study's create-small appended exactly one such bset to the
  dirents leaf, flags 0x30001 at sector 3; the aged image's nodes carry
  0x8c, 0x85, ... at sectors 140, 133, ...: bits 16.. are the start
  sector).
- The parent's `btree_ptr_v2` records `sectors_written`; the reference
  raised the root key's in the clean field from 3 to 4 (S8). The writer
  re-states each parent's pointer key in a bset appended to the parent and
  rewrites the root key in the clean field and every superblock copy.
- Keys are written unpacked (format 1): the lister's `formats` mode counts
  unpacked keys in a node, so they are allowed (S3), and the reference
  checker passes nodes holding them (checked).
- Judged: re-stating the newest key of the dirents, inodes and extents
  btrees of the write-study base and of the aged image (level-1 roots)
  leaves images the reference checker passes with nothing to fix.

- Selected-copy regression (#250, S3, S4, S8): on a copy of the
  reference-made write-study base, give either backup a sequence one above
  the primary and the distinct label `writer-selected-copy`, then recompute
  its checksum. A second case zeros the primary's header and fields,
  leaving the standalone layout intact. Both cases select the backup before
  creating `/d/selected-copy.txt`; every published copy must retain its
  sequence and label and record its own location. The guest regression
  requires the reference checker to find nothing to fix, the reference
  lister to name the file, and the read-only reference mount to list and
  read both the new file and the existing file. These are black-box
  observations using the header offsets above; no reference source is read.

### Creating a file (`Writer::create_file`) -- learned from the write study, judged

- Dirent offset = SipHash-2-4 keyed `(directory's hash_seed, 0)` over the
  name, shifted right by one. SipHash is a published algorithm (Aumasson
  and Bernstein, 2012; S9); which key and which shift were found by
  computing candidates against the write study's dirents (S4) and then
  checked against every dirent of every fixture, thousands in `aged`
  (tests/oracle_encode.rs). Collisions (open question 10) are refused.
- inode_v3 varints in order: atime, ctime, mtime, otime (two varints
  each), uid, gid, nlink, generation, dev, data_checksum, compression,
  project, background_compression, data_replicas, promote_target,
  foreground_target, background_target, erasure_code, fields_set, dir,
  dir_offset (a file stores 21 fields), then subvol, parent_subvol, nocow,
  depth (a directory stores 25). Varint encoding is the inverse of the
  decoding above; decoding then encoding every inode of every fixture gives
  back its bytes (checked).
- Times are nanoseconds since the superblock's time base (`time_base_lo`,
  nanoseconds since the epoch; precision 1) -- the reference's create was
  5.1e9 units after the base's, five seconds later (S8); the reference
  mount reports the mtime this writer sets (checked).
  `fs_bcachefs_stat_times` turns them into seconds since the epoch the
  same way (`time_base_lo` plus the stored count times the precision);
  the reference mount's own stat of a file this crate wrote agrees
  (tests/write_oracle.rs), and every time of a fixture falls before the
  superblock's "Time of last write" (S3, tests/oracle_capi.rs).
- The next inode number is the `inode_alloc_cursor` key (type 35) in
  logged_ops at 1:1:0, value `(u64 0, u64 next)`; the reference advanced it
  by one per create (S8).
- Accounting: `nr_inodes` at POS_MIN (value: count), and per btree the key
  at inode `0x05ffffffff000000 | id << 16` (value: keys, bytes, 0), bytes
  counted at the unpacked size (S8, every pair).
- File data is laid out as the reference lays it out (#79, above): inline
  up to min(block_size / 2, 1024) bytes, else full blocks in extents with
  a short final block inline. Data extents are cut and sized in whole
  blocks, the last zero-padded, with the checksum over the padded block
  (#87, S8: a 1500-byte file is one 8-sector extent on 4096-byte blocks,
  its crc32c that of the data and 2596 zero bytes).
  Symlink targets stay at most 248 bytes, the longest seen.
- mkdir: a 25-field directory inode with `depth` one more than its
  parent's, and the parent's stored subdirectory count raised; unlink and
  rmdir: deleted keys over the dirent, the inode and its inline data (or
  one link fewer when another name remains); rename: the old dirent
  deleted, the new one at the new name's hash, the inode's `dir`,
  `dir_offset` and ctime; rewriting an inline file: the inline key
  replaced or deleted, size, sectors and times (S8, the write study's
  mkdir, unlink, rename, truncate and overwrite pairs). Judged by the
  reference checker and mount (tests/write_oracle.rs).
- Judged: four files in the write-study base and one in the aged image
  pass the reference checker with nothing to fix, and the reference mount
  lists them and reads back their bytes, sizes and modes
  (tests/write_oracle.rs, in the guest).

### Allocating space (`src/write_alloc.rs`) -- learned by write, judge, fix

The write study's create-large pair (S8) gave the key set; the reference
checker judged each attempt and named what was missing until nothing was.

- Free space: the freespace btree (id 11) holds `set` keys (type 25) at
  `dev:end`, `size` buckets long, one per run of free buckets (S8: 0:2016
  len 1924 = buckets 92..2016). A bucket taken shrinks or removes its run.
  `Filesystem::usage` reports these runs' total as the free space and the
  member's buckets from `First bucket` on as the capacity; both are
  checked against show-super and the lister's freespace listing (S3,
  tests/oracle_capi.rs).
- The shared CLI property report (#294) uses the same capacity/free-space
  definition. A black-box VM study on 2026-10-17 recorded the superblock
  printer and freespace lister for default, labeled and 4096-byte-block
  formatter images: 2048 usable 32768-byte buckets and a free run of 1922
  buckets on each one. The formatter's help and printed report distinguish
  `--fs_label` (the filesystem label) from `--label` (a device label).
  `Label`, `External UUID`, `Version`, `Devices`,
  `block_size`, `btree_node_size`, `Clean` and the presence of a `crypt`
  section supply every remaining reported property (S3). `dirty` is the
  inverse of the printed `Clean` flag, including the existing unclean
  fixture; replay in memory does not change that observation. The fixture
  builder now records freespace listings for fresh and aged images, plus
  a labeled set. `tests/cli/test-get.sh` compares the complete JSON report
  with these independent text reports via `tests/cli/get-oracle.py`; that
  translator reads no image bytes and invokes no Rust reader.
- alloc_v4 (type 27, alloc btree id 4) per bucket: word 0 journal seq when
  it became non-empty, word 1 flags in byte 0 (0x23 on every bucket in use;
  bit 0 need_discard, bit 1 need_inc_gen), gen byte 4, oldest_gen byte 5,
  data type byte 6 (1 sb, 2 journal, 3 btree, 4 user, 9 need_discard),
  word 2 dirty sectors (low half) and cached sectors (high half), word 3 read
  clock, word 4 write clock, word 5's low half stripe refcount, word 6 the
  journal seq when it became empty, and word 7's low u16 stripe sectors. A
  one-sector change at value bytes 56..57 makes the reference report
  `wrong stripe_sectors`; all 29 single-device alloc listings show zero
  (S3 + S4, field by field against the lister over 259 keys and the reused
  buckets of `aged`).
- Generations: bucket_gens (id 14) keys of type 30 at `dev:bucket/256`,
  256 one-byte generations; a pointer carries its bucket's (S3 + S4).
- Data extents: a crc32 entry (crc32c from zero, type 5; sizes minus one in
  7 bits, so at most 128 sectors) then a pointer (S4, the create-large
  extents), one bucket at most each.
- Backpointers (id 13, type 28) at `dev:sector << 16`: value btree id,
  level, data type, 5 bytes, the length in sectors u32, then the bpos of
  the key pointing at the data (S3 + S4; for a btree node, the parent key's
  position one level up).
- lru (id 10): a partly filled bucket has a `set` key at
  `(1 << 61 | dirty * 2^31 / bucket_size) : bucket` (S8, and the checker's
  "missing fragmentation lru entry at pos 2305843009549238272:101:0"). In
  differential run 40754536244, changing the inode position of the LRU key
  for bucket 344 from the fragmentation ID to `U64_MAX` made the reference
  checker report an incorrect fragmentation LRU entry, naming the expected
  ID and time from the bucket's alloc key. The checker must therefore detect
  a `set` key for a partly filled bucket at a different LRU ID as misplaced,
  as well as detect a missing key or an entry at the wrong time (issue #451).
- A first lru key on a filesystem without an lru btree needs its root: an
  empty node (header flags as an existing node's with the btree id in the
  low byte, POS_MIN..SPOS_MAX, format 3 u64s 64/64/32, one empty bset), a
  btree_ptr_v2 root key at SPOS_MAX added to the clean field, and the node
  marked in the member's btree-allocated bitmap: a u64 at member offset
  128, one bit per `2^shift` sectors with the shift a byte at member
  offset 28 (S3: the printer's bitmap, most significant bit first,
  blocksize 128; the checker's "btree ptr not marked in member info btree
  allocated bitmap").
- Accounting positions are a byte string read as a big-endian bpos: kind,
  then fields (S8): 2 replicas `[data type, nr devs, nr required, devs]`
  (value: sectors), 3 dev_data_type `[dev, data type]` (buckets, sectors,
  fragmented), 5 per-snapshot btree counters (keys, bytes, data sectors),
  6 per-btree node usage (sectors, nodes), 8 inode `[inum little-endian]`
  (extents, sectors, sectors).
- Judged: files of 249 bytes to 1 MB on the write-study base and on the
  aged image pass the reference checker with nothing to fix and read back
  through the reference mount byte for byte.
- Freeing (an unlink-large pair made in the guest from create-large, S8):
  an emptied bucket's alloc key becomes data type need_discard (9), gen and
  oldest_gen one higher, need_inc_gen cleared, journal_seq_empty (word 6)
  set; the need_discard btree (id 12) gets a `set` key at
  `journal_seq_empty:bucket`; bucket_gens records the new generation;
  backpointers and lru entries go; accounting moves the bucket from user to
  `dev_data_type need_discard` (and keeps zeroed keys, as the reference
  does). Judged: unlinking, shrinking and growing large files passes the
  reference checker and the mount reads what remains (S8 checker run).
- Pieces of checksummed regions (#169; S8, read off the reference's
  `aged` and `crc128-overwrite` images with this crate's reader, against
  the lister's extents listing): where the reference overwrites part of a
  file it leaves extents whose crc entry covers more than they do, a
  region's pieces each pointing at the region's start with their offset
  into it in the crc entry. A bucket counts a piece's live sectors, not
  its region's: `aged` bucket 105 holds pieces of 111 and 120 sectors of
  one 256-sector region and counts 231, bucket 106 a 148-sector piece of a
  246-sector region and whole extents of 97 and 10 and counts 255, and
  `crc128-overwrite` bucket 56 pieces of 8 and 1008 sectors of a
  1024-sector region and counts 1016. A piece's backpointer sits at the
  region's sector << 16 plus its offset (`26880 << 16 | 136`, `57344 <<
  16 | 16`), with the piece's live length. Only uncompressed regions'
  pieces appear in any fixture.
- A small write into the middle of an extent cuts it (#447; S8, the
  reference mount in the test VM, 2026-10-28, listed with the reference
  lister): a 64 MiB image formatted with the `default` set's options, a
  1 MiB file written through the mount (16 extents of 64 sectors, one per
  64-sector bucket), then 10 bytes written at byte 540675, in sector 1056
  of the extent `1024..1088` (bucket 110). Afterwards that extent is three
  keys: `1024..1056`, `len 32`, its crc entry unchanged (`c_size 64 size
  64 offset 0`, the same checksum) on the same pointer; `1056..1057`, a
  new one-sector extent with a crc entry of its own, in a bucket of its
  own (107); and `1057..1088`, `len 31`, the region's crc entry again with
  `offset 33` on the same pointer. Each key is 7 u64s, version 0. Bucket
  110 counts 63 dirty sectors (64 before), its fragmentation lru entry
  moves to `(1 << 61) | (63 << 31) / 64`, and bucket 107 counts 1. The
  backpointer at `110 * 64 << 16` now has length 32 and names `1056`, and
  a second one at `(110 * 64 << 16) + 33` has suboffset 33, length 31 and
  names `1088`. Accounting: the inode's counter goes from 32 extents,
  2048 and 2048 sectors to 34, 2048 and 2048; the extents btree's from 32
  keys and 1792 bytes to 34 and 1904, its sectors unchanged at 2048; the
  user data type from 32 buckets and 0 unused sectors to 33 and 64. The
  reference checker passes the image, and the mount reads the file back
  as written.
- A bucket holding several nodes (#109): on a filesystem whose nodes are
  smaller than its buckets the reference formatter fills a bucket with
  more than one node (`write-study/base-small-nodes.img`: 64-sector nodes
  in 256-sector buckets, 17 of its 18 btree buckets holding more than one
  node's sectors). Freeing one of them takes only its sectors from the
  bucket's dirty count and one node from the btree's; the bucket is
  emptied, as any emptied bucket is, only when none is left. This writer
  puts one new node in each bucket. A partly filled btree bucket has a
  fragmentation lru entry, as a partly filled data bucket does, at
  `(1 << 61 | dirty * 2^31 / bucket_size) : bucket` (the reference
  checker's "missing fragmentation lru entry" and "incorrect lru entry" on
  such an image, CI run 38051787458): a new node's bucket gets one, and
  freeing a node moves it.
- Reusing a freed bucket (#132; the reference kernel module's
  `kernel-freed` image, S10: a 4 MiB file written, removed, and ten
  seconds before the unmount, made once by an observation build of the
  kernel oracle in CI run 38017596962, whose `fixtures` artifact keeps the
  reference lister's view of its alloc, need_discard, freespace,
  bucket_gens and accounting btrees): the reference returns a need_discard
  bucket to the free pool on a device it does not discard. Its alloc key
  becomes data type free with gen and oldest_gen kept, need_discard
  cleared and both journal sequence numbers (words 0 and 6) 0, io_time
  kept; its need_discard key goes; freespace holds it again, merged into
  the run beside it (buckets 89 and 90, both gen 1, as one run `0:91 len
  2`); accounting moves it from `dev_data_type need_discard` to `free`.
  The writer does this before any write that allocates, for buckets
  emptied by earlier commits, giving the freed buckets runs of their own
  rather than merging them into an existing run: a node the same commit
  rewrites takes its bucket from the runs on disk and rewrites the run it
  shrinks under the same key, which replaced a merged run and lost the
  buckets merged in (the reference checker, CI run 38024306750: "bucket
  incorrectly unset in freespace btree"). Judged: a 4 MiB file written and removed 25
  times through the 64 MiB base image passes the reference checker and
  reads back through the reference mount (`write_oracle.rs`). Not seen:
  whether a freespace key's position carries a generation's high bits
  once it reaches 16, so buckets of generation 16 or more are left
  waiting.

### Btree-node backpointer lengths (#163, 2026-10-27)

Black-box checks in the harness guest, using the reference-made `default`
image, changed only bytes 8..12 of the inode root's backpointer value from
64 to 63. The reference reports "backpointer doesn't match btree node it
points to", shows `len=63` versus `len=64`, and counts
`backpointer_to_missing_ptr`; the old checker reports no problems. The
stored changed key and unchanged inode-root pointer are checked first.

Independent one-byte mutations in the root and its leaf child establish
the scope. Changing byte 8, giving length 65, is refused for both. Changing
bytes 0, 1, 2, 16 or 24 individually (btree id, level, data type and target
position) is accepted for both. These accepted controls do not establish
those fields' validity, so no rejection rule is inferred for them. The
checker compares the length of an existing backpointer at each reachable
node's physical address with the superblock's node size, on clean images
only, as for its other allocation checks. The tests retain both rejected
lengths and all ten accepted field controls. No reference source was read.

**Displaced node addresses (#453, 2026-11-16).** Replaying the source
finding on the kept `kernel-rootsnap` image selects the xattrs leaf at
`2305843009213693951:U64_MAX:U32_MAX`, whose backpointer is at
`0:490733568:0`. Moving that backpointer's offset down by one is rejected
by the reference as a backpointer that does not match its btree node. The
regression asserts both that reference result and this checker's finding.
A previous version selected an arbitrary node at `SPOS_MAX` instead; the
reference accepted that different mutation, so it was not evidence for
the source finding. The independent root and leaf field mutations above
still pass: a changed tree id at a real node address does not establish
a misplaced node, even if that id and target bound also name another
reachable node. The position check therefore reports a displaced key only
when its target is reachable and its physical position is not occupied by
any reachable node. All three node-backpointer oracle tests passed in the
pinned guest with that distinction.

### Per-snapshot btree counters (#163, 2026-10-27)

Black-box checks in the harness guest, using the reference-made `default`
image, raised the key count (the first counter) of the accounting key at
`0x05ffffffff000000 | 2 << 16`, the dirents btree's counter in the all-ones
snapshot, by one. The reference reports "accounting mismatch for snapshot
id=4294967295 btree=dirents"; the old checker reports no problems (red CI
run [40500610531](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/40500610531)).

The snapshot id in a kind 5 position is stored little-endian inside the
big-endian position: the image the reference kernel module made, which
holds snapshots, carries these keys at `0xfeffffff`, `0xfdffffff` and
`0xfcffffff` in bits 24..56, that is snapshots 4294967294, 4294967293 and
4294967292. Read as a big-endian id, every one of them counts keys the
btree does not hold at that snapshot. Read little-endian, the counters at
snapshot 4294967292 were each one key and 40 bytes above the keys there,
and the one extra key was a `whiteout` (type 1) in inodes and in dirents
and an `extent_whiteout` (type 36) in extents, each with an empty value:
whiteouts are not counted. With them left out, every counter of every
reference-made fixture agrees with the btree's keys at that exact
snapshot: the count of keys other than `deleted`, `whiteout` and
`extent_whiteout`, and their bytes at the unpacked size, 40 plus the
value's length. The follow-up below confirms that `hash_whiteout` keys
are counted; the writer also counts the ones it makes. The checker compares
those two counters, on clean images only, as for its other allocation checks. The
third counter (data sectors) is not judged; nothing was measured about it.
No reference source was read.

#### Hash-whiteout snapshot counts (#415, #644, 2026-11-16)

Black-box checks in the pinned harness guest used the reference-made
`write-study/collide-unlink` and `write-study/xcollide-remove` images. Each
retains one empty-value `hash_whiteout` after a colliding dirent or xattr
is removed. Both images have clean shutdowns and are accepted by both
checkers. At snapshot 4294967295, the dirents counter records 7 keys and
432 bytes, and the xattrs counter records 29 keys and 1792 bytes. These
totals include the hash-whiteout as one key and 40 unpacked bytes; removing
it from the count would make either total too small.

The guest regression
`both_checkers_count_hash_whiteouts_in_snapshot_accounting` verifies the
retained hash-whiteout, independently sums the keys and unpacked bytes,
and compares the stored snapshot counter with those sums. On separate
copies of each image it subtracts either the hash-whiteout's key count
or its unpacked bytes from that counter. The reference reports
"accounting mismatch for snapshot" for the affected btree in all four
cases, and this checker reports `accounting_mismatch` for the same tree.
This establishes the inclusion rule for both removed dirents and removed
xattrs without changing the third counter's unmeasured status. No
reference source was read.

### Reconcile work keys (#163, 2026-10-27)

Black-box checks in the harness guest, using the reference-made `kernel`
and `bgcompress` images. They are the only fixtures with keys in
reconcile_work (btree 18) or reconcile_work_phys (btree 24): five in each
on `kernel`, sixteen in each on `bgcompress`, all of type `set` (25) with
an empty value. Every extent whose value carries a reconcile entry (entry
type 7) has a key in reconcile_work at the extent's own position, and one
in reconcile_work_phys at its backpointer's position: the pointer's device
as the inode, `sector << 16` plus the crc entry's offset as the offset,
snapshot 0.

A `set` key inserted in reconcile_work at a position with no reconciling
extent (the first key moved to the next inode, or to inode 0) makes the
reference print "extent should be set in (none)", "but set in:
reconcile_work", counted as `reconcile_work_incorrectly_set`. One inserted
in reconcile_work_phys with nothing behind it (the first key moved to
device 1, or one sector-offset past its position) makes it print
"backpointer should be set in (none)", "but set in: reconcile_work_phys",
counted as `reconcile_work_phys_incorrectly_set`. The old checker reported
none of the four. On `bgcompress`, moving the first reconcile_work key to
the next inode lands on that inode's own key, and the reference stays
clean, as expected.

The checker reports each `set` key with no such extent behind it, on clean
images only, as for its other allocation checks. Where an indirect extent
in the reflink btree carries a reconcile entry, the position its
reconcile_work key takes was not observed, so reconcile_work is not judged
on that image; its pointers' backpointer positions still count for
reconcile_work_phys. The reverse, a reconciling extent with no key, was not
measured and is not judged. No reference source was read.

### Committing through the journal (`src/write_journal.rs`) -- judged

- A transaction is one jset in the layout the reader decodes: seq one past
  the newest entry, last_seq the session's first, flags checksum type |
  0x40 (bit 6 set on every flush entry the reference wrote), a btree_keys
  entry per btree and a btree_root entry per root, at the next free block
  of the journal ring (S4, S8).
- Accounting goes in as signed deltas with version (seq, position), which
  the replay adds once to keys of a lower version (S8: the reference's own
  journal carries `replicas user ... -14`, `inum -1 -14 -14`).
- The merged accounting counters must be nonnegative. Setting the `nr_inodes`
  total to -1 makes the reference report `Accounting underflow for nr_inodes`
  and `accounting_key_underflow` (S8, black-box full run
  [40462927967](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/40462927967),
  #163). The checker judges totals after replay, so valid negative journal
  deltas are added before their sign is checked.
- An `inum` accounting key's (kind 8) total is not judged for its sign. The
  nightly differential runs changed one in `block4k.img` (seed 1659499,
  counter 0 to -1099511627775, run 41822822138, #588) and in `default.img`
  and `block4k.img` (seed 1661384, counter 1 to -2938438894180292487, run
  42819634457, #701); the reference's `fsck -n` was clean on all three,
  where this checker reported `accounting_underflow`. The checker now leaves
  `inum` keys out of the underflow check; `nr_inodes` and every other kind
  are still judged. `both_checkers_accept_a_negative_inum_accounting_counter`
  repeats the change on every counter of each fixture's first `inum` key.
- The superblock's clean bit is cleared after the first entry, and its
  replicas_v0 field lists the journal on the device (`02 01 00`; S4, and the
  checker's "superblock not marked as containing replicas for journal
  entry", its only finding on the first attempt).
- Nothing is reclaimed: no entry's last_seq ever passes the session's
  first, so every entry since then is in the replay window. The ring may
  not come round into the bucket holding the window's first entry; the
  entry that would is refused as "the journal is full" (#101). Reclaim,
  as S1 9.7.2 describes it (write the nodes the oldest entries pin, then
  advance last_seq), is #113.
- Judged: entries 13-16 written to the write-study base (a small file, a
  large file with a new lru root, a mkdir, an unlink) are replayed by the
  reference checker with nothing to fix and read back through its mount;
  an entry left unmarked is ignored by both.

### Links, attributes and extended attributes (`Writer::symlink`, `link`, `set_attributes`, `set_xattr`) -- judged

- A symlink is an inode of mode 120777 whose target is its inline data,
  size the target's length, dirent type 10 (S8: the aged fixture's
  symlinks).
- A hard link adds a dirent; the inode's stored count rises and its
  `dir`/`dir_offset` back-reference moves to the newest name (S8: the aged
  fixture's three-name file points at the last one made).
- Permissions are the mode bits in the flags word; owner and group the uid
  and gid varints (S8 field order, above).
- An xattr's key sits at `xattr::name_slot`: SipHash-2-4 keyed `(inode
  hash_seed, 0)` over the namespace byte then the name, shifted right by
  one, with the final partial word of a longer message taken as question
  15 records (#77; every xattr of every image checked). The first xattr of a filesystem
  without an xattrs btree makes its root, as for lru.
- An empty bset is rejected by the reference checker ("empty bset"), so
  nothing is appended when an operation leaves a btree unchanged (S8,
  measured on the first attempt).
- Judged: a symlink, a second name, chmod and chown, and xattrs set,
  replaced and removed pass the reference checker, in place and through
  the journal, and the reference mount and `getfattr` show them.

### Rewriting and splitting full nodes (`src/write_nodes.rs`) -- judged

- A full node is rewritten into a fresh bucket with its live keys in one
  bset, or split in two when they would fill more than two thirds of a
  node; the parent's pointer keeps its position (the node's max key), a
  split adds one before it, and a root that splits gets a new root one
  level up (its level byte in the clean field's entry follows). The old
  bucket is freed as an emptied data bucket is (need_discard, a new
  generation), its backpointer removed.
- Node header flags: the btree id's low four bits in bits 0..4, the level in
  bits 4..8, bit 8 set, the id's higher bits from bit 9 (S4: every root of
  the aged fixture, ids 0 to 20; id 16 is 0x300, id 20 is 0x304).
- The btree-allocated bitmap covers 64 regions of 2^shift sectors; a node
  beyond them doubles the regions (shift + 1, bits folded pairwise) until
  it fits. The reference checker accepts the superset and schedules its
  own bitmap pass ("has 672k btree buckets and 3.25M marked in bitmap").
- The per-btree accounting key's third counter counts interior nodes (the
  checker's "btree btree=inodes ... should be 256 4 1" after a root split;
  the aged fixture's two-level btrees carry 1).
- A btree's own accounting key, kind 6 at `6 << 56 | id << 48` (the
  lister's `btree btree=NAME`), holds the btree's node sectors, its nodes
  and its interior nodes. "256 4 1" is four 64-sector nodes, one interior.
  Nightly differential run 39756419740, re-run as 39764355709, showed the
  same for logged_ops: on `lz4.img` (seed 1659910, a re-stamped node) and
  `kernel.img` (seed 1659915, the key's value changed) the reference
  reported "accounting mismatch for btree btree=logged_ops: got
  281474976710720 1 0 should be 64 1 0", one 64-sector leaf. The checker
  judges logged_ops' key against its nodes, on a clean filesystem only
  (#381). Other btrees' keys are not judged.
- Judged: 400 one-operation creates, 134 unlinks and ten 50 KB files on the
  write-study base (32 KiB nodes) pass the reference checker and read back
  through its mount.

### A bucket's sector counters (`src/check/bucket_sectors.rs`, #380)

Nightly differential run 39756419740, re-run as 39764355709, and run
40862227140 had the reference checker correct alloc keys this crate called
clean: `wrong cached_sectors` on a user and a superblock bucket, `wrong
stripe_sectors` on a journal bucket, and `wrong dirty_sectors` on a user bucket
after an extent key changed type ("got 23, should be 20"). The fields are word 2
(dirty, low half; cached, high half) and word 7's low u16 (stripe), as "Allocating
space" records them.

Measured with a scratch program outside this repository over the fixtures of CI
run 41759137778, every clean single-device unencrypted image (26 fixtures and all
28 write-study images): each alloc_v4 key's dirty sectors equal the sum of these,
with no exception (S3, S4).

- **An extent** counts its live sectors (the key's size) in its pointer's bucket,
  and so does an unwritten or poisoned one. An indirect extent counts the same.
- **A compressed extent** counts its stored size when whole. No fixture holds a
  piece whose share rounds, so two images were made through the reference mount
  (S8: `--compression=lz4`, one with `--bucket_size=256k`, files written and then
  partly overwritten, settled by the reference checker). On the second, 79 shapes
  of piece in 15 buckets settle the rule: `ceil(live * stored / uncompressed)`.
  Bucket 18 counted 506 from pieces (live, stored, uncompressed) of (58, 191,
  512), (335, 191, 512), (113, 191, 512), (222, 191, 512), (272, 191, 512), (48,
  130, 346) and (296, 130, 346): rounding down gives 499, to the nearest 502, and
  14 of the 15 buckets refuse both. Compression types 0 and 5 are stored raw and
  count live sectors.
- **A btree node** counts the node size in its pointer's bucket, for every node of
  every btree reached from the roots, so several nodes share a bucket's count.
- **A journal bucket**, one the `journal_v2` field names, counts all of itself.
- **The superblock** counts every copy's span, `2^sb_max_size_bits` sectors from
  the layout's offset, and the 8 sectors before the primary. `default` (offsets
  8, 2056, 129024; 64-sector buckets) counts 64 in buckets 0 to 63, 8 in bucket
  64 and 64 in the last 32. `crc128` (offsets 8, 2112, 2095104; 1024-sector
  buckets) counts 968 in bucket 2: the 56 sectors between its first two copies
  count nothing. With every copy's layout changed and re-stamped in the guest the
  reference follows the layout too: smaller `sb_max_size_bits` gave "bucket 0:16
  gen 0 data type sb has wrong dirty_sectors: got 64, should be 8", and a layout
  naming two copies moved the third's buckets to free. A larger one it refuses
  (`invalid_sb_layout_superblocks_overlap`, exit 1), and an offset moved by 64
  sectors with `metadata_bucket_inconsistency`, exit 1; this checker reports both.
- **Cached sectors** are 0 in every key of every one of those images: none holds a
  pointer with a flag other than unwritten.

Judged by the reference checker's printed output and exit status, in the guest:
dirty, cached and stripe sectors changed on one bucket each of data types sb,
journal, btree and user, and an extent key replaced by a reservation on `default`
and `kernel-written`. Each of those 14 cases, five runs each, printed the same
"bucket D:B gen G data type T has wrong F: got X, should be Y" and exited 9 every
time, so nothing here needs a verdict held loosely. Of a bucket the change empties
the reference names the data type it would become, "data type free", where this
checker names the alloc key's own; the tests use buckets that stay in use.

A pointer's flags are the exception, and leave its bucket unjudged. Each flag value
but unwritten was set on an extent's pointer in the guest: value 1 (the first flag
bit) gave `extent_ptrs_all_invalid_but_cached`, exit 9, as did 3, 5 and 7; 2 and 6
gave exit 0, which this checker's `extent_pointer` disagrees with (#575). What
such a pointer adds to a counter is not observed.

A stripe's buckets hold blocks no extent or node names, and no single-device image
has a stripe, so an image with a key in the stripes btree is not judged. Neither is
a filesystem with a btree that did not read, a value that does not parse, or no
`journal_v2` field: what stopped it is reported where it was read. Buckets with
sectors and no alloc key are not reported here, though the reference reports them
("bucket 0:2015 gen 0 has wrong data_type: got free, should be sb", with the
layout's last copy moved); #576 tracks that. On a filesystem that was not
shut down cleanly nothing here is judged, as for the other allocation checks. No
reference source was read.

## Open questions

Facts this reader needs that neither documentation nor black-box observation
has settled yet. Each needs a fixture that exercises it, not a guess.

1. **Packed fields that are not byte-aligned** (#82). SETTLED as "the
   reference does not write them" (S3): in the 125 node formats of `aged`
   and `large` alone, 588 fields, every width is 0, 8, 16, 32 or 64 bits,
   including 16-bit inode fields over ranges of about 470 that 9 bits would
   hold. The reference rounds a field's width up to whole bytes. Every
   format of every fixture and write-study image is read node for node as
   the lister prints it, and every width checked to be whole bytes
   (tests/oracle_formats.rs). The unpacker's handling of other widths is
   tested only against this crate's own packing (self-consistency, not
   correctness); no reference image can exercise it.
2. **Pointer device and generation bits** (48..55 and 56..63): the
   generation bits are now checked -- every pointer of every fixture,
   including the aged image's nine pointers of generation 1 into reused
   buckets, carries the generation its bucket's `alloc_v4` key records
   (`tests/oracle_pointers.rs`); the device bits are only ever 0. The
   reader refuses a pointer whose generation is not the bucket's (stale,
   S1 9.1.3.1), one for another device, or a cached pointer. The black-box
   observation recorded in #575 distinguishes the three pointer flag bits
   (word bits 1..3): flag values 1, 3, 5 and 7 produce the reference
   checker's `extent_ptrs_all_invalid_but_cached` finding, exit 9, while
   values 2 and 6 are accepted, exit 0, on three runs each. Thus flag bit
   0b001 is cached; 0b010 is not cached, and **its meaning remains an open
   question**. The checker must not refuse it merely for being set.
   `both_checkers_agree_on_every_extent_pointer_flag_value` in
   `tests/check_oracle.rs` judges all eight values on private copies of
   `default` and `block4k`, checks the stored changed extent and unchanged
   backpointer, and uses the shared reference runner. Unwritten
   is SETTLED (#158): flags 0b100, on the extents the reference module
   made for `fallocate` in a `nocow` file, which the lister prints
   `unwritten` and which read as zeros; `fallocate` in another file makes
   `reservation` keys. The unwritten bit is tested independently of the
   other flags, so value 6 still marks unwritten space. Btree node pointers
   are not yet judged the same way. No backpointer check is removed or
   relaxed; #230 remains a separate unresolved disagreement.
3. **Btree node flags**: what bit 8 and bit 32 mean. The btree id and
   level are settled (question 13); the reader does not need them (it
   trusts the parent), and the writer copies the other bits from an
   existing node.
4. **Unclean filesystems**: SETTLED for single-device images (see Journal
   above), and the superblock's `journal_seq_blacklist` (type 8) is
   SETTLED too: pairs of u64 `(start, end)` with the end EXCLUSIVE. S1
   (1.3, 9.7.5): a reader skips a bset whose journal sequence is
   blacklisted, and the bset stays on disk until its node is rewritten;
   an unclean shutdown blacklists the next 64 sequences beyond the newest
   journal entry found, so a clean image can hold such bsets. Observed
   (S3, S4): the aged image's field reads 307..4403 after the reference
   replayed entries 304-306; no bset of its nodes has a journal sequence
   inside the range, two have exactly 4403, and the lister reads their
   keys -- so 4403 is live and the end is exclusive. The reader ignores
   bsets in `start <= seq < end` (`Node::parse_filtered`). Still open: the
   journal's own `blacklist` and `blacklist_v2` entries (types 3, 4) --
   none in any fixture's journal; a replay window holding one is refused.
   S1 efec39c's journal entry list (11.2) names them: `blacklist` for a
   single journal sequence number, `blacklist_v2` for a range. Their
   layout is still to be observed, which needs a journal that holds one.
5. **Snapshots and subvolumes** (#12) are answered for reading; see
   "Snapshots and subvolumes" below. No route through the reference FUSE
   mount makes one, and the reference key editor fabricates snapshot keys
   but never a whole subvolume the checker passes (#114), so the
   reference tool makes them in the kernel oracle's VM. Still open: what
   the rest of the low half of a snapshot key's first word and of a
   subvolume key's first word hold (2 and 0 seen; the lister prints `live`
   and, for a snapshot of a subvolume, `snapshot`; bit 1 of a snapshot's is
   its subvol flag, see "Snapshot subvol flag"), and where the 128-bit bitmap of
   near ancestors sits. S1 efec39c (9.4.2, 9.4.3) says what a snapshot
   node holds: its parent, up to two children, its depth, and a skiplist
   of three ancestor ids for quick ancestor queries, with a 128-bit bitmap
   of near ancestors; trees are grouped under `snapshot_tree` entries
   naming the root snapshot and the master subvolume. The words holding
   the depth, the skiplist and a tree's two fields are observed (#220):
   see "Snapshots and subvolumes -- read".
6. **Encryption (nonces, ChaCha20/Poly1305), erasure coding, reflink,
   multiple devices and replicas**: not seen in any fixture read by this
   crate. (inline_data, xattrs and crc128: seen and read, see above.)
   **Reflink** (#7) is answered; see "Reflinks" below. No route through
   the reference FUSE mount makes one (FICLONE, FICLONERANGE and
   FIDEDUPERANGE are refused before the daemon sees them;
   `copy_file_range` copies), so the reference kernel module makes it.
   **Encryption**: S1 efec39c (9.1.4) now documents in prose the key
   hierarchy (a scrypt-derived passphrase key unlocking a master key kept
   in the superblock), each extent's nonce (from its version, compression
   type and uncompressed size, with a per-CRC offset) and where the MAC
   sits (the CRC entry; 80 bits for data by default, 128 for metadata). The
   byte layouts are still to be learned by computation over known
   plaintext: #159, broken down into #270 to #277. The crypt field's
   layout is observed (#270, "Encryption: the crypt field" above); the
   scrypt parameters, salt and key seal are measured on `encrypted-passphrase`
   under "Encryption: the crypt field". The btree
   nodes' nonce, MAC and encrypted bytes are observed (#271, "Encryption:
   btree nodes" above), and so are an uncompressed data extent's (#272,
   "Encryption: data extents" above); a compressed or partly overwritten
   one's are #275's.
7. **Varint fields beyond `dev`** (#81). Their names and order are
   SETTLED (S3): every field of every inode of every dumped image decodes
   to the value the lister prints as `bi_<name>`
   (`inode::FIELD_NAMES`, `InodeV3Raw::field`,
   tests/oracle_inode_fields.rs). What the option fields mean is SETTLED
   for `data_checksum`, `compression`, `background_compression` and
   `data_replicas` (S3 + S4, #81): the reference tool, run in the kernel
   oracle's VM (S10), set each with `set-file-option` on an empty file,
   which was then written, and once on a directory, which a new file was
   created in. What `get-file-option` printed (`kernel.options.txt`) and
   each inode's fields:
   - each field holds the option's value plus one, 0 when unset:
     `data_checksum` none 1, crc64 3, xxhash 4 (so crc32c 2);
     `compression` and `background_compression` lz4 2, gzip 3, zstd 4 (so
     none 1, the filesystem option's numbering plus one); `data_replicas`
     1 is stored as 2;
   - `fields_set` has one bit per option set on the inode itself, counted
     from `data_checksum` in field order (data_checksum 1, compression 2,
     background_compression 8, data_replicas 16);
   - a file created in a directory with an option inherits it: the field
     is stored (`compression` 4) with no `fields_set` bit, and
     `get-file-option` lists it not;
   - the data follows the option: every extent of the lz4, gzip and zstd
     files, the inherited one included, is compressed with that codec
     (tests/oracle_kernel.rs);
   - setting an option also sets inode flag bit 12 (0x1000), on the
     inherited file too; what that bit is called is open.
   - what counts as an option for that flag (#379; the reference checker
     1.39.7 in the test VM, CI run 41316600071, one field of a `default.img`
     inode set at a time with the flag set or clear): an unflagged file with
     `project`, `nocow` or `inodes_32bit` set is "inode has_inode_opts flag
     wrong, should be 1", and a flagged file whose only option is `project`
     or `nocow` is clean. `casefold` counts on a directory, and not on a
     file, where a set flag is "should be 0".
   Still open: the other option fields (`promote_target`,
   `foreground_target`, `background_target`, `erasure_code`, `nocow`,
   `project`), which no image sets; and a compression level (`zstd:3`).
   The routes that showed nothing:
   - the FUSE mount refuses every `bcachefs.*` option xattr, and the
     reference tool's `set-file-option` through it, with "Operation not
     supported";
   - an option given to the formatter is not copied into any inode: every
     inode of the lz4, zstd, gzip, crc64, xxhash and bgcompress sets has
     its option fields 0, and of the casefold set too (`casefold: 1` in
     the superblock, `bi_casefold=0` in every inode);
   - mount options are filesystem-wide (S1 7.1), none per inode;
   - the reference tool's offline key editor (`kvdb`, S1 6.12) edits an
     inode only up to its fixed header in the pinned release: `update
     inodes <pos> bi_compression=2` answers "bch_inode_v3 has no field
     'bi_compression'" (write-study/kvdb-options.txt).
   The writer leaves the option fields 0 and writes data as the
   filesystem's options say, whatever an inode carries.
8. **Whiteouts and deleted keys across bsets**: SETTLED for what the aged
   image holds. Nodes of up to 78 bsets merge newest-bset-wins with deleted
   keys dropped, and the result equals the lister's keys exactly. A
   `whiteout` key type has not been seen yet.
9. **Dirent names longer than one key, and the 31-bit dirent offset
   change** (1.30) -- not exercised. (Casefolded dirents: question 18.)
10. **Dirent hash collisions** (#78). SETTLED by observation (S8). SipHash
    slots are 63 bits wide, so the write study collides names under
    `--str_hash=crc32c` instead: four 16-byte names whose XOR differences
    have a CRC of 0 collide under any seed. Created in order through the
    reference mount, they took four consecutive offsets in creation order.
    Removing the second left a `hash_whiteout` (u64s 5, no value) in its
    slot, and the others stayed. The dirents counter kept 7 keys, its bytes
    fell by 72 - 40, so a whiteout is a counted 40-byte key. Created again,
    the name took the whiteout's slot. A removal with nothing after it (the
    write study's unlink) deletes the key outright. So a name is looked up
    from its hash slot up, past other names and whiteouts, to an empty
    slot; the reader and the writer both do this. INFERRED for SipHash
    directories, where no collision can be made: the same rule.
13. **Node flags for btree ids of 16 and more** (#80). SETTLED (S8): a
    node's flags carry the id's low four bits in bits 0..4, the level in
    bits 4..8 and the id's higher bits from bit 9, for every node of every
    btree of every clean fixture and write-study image, ids 16 and above
    included (`btree::flags_id_and_level`, tests/oracle_node_flags.rs).
    The writer builds a new root's flags that way for any id. No write it
    makes yet needs a root for an id of 16 or more, so no such root has
    been judged by the reference checker.
12. **Flags bits 32..35 of an inode** are 3 in every inode of every
    dumped image (S4, tests/oracle_inode_fields.rs; #81); what they mean
    is open, and the writer copies them from the parent, which keeps them
    3. The accounting keys' versions are copied unchanged too; the
    reference checker accepts both.
15. **The xattr slot** (#77). SETTLED, INFERRED and checked (S8). The two
    of `aged`'s xattrs that did not fit (`user.on-a-directory`,
    `user.greeting`) were not about when they were set: their inodes'
    seeds never changed, and the same names misfit again on fresh images.
    One xattr of every name length from 1 to 24 showed the rule: the
    message is the namespace byte then the name, and SipHash-2-4 keyed
    `(hash_seed, 0)` over it, shifted right by one, gives the slot, except
    that a message longer than 8 bytes and not a whole number of words has
    a final partial word of a zero byte then all but the message's last
    byte. Names of 1 to 7, 15 and 23 bytes therefore fit the plain hash;
    the rest do not. `xattr::name_slot`, checked on every xattr of the
    write study's xattr images and all 45 of `aged`
    (tests/oracle_xattr_slots.rs).
16. **Superblock copies.** SETTLED. S1 (9.5.1): the copy with the highest
    valid `seq` is authoritative, and the standalone layout at sector 7 is
    consulted when the primary cannot be read. Observed (S4): every fixture
    carries three copies, at sectors 8 and 2056 and at the end of the
    device, each recording its own offset, all with one `seq`. The reader
    reads every copy and takes the highest `seq`, falling back to the
    layout at 3584 when the primary does not read; the checker reports a
    copy that does not read (`tests/oracle_superblock_copies.rs`).
17. **The string hash.** S1 (7.7): the `str_hash` option is one of crc32c,
    crc64 or siphash (the default), for dirents and xattrs alike; the
    inode's flags bits 20..23 carry the hash type. SipHash is 3 (S3, S4:
    every inode of every fixture, and the lister's `hash_type=siphash`).
    The reader scans a directory of any other type instead of hashing
    (`Filesystem::find`), the writer refuses to place a name in one
    (`siphash_only`), and the `strhash` fixture (`--str_hash=crc32c`) is
    read whole by scanning (`tests/oracle_strhash.rs`, which prints the
    number crc32c carries). crc32c is hash type 0, and its dirent offset is
    CRC-32C (initial value all ones, no final XOR) over the directory's
    `hash_seed` as eight little-endian bytes followed by the name
    (INFERRED by computing candidates against the write study's crc32c
    images, then checked against all 314 dirents of `strhash`:
    `inode::name_hash`, tests/oracle_collisions.rs). The xattr hash under
    crc32c is SETTLED (S8, #106): the same CRC over the seed, then the
    namespace byte and the name, with none of SipHash's rearranged final
    word; every xattr of the write study's xcollide images sits there, and
    four colliding names take that slot and the three after it, in the
    order set (`xattr::slot`, tests/oracle_xattr_slots.rs). Still open:
    crc64's number and inputs.

    The legacy SipHash fixture (`tests/data/legacy-siphash-867.bin`, #867)
    comes from the reference formatter 1.39.7 in a Debian
    `6.12.118+deb13-amd64` guest. The fixture builder verified it with the
    reference checker and a read-only kernel mount. The exported 256 MiB
    image's SHA-256 is
    `69fd32ecd2980ec1bdc27581883512529da96d67986ff76297c4b2303e4b03e8`.
    The committed raw deflate stream contains only its nonzero 4 KiB runs,
    each preceded by the offset and length as little-endian u64s. Expanding
    these runs into a zero-filled image reproduces the original digest.
    The reference lister calls the root's hash `siphash_old`. The root's
    stored hash type is 2. Lookups scan those directory entries, and the
    writer refuses to calculate their slots, naming `siphash_old` in the
    diagnostic. The [guest test](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/49669657990) exercises all five CLI refusal paths.
    Fixture provenance is recorded in the [kernel verification notes](https://github.com/antimatter-studios/diskjockey/blob/53bbc8af59ea00190ea2ac8b1f0e22b0e02ead5e/docs/constellation/cli-capability-checker.md#kernel-verification-from-2026-12-15).

18. **Casefolded directories.** SETTLED for what the reader needs (see
    Inodes and dirents above). The reference mount refuses `chattr +F` and
    `set-file-option --casefold` on a directory (`probe.txt`), but the
    formatter takes `--casefold` for the whole filesystem, and its mount
    then folds lookups. Still open: the folding of names beyond ASCII
    (Unicode's tables, "utf8-12.1.0" by the superblock printer's own
    words), which a lookup of such a name would need to hash, so the
    reader scans for it as stored (issue #111); whether
    `has_case_insensitive` alone marks a directory, or only with the
    superblock option, since no image has one without the other; and what
    bytes 9..10 of a casefolded dirent hold, 0 in every one seen and
    refused otherwise.
19. **Extent entries beyond ptr, crc32 and crc64.** S1 (9.1.3, 9.1.12)
    names crc128 (24 bytes, required under encryption), stripe pointers
    (erasure coding), a flags entry (poisoned) and a `reconcile` entry
    recording IO options, e.g. `[crc32, ptr, ptr, reconcile]`.
    **Reconcile is answered by the `bgcompress` fixture**
    (`--background_compression=lz4`, S3, S4): its listing shows
    `reconcile: need_rb=background_compression replicas=1 checksum=crc32c
    background_compression=lz4` after the pointer of 302 of its 440
    extents; those keys are 8 u64s against 7 for the same `[crc32, ptr]`
    without it, and the extra word in the image is
    `0x0000_0010_9010_0080`, whose first set bit is 7. The reader passes
    over that one word and reads the data; the files read back to the
    mount's SHA-256 (`tests/oracle_bgcompress.rs`). Still open: the
    word's fields, and whether it can be longer with other options set.
    **crc128 (kind 3) and flags (kind 6, poisoned at bit 7) are answered**
    by the `crc128` fixture and the `crc128-overwrite` and `poison` images
    (see Extents above); a crc128 nonce, only ever 0, is refused unless 0.
    **The stripe pointer is kind 4**, one word (S8, S3, S4: the fixture
    build's erasure-coding probe, three devices, `--erasure_code
    --replicas=2`, `probe-ec.txt`). The reference first writes each extent
    with two pointers, then rewrites it as `[crc32, stripe_ptr, ptr]` keys
    of 8 u64s once the stripe is made; in that copy `stripe_ptr: idx 1
    block 0` is the word 0x22010, `idx 1 block 1` 0x22030 and `idx 2 block
    0` 0x42010, through `idx 4`. So bits 5..12 are the block and bits
    17..63 the stripe index; bits 13..16, which the lister does not
    print, hold 1 in every one (S1 names a 4-bit redundancy). This reader
    reads one device, so a stripe pointer is refused by name. Kind 5 is
    the one kind no image has shown.

20. **gzip-compressed extents this writer makes** (#105). The writer
    stores data on an lz4 or zstd filesystem compressed, and the reference
    mount reads it back byte for byte (CI run 38013718306). On a gzip
    filesystem it wrote each piece as a raw deflate stream
    (`miniz_oxide`, level 6), the framing this crate decodes from the gzip
    fixture; the reference checker passed the image, and this crate reads
    it back, but the reference mount's daemon died reading it
    (`bcachefs: fatal SIGSEGV` in `fuse_read`, same run). Whether the
    stream differs from what the reference writes, or its userspace gzip
    path fails on any stream, was open. **Answered by the reference
    kernel module (#141):** the module stores gzip as a raw deflate
    stream too (the kernel image's `opts/compression-gzip`, first bytes
    `ed ca c1 09`), and a gzip file this writer made, on a filesystem the
    module had mounted, reads back through the module byte for byte and
    passes the reference checker (`kernel-written.img`). Data on a gzip
    filesystem is written gzip-compressed; where the reference mount's
    daemon still cannot read it, the module's read is the judge.
21. **How `bi_dev` holds a device node's numbers** (#251). It is a varint
    field after `bi_generation` (S3), but no image has held a character or
    block device, so how it splits into a major and a minor number has not
    been seen. `fs.bcachefs stat` reports both as null and the stored value
    as `bcachefs.dev`. A fixture with device nodes the reference mount made,
    compared with the mount's `st_rdev`, would answer it.

### Reflinks -- read

The reference kernel module (S10, `scripts/kernel-oracle.sh`) clones a
3 MiB file with FICLONE; the reference lister's view of the extents and
reflink btrees is kept as `kernel.extents.txt` and `kernel.reflink.txt`.

- Both files' extents become `reflink_p` keys (type 15, 7 u64s: a 16-byte
  value), each covering a range of the file as an extent does. The lister
  prints `idx N front_pad 0 back_pad 0 may_update_opts`: the first word's
  low 56 bits are `idx` (S1 9.1.6 says 56 bits) and bit 57 is
  `may_update_opts`; the second word is 0 with both pads 0, so where each
  pad sits in it is still open.
- The shared data is in the reflink btree (id 7) as `reflink_v` keys
  (type 16) at `0:end`, `size` sectors long, like an extent: a u64
  refcount (2 for a file and one clone), then an extent's entries
  (`crc32`, then `ptr`).
- A `reflink_p` at file sectors `start..end` reads the reflink btree's
  sectors `idx..idx + (end - start)`.
- Judged: every file the kernel wrote, the clone and its source included,
  reads back here at the SHA-256 its mount reported, and every pointer's
  index and flag match the lister (`tests/oracle_kernel.rs`). The checker
  does not yet follow a reflink, and the writer will not free one (it
  would have to drop the shared extent's refcount).

### Snapshots and subvolumes -- read

The recursive CLI (#260) uses these existing observations to enter each
subvolume at its root and snapshot; directory identity includes both fields.
Its guest regression compares the paths, types and inode numbers with GNU
find through the reference FUSE mount of the reference-made `kernel` tree,
and root/snapshot IDs with the reference lister. Damaged copies exercise
revisited and unreadable directories. These are black-box checks scheduled
for CI; no new format layout is inferred and no reference source is read.

The reference tool, run in the kernel oracle's VM (S10,
`scripts/kernel-oracle.sh`), makes a subvolume `sv`, fills it, snapshots
it as `snap`, then changes, removes and adds a file in `sv`. The lister's
view of the subvolumes, snapshots, snapshot_trees, inodes, dirents and
extents btrees is kept as `kernel.<btree>.txt`.

- Subvolumes (btree 8, key type 21) at `0:id`: the first word's high half
  is the subvolume's snapshot and the second word its root inode (`sv`: 2,
  snapshot 4294967292, root 2305843009213693952; `snap`: 3, snapshot
  4294967293, the same root inode). The third word holds
  `creation_parent` in its low half and `fs_parent` in its high half.
- Snapshots (btree 9, key type 22) at `0:id`: the first word's high half
  is the parent (0 for a tree's root), the second word the two children,
  the third `subvol` in its low half and `tree` in its high half, the
  fourth the depth in its low half and the first skiplist entry in its
  high half, the fifth the other two entries (`sv` and `snap`: `depth 1
  skiplist 4294967294 4294967294 4294967294`; each tree's root: `depth 0
  skiplist 0 0 0`). Taking
  the snapshot made 4294967294 the interior parent of the two leaves
  4294967292 (`sv`) and 4294967293 (`snap`); the keys written before it
  are at 4294967294.
- Snapshot trees (btree 15, key type 31) at `0:id`: the value's one word
  holds the master subvolume in its low half and the root snapshot in its
  high half (tree 2: `subvol 2 root snapshot 4294967294`).
- A dirent of type 16 (`subvol`) names a subvolume: the low half of its
  first word is the subvolume and the high half its parent (the lister's
  `sv -> 1 -> 2`).
- Visibility: a snapshot sees keys at its own id and its ancestors'; at
  one position the nearest wins. `new.txt`'s dirent and the changed
  file's new inode and inline data are at `sv`'s 4294967292, beside the
  old ones at 4294967294; the removed `gone.txt` is a
  `whiteout` (key type 1) there over its dirent at 4294967294, which
  `snap` still sees. A file keeps its inode number in every snapshot.
- Judged: every file, directory and symlink in the root subvolume, in
  `sv` as it is now and in `snap` as it was reads back at the inode
  number, mode and SHA-256 the kernel's mount reported
  (`tests/oracle_kernel.rs`). The writer and the checker still read one
  snapshot, the root subvolume's.
- Links checked (#220): a snapshot tree's master subvolume is in the
  subvolumes btree; a snapshot's tree is in the snapshot_trees btree and
  its root is the root the snapshot's parents lead to; a skiplist entry is
  0, the snapshot, or one of its ancestors. A parent cycle, or a parent the
  snapshots btree does not have, leads to no root, and the walk is
  bounded. The rules come from S1's prose (9.4.2: snapshots form trees,
  each with a `snapshot_tree` entry for its root and its master
  subvolume; 9.4.3 and 9.4.4: a skiplist of ancestors, at or above the
  snapshot; the recovery pass list: a tree's master subvolume is a real
  subvolume) and from the reference checker's findings on damaged images
  (S3): "snapshot tree points to missing subvolume", "snapshot with bad
  skiplist pointer" and "snapshot points to missing/incorrect tree".
  `tests/check_oracle.rs` has the reference judge each damaged image the
  checker is held to, a parent cycle included (CI run 38699997306).

- Snapshot key positions (S3, #219/#220): the retained report from CI run
  38749903964, job 116473259222, at `cb33c4ea03cbe0c7a6ff720f8a3e7aa2983f079e`
  records `default.img` seed 51. Its snapshot key at
  `0:4294967295:4294967294` keeps the root snapshot's value unchanged;
  the reference rejects its nonzero snapshot field with
  `bkey_snapshot_nonzero`, and this checker reports it under the same
  code from its key-field checks (#226). The snapshot ID belongs in the
  offset; the key's snapshot field must be zero.
  `oracle_check_snapshots.rs` checks the unchanged value and the stored
  mutation; `check_oracle.rs` requires both a clean native control and
  the native nonzero-snapshot finding. Current-head CI is still required;
  no differential baseline entry is added or broadened.

- Snapshot subvol flag (S3, #219, 2026-10-27): in the harness guest, one
  bit at a time of the low half of each `kernel.img` snapshot value's first
  word (bits 0..7 and 31) was flipped through the writer, and the
  reference checker judged each copy. Bit 1 (`0x2`) is the subvol flag: it
  is set on the three snapshots that name a subvolume (4294967292 with
  subvolume 2, 4294967293 with 3, 4294967295 with 1) and clear on the
  interior node 4294967294, which names none. Flipped either way it draws
  "snapshot node N has wrong subvol flag"; no other probed bit drew any
  finding. Clearing the subvolume (the third word's low half) of a leaf
  that a subvolume points at draws "snapshot leaf missing subvol backref"
  instead. The checker reports `snapshot_subvol_flag_wrong` when the flag
  is set with no subvolume or clear with one; `tests/check_oracle.rs`
  holds both directions against the reference. No reference source was
  read.

### First differential checker baseline (S3, #164)

CI run [38579070302](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38579070302)
at PR #217 head `034ded6` compared 648 cases with reference checker 1.39.7.
The `differential-report` artifact's `report.md` has SHA-256
`9789454d87c7eb69f274b70eefe54a78ab09ce47a73f08da95d45a39d10a8e0d`.
All eight unchanged controls were clean to both checkers; this crate had no
panics and no findings missed by the reference. The reference found corruption
in 97 cases this checker called clean, grouped into 46 exact classes.

The allocation and allowed-key-type gaps (15 classes) are tracked by #163;
metadata key lengths, snapshots, positions and values (23 classes) by #219;
snapshot links and skiplist pointers (three classes) by #220; inode directory
size, journal sequence and sector counts (four classes) by #221; and a torn
node with fewer written sectors than its parent requires (one class) by #222.
These facts come from the tools' printed diagnostics on non-crashing cases,
not from their implementation source. They establish missing validation, not
general rules for unobserved key types.

`fuzz/differential-baseline.tsv` records only these measured direction,
mutation-structure and folded-diagnostic triples, each naming its open issue.
They remain known defects; a fixing PR removes an entry after the same
oracle comparison confirms its class is gone. New triples, invalid controls
and crate panics still fail the differential run. The two reference crashes
or faults were counted only, with their identities and data excluded.

Removed since, each by the pull request that fixed it after a run at seed 0
no longer found it: #220's three snapshot-link classes (#224).

### Rebuilt-fixture differential control (S3, #227)

Main control [38698985871](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38698985871)
at `91a47a206cb4ada85cb322775af438a60b03eb6e` used the fixtures rebuilt by
main run `38680345154`, reference checker 1.39.7, seed 0 and 80 cases per
fixture. Its `differential-report/report.md` has SHA-256
`72011e7f6567b072cc8dcf3bc97e7a0a3dd2560da38b9b306c8e312722db5876`.
The 648 cases comprise eight unchanged controls and 640 mutations: 445 both
clean, 93 both finding something, 104 reference-only, one crate-only and
five reference crashes, faults or hangs (counts only). No crate panic occurred.
All unchanged controls were clean to both after the report's normal
fixture-specific recovery messages were accounted for.

Rebuilt images have different node layouts, so the same node-mutation seeds
can expose different checks. This control adds eight exact baseline classes:

| observed disagreement | example | open work |
|---|---|---|
| accounting key in the extents tree | default seed 50 | #163, allowed key types |
| allocation-key diagnostic, with the allocation-pass prefix | block4k seeds 3 and 45 | #163, allocation validation |
| allocation-key diagnostic, without that prefix | lz4 seed 48 | #163, allocation validation |
| accounting mismatch at an unknown tree id | aged seed 45 | #163, accounting consistency |
| accounting key with trailing junk, inode-count kind | kernel seed 64 | #219, metadata key invariants |
| extent past the inode's reported size | kernel-written seed 19 | #221, inode metadata consistency |
| accounting key with trailing junk, replica kind | kernel-written seed 68 | #219, metadata key invariants |
| missing backpointer here, clean to the reference | default seed 55 | #230, unresolved disagreement |

The last case re-stamps a 32,768-byte node at byte 2,752,512. This checker
reports an absent backpointer for extent `2147483894:1:U32_MAX` at device
sector 15124, offset 0; the reference exits 0 without a finding. This does
not establish which checker is right. Issue #230 requires the changed-byte
and reference-lister evidence before changing the production backpointer
check. Its exact `ours-only / node / check:missing_backpointer` baseline
entry tracks that unresolved question; it does not declare the image valid.

These entries acknowledge measured disagreements, not completed driver
fixes. No wildcard, old baseline entry, checker assertion or oracle check
is removed. New classes, failed controls and crate panics still fail.

PR run [38718924048](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38718924048)
at `3be1c2a9bbb50465182ad10dd8a8158eed6b89f3` (differential job 116368360626,
report SHA-256
`8921a81d0a0d720476af6e2c31f4c2c3f06c13309b36dac66eb9f2e23e25cacb`) shows
the fixture source is not fixed: the job fetches the fixtures of the newest
green main run, so the same seeds reached different nodes. Of its 648 cases,
454 were both clean, 90 both found something, 98 reference-only, none
crate-only and six reference crashes, faults or hangs. None of the eight
classes above occurred, and three further exact classes did:

| observed disagreement | example | open work |
|---|---|---|
| accounting key with nonzero size, device-data kind | kernel seed 37 | #219, metadata key invariants |
| backpointer with nonzero snapshot, node re-stamped | kernel seed 53 | #219, metadata key invariants |
| dirents accounting mismatch after a dirent offset change | kernel-rootsnap seed 0 | #163, accounting consistency |

The third case also shows the reference reporting a duplicate dirent hash key
at a wrong offset, which this crate called clean. These entries are tracked
gaps, not fixes.

The fixture source is recorded, not inferred: the job's own fetch log reads
`fixtures from run 38714446443: 55 images`. That is main CI run
[38714446443](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38714446443)
at `b23f1a198d3a7c9855f52f48ad84a88b85f2b7fc`, fixtures artifact 11963530352,
digest `sha256:ea2151e74da19320ae6de32f1a1d332847cf44bb0bf7643af68c4e151aa7ec3c`.
The baseline lines above were measured on fixtures 38680345154.

Every report now names its fixtures (run, artifact, artifact digest and the
tarball's SHA-256), and a dispatch can judge a named run's fixtures, refusing
one whose artifact digest differs. The three classes above reproduce with:

    gh workflow run differential.yml -R antimatter-studios/rust-fs-bcachefs \
      -f cases=80 -f first_seed=0 -f fixture_run=38714446443 \
      -f fixture_digest=sha256:ea2151e74da19320ae6de32f1a1d332847cf44bb0bf7643af68c4e151aa7ec3c

Ordinary runs keep judging the newest green main run's fixtures, so new
findings still surface. The artifact expires 2026-10-22T10:01:45Z (seven-day
retention).

A replay dispatch (`gh workflow run differential.yml -f replay=true`) takes
the fixture run, digest, case count and seed from
`fuzz/differential-replay.tsv`, which names the three cases (`kernel-37`,
`kernel-53`, `kernel-rootsnap-0`) and each one's exact class. The judge keeps
those cases only (`--keep`; no case is kept by default): each case's mutation
patch, its `cases.tsv` row with this crate's verdict, and the reference's
whole output. It keeps them only when the reference judged the case without
crashing or hanging, so no crash or hang is kept, even as an artifact. The
replay step then fails unless every named case was kept and lands in exactly
its class. The kept cases are uploaded as the `differential-replay` artifact
for 30 days. The fixture image plus the patch rebuilds the mutated image, so
whole images are not stored.

A replay pin may name an agreement class too (`both-clean` or `both-found`,
#978): the replay reader accepts all four classes and still fails unless the
class and its signature match exactly. Under the newest reference
`1.40.2+git20261226230530.cfda2077f3a8`, resolved at run time, dispatched from
main `fbd1d1b` on 2026-12-27 in runs 52032296789 and 52032299920 (recorded on
#703), the #227 and #230 cases changed verdict:

- `kernel-37` and `kernel-53` were `ref-only` with the reference's
  `invalid bkey in btree_node ...` lines under 1.39.7, now `both-clean`.
- `kernel-rootsnap-0` was `ref-only` with `check_allocations...accounting
  mismatch...` under 1.39.7, now `both-found` at this crate's
  `check:accounting_mismatch`.
- `default-55` was `ours-only` `check:missing_backpointer` under 1.39.7, now
  `both-clean`; its listings and unchanged control remain pinned.

The owner ruled the newest reference authoritative where its verdicts
changed, so the pins hold the new classes; no control, listing or floor is
dropped.

Removed since, each by the pull request that fixed it after a run at seed 0
no longer found it: #221's four inode-metadata classes (#225), and
#219's sixteen size and snapshot classes (#226).

### Inode metadata against the rest (#221)

- A directory's size is 0: the lister prints `bi_size=0` for every
  directory of every listed fixture (S3), and the reference reports
  "directory with nonzero i_size" for one made 2^64 - 1.
- An inode's sector count is the sum of the sizes of its extents btree
  keys of type extent, reservation, reflink_p, inline_data (and its 1.40
  form inline_data_v2) and an `error` extent, at its own snapshot.
  Measured (S3) over every inode the lister prints, on default,
  lz4, zstd, gzip, nocsum, xxhash, crc64, block4k, aged, strhash,
  bgcompress, crc128, crc128-overwrite, casefold, kernel, kernel-prealloc
  and probe: no exception, compressed extents counting their key's size.
  Where an inode's extents have keys at other snapshots too, which of them
  a version of the inode counts depends on what its snapshot sees (S1
  9.4), and the checker does not judge it. The reference reports
  "incorrect i_sectors: got N, should be M".
  Nightly run 51939544212 (reference 1.40.2+git20261226002404.7aea659be4c2)
  changed `kernel-rootsnap.img`'s inline_data_v2 extent at
  `2147483650:1:4294967293` into an `error` key of the same size (seed
  1665075) and the reference checker was clean. Black-box reference 1.40.2
  `fsck -n` runs on 2026-12-29 on that image reported "incorrect i_sectors:
  got 0, should be 1" with the inode's bi_sectors set to 0 and "got 2,
  should be 1" set to 2: an `error` extent counts toward its inode's sector
  total. This checker now counts it (#993).
- An inode's journal sequence is the journal's when it was last written
  (S1 6.12 and 8.3 name the field `bi_journal_seq`, and "a
  bi_journal_seq in the future" as a state the reference corrects).
  Every fixture's inodes are at or below the sequence it was shut down at
  (S3). The reference compares with the sequence its own journal is at
  while it checks ("inode journal seq in future (currently at 45)" on lz4,
  shut down at 43): it skips 64 past the last entry read after an unclean
  shutdown (S1 1.3), and its run advanced at most 6 on any fixture, from
  "recovering from clean shutdown, journal seq N" to "clean shutdown
  complete". The checker reports a sequence more than 128 past the newest
  written, past anywhere the reference's journal can be while it checks;
  nearer ones are not judged.

### Dirent hash reachability (#221, #225)

Completed differential run `38759380443` at `c5d1c60`, reference checker
1.39.7, seed 0 and 80 cases per fixture, found the reference-only class
"hash table key at wrong offset" on kernel seed 45. The same branch's
completed CI run `38759379043` failed the five-slot displacement regression;
its hash-whiteout control passed.

The collision observation in question 10 supplies the lookup rule: a
dirent must be reachable from its name's hash slot through consecutive
dirents or hash whiteouts. The checker uses the stored folded name for a
casefolded entry, and leaves an unknown hash type unjudged, matching the
reader's existing policy. `tests/check_oracle.rs` additionally requires the
reference checker itself to reject the five-slot displacement and accept
the one-slot displacement past a hash whiteout. These guest assertions are
retained as independent controls; their post-fix CI result is still pending.

## Retained default seed 74: checksum bytes and independent read

Completed red run 38749903964/job/116473259222 and exact replay
38840695392/job/116779857712 report an extent-data disagreement. Retained
artifact 12020594852 has SHA-256
`b43a64bb47570793022dc04e0bd7231b75e3bc8b351e1c3719302a189fda1c34`;
its patch SHA-256 is
`ee572579a8b995cbe6a8950a759560baec5297638f12dcc95f0981ab84c68c67`.
Applied to fixtures artifact 11977252185 from run 38741040375 (archive
`9f112ded30a1894c5d83948fb2c525ff075afaff74acc3e82b63deb98493007e`),
only six image bytes differ: 3041280–3041283 (the re-stamped bset checksum)
and 3041646–3041647 (the extent checksum's upper 16 bits). No file data changed.
At byte 3041640, the little-endian crc32 entry changes from
`0x0a2f1ba705000002` to `0x00011ba705000002`. Tag, one-sector sizes,
zero offset, checksum type 5 (CRC32C), and no compression remain unchanged.
CRC32C has 32 stored bits here: matching low 16 bits does not validate it.

Existing black-box native artifact 12011667570 from run 38818320145 has
SHA-256 `ae6ea81e1866f4be19d6ad40c9b1753004db949e12c1948e49fff9a54ea326b0`.
Its identical patch and reference extent listings corroborate that decoding.
Reference fsck accepts both images, but its FUSE reader reads the unchanged
inode 2147483904 at `many/file-0242.txt` with the expected content digest,
and returns EIO for that same inode on the mutated image. Thus fsck exit 0
is not a data-integrity verdict. Correlation requires that archive, complete
physical control/mutated image digests, patch digest, reference version and
every case field; absent or different evidence preserves the disagreement.
CI regrades the retained native observations with positive and negative
controls, and independently reapplies the checked-in exact-byte patch. No
GPL source was consulted and no writer or checksum validation was changed.

The same physical disagreement recurred on #225 at `4865d20`, completed
run `38855619610` / job `116826294741`. Run `38857827089` on #224
verified this binding and its rejection controls against the identical
fixture archive. #225 retains its own fixture selector and disagreement
baseline; fresh CI on the integrated head is required.

### A key's own size and snapshot (S3, #219)

Run 38579070302's report shows the reference checker refusing a key after only
its size, or only its snapshot, was changed and the key committed through
the writer. It printed "size != 0, deleting" (counted as
`bkey_size_nonzero`) for a size on an inode_v3 key in inodes, a dirent in
dirents, a subvolume, an lru `set` key, a backpointer, a bucket_gens key, a
snapshot_tree, the logged_ops inode_alloc_cursor, and accounting keys of the
`btree` and `inum` kinds. It printed "nonzero snapshot, deleting" (counted as
`bkey_snapshot_nonzero`) for a snapshot on a subvolume, a snapshot key, and
the `set` keys of lru, need_discard and freespace. A freespace key in the
same report carries a size of 1894 sectors and is refused only for its
snapshot, so neither rule belongs to a key type or a btree alone: the
checker judges exactly the observed pairs of btree and key type, and every
other pair is an open question until an oracle is seen to answer it.

Nightly run 39756419740 (seeds from 1659840) added the logged_ops
inode_alloc_cursor to both rules' neighbours (#376). The cursor moved to
snapshot 4294967294 on `default.img` and `block4k.img` (seed 1659898) was
refused as "nonzero snapshot" (`bkey_snapshot_nonzero`). The cursor moved off
inode 1, to U64_MAX on `aged.img` and `kernel.img` (seed 1659851) and to 0 on
`kernel-rootsnap.img` (seed 1659879), was refused as "k.p.inode bad"
(`inode_alloc_cursor_inode_bad`). Every fixture's cursor is at inode 1, so
the checker reports a cursor at any other inode; its offset varies between
fixtures and is not judged.

Nightly run 38878947701 added three more pairs (#219). The root snapshot at
`0:4294967295:0` given size 1 on `aged.img` (seed 1659430) and size
4294967295 on `kernel.img` (seed 1659425) was refused as "size != 0"
(`bkey_size_nonzero`). So was the subvolume_children `set` key at `1:2:0` of
`kernel-rootsnap.img`, given the same two sizes (seeds 1659417 and 1659425).
The snapshot_tree of tree 2, moved to snapshot 4294967294 on `kernel.img`
(seed 1659439), was refused as "nonzero snapshot" (`bkey_snapshot_nonzero`).
The checker judges exactly those pairs: snapshots/snapshot and
subvolume_children/set for a size, and snapshot_trees/snapshot_tree for a
snapshot.

Run 39018152705's aged-fixture mutation at seed 1659445 changed only the key
type at `0:2040:0` in the freespace btree, from `set` to
`logged_op_truncate`. The reference checker reported `invalid key type for
btree freespace (logged_op_truncate)` and deleted it; this checker had
reported the image clean (#257). The guest regression repeats that exact
mutation on the pinned `aged.img` and requires both checkers to report the
type refusal. It is the first measured key type for freespace beyond its
ordinary `set` keys; other types there remain open.

The same differential report's aged-fixture mutation at seed 1659510 changed
the key type at `2147487679:1366636819568056465:U32_MAX` in the xattrs btree,
from `xattr` to `lru`. The reference checker reported `invalid key type for
btree xattrs (lru)`; this checker had reported the image clean (#259). The
guest regression repeats that exact mutation on the pinned `aged.img` and
requires both checkers to report the type refusal. It is the first measured
key type refusal for xattrs; no other pair is inferred.

The kernel-fixture mutation at seed 1659510 changes the key at `0:266:0` in
the freespace btree from `set` to `lru`. The reference checker reports
`invalid key type for btree freespace (lru)`; this checker reports
`invalid_bkey` for the same key. The guest regression plants that exact
mutation in the pinned `kernel.img` and requires both verdicts. This
establishes only that `lru` is refused in freespace; no other type is inferred.

The kernel-fixture mutation at seed 1659466 changes the key at `1:4:0` in
`logged_ops` to `inode_v3` and commits it. The reference checker reports
`invalid key type for btree logged_ops (inode_v3)` for its 16-byte value;
this checker now reports `invalid_bkey` for that exact pair. The guest
regression repeats the mutation against both checkers. This establishes only
that `inode_v3` is refused in `logged_ops`; no other pair is inferred.

### A key's position and its value's lengths (S3, #219)

The same report shows four more refusals, each after one change:

- A subvolume moved to offset 0 (`POS_MIN`), or to inode U64_MAX, was
  refused with "invalid pos" (`subvol_pos_bad`). Every subvolume the
  fixtures hold is at `0:id` with an id of 1 or more, so the checker
  refuses a subvolume at offset 0 or at any inode other than 0. The inode
  rule is the one step past what was observed (only U64_MAX was tried). A
  differential run that tried another inode and saw the reference accept
  it would show this as a class only this crate finds.
- A snapshot_tree moved to offset 0 was refused with "bad pos"
  (`snapshot_tree_pos_bad`).
- The lister prints an accounting key whose inode is `6 << 56 | id << 48`
  as `btree btree=NAME`, with the btree of that id: logged_ops (17) and
  subvolume_children (19), with offset and snapshot 0. One such key moved
  to snapshot 1, and one whose inode also had `0xff0000` set, were refused
  with "junk at end of accounting key" (`accounting_key_junk_at_end`).
  Other kinds of accounting key were not seen changed this way and are
  not judged.
- An xattr whose value's first word was set to all ones was refused with
  "value too small (5 < 8225)" (`xattr_val_size_too_small`): a name of
  255 bytes and a value of 65535, after the 4-byte header, need 8225 words
  where the value has 5. The checker refuses an xattr whose header's two
  lengths, with the header, are longer than its value (the layout in
  `src/xattr.rs`).
- Differential run 38753768243 changed a dirent of `kernel-rootsnap.img`
  (seed 10) into an xattr; the reference deleted it with "invalid key type
  for btree dirents (xattr)" (`bkey_invalid_type_for_btree`). The checker
  refuses that one pair, an xattr in the dirents btree; other pairs of key
  type and btree were not seen and are not judged.

The inode node case of the same report (a re-stamped node, `default.img`
seed 44) is still open: the report cuts off the reference's reason.

### An accounting key's own fields (S3, #219)

The differential baseline's three `node` classes of #219 had the reference
checker refuse an `nr_inodes`, a `replicas` and a `dev_data_type`
accounting key on read ("invalid bkey in btree_node btree=accounting"),
with the reason cut off by the report's signature. A guest probe on
2026-10-27 changed one field of the first key of each kind on
`default.img` and on `kernel.img`, committed it through the writer (a
`deleted` key at the old position when the position moved) and read
`bcachefs-ref fsck -n`. Both fixtures answered alike:

- `nr_inodes` (`[kind]`) at snapshot 1, at offset 1 or `1 << 63`, or with
  inode `0xff` or `1 << 48` set; `replicas btree: 1/1 [0]` (`[kind, data
  type, nr_devs, nr_required, devs]`) at snapshot 1, at offset 1, or with
  inode `0xff` or `1 << 16` (the byte after its one device) set; and
  `dev_data_type` (`[kind, dev, data type]`) at snapshot 1, at offset 1,
  or with inode `0xff` or `1 << 32` (the byte after its data type) set:
  each "junk at end of accounting key" (`accounting_key_junk_at_end`).
  The position is read as the byte string inode, offset, snapshot, each
  big-endian, and any nonzero byte after the kind's fields is reported.
- `replicas`: nr_devs 0 (`1/0 []`) was "accounting key replicas entry
  with nr_devs=0"; nr_required above nr_devs (`2/1 [0]`, `5/1 [0]`) was
  "bad nr_required"; two devices `[0 0]` was "unsorted devs" (all
  `accounting_replicas_bad`). The checker reports devices that are not in
  strictly increasing order. nr_required 0 was refused differently
  ("accounting not marked in superblock replicas", at accounting_read),
  as were devices 1 and 254 ("insufficient devices online") and `1/2
  [0 1]` ("accounting entry points to invalid device 1"); none of those is
  judged by the key's own fields here.
- Values: none on `nr_inodes` or `replicas` was "bad val size (0 < 8)";
  four counters on each of the three kinds was "accounting key with 4
  counters, should be N" (N 1, 1 and 3), five on `dev_data_type` "with 5
  counters, should be 3" (`accounting_key_counters_bad`). Three counters
  on `nr_inodes` and `replicas` and one on `dev_data_type` were accepted,
  so the checker reports more than three counters, or none on the two
  kinds where none was seen refused. An empty `dev_data_type` was not
  tried and is not judged.
- `dev_data_type` naming device 5 or 254 was "accounting entry points to
  invalid device" at accounting_read, and data type 255 or 20 was refused
  later in the run; this checker already reports those as an accounting
  mismatch.

No other kind of accounting key was changed this way, and none of these
rules is applied to one.

### A replicas accounting key at accounting read (S3, #422, #423)

Black-box guest probes on 2026-11-03 used reference checker 1.39.7 and copies
of the reference-made fixtures from CI run 41559793981 (fixtures artifact
13197033902, digest
`sha256:a48a40038313e8c3f954615f91cae6abde7f307b675958e91bf645c8328f8d2a`).
The writer's raw insert moved the first `replicas` key of `default.img` and
`kernel.img`, or added one beside it holding 8 sectors, and only the printed
verdict and exit status of `bcachefs-ref fsck -n` were read. `reconcile.img`,
`block4k.img`, `kernel-reuse.img` and `kernel-rootsnap.img` gave the same
verdicts on a sample of the same changes. No reference source was read.

Every fixture is one device, device 0. In the order the reference judges an
entry, naming a device means naming one that is not 0 and not 255:

| Entry holding anything | Reference verdict | Kind |
|---|---|---|
| Names a device, fewer of its devices here than it requires, not `cached`: `1/1 [1]`, `1/1 [254]`, `1/2 [1 2]`, `1/2 [1 255]`, `2/3 [0 1 2]`, `3/4 [0 1 2 3]` | "insufficient devices online (N) for replicas entry btree: ...", and the filesystem does not start | `insufficient_devices_to_start` |
| Names a device otherwise: `1/2 [0 1]`, `1/3 [0 1 2]`, `0/1 [1]`, `1/2 [0 254]`, `cached: 1/1 [1]` | "accounting entry points to invalid device N", "not fixing" | `accounting_to_invalid_device` |
| Data type `free`, `sb`, `journal` or `btree`, in no entry of the superblock's replicas_v0 field: `btree: 0/1 [0]`, `btree: 1/1 [255]`, `btree: 1/2 [0 255]`, `free: 1/1 [0]`, `sb: 0/1 [0]` | "accounting not marked in superblock replicas", counted as `accounting_replicas_not_marked` | `accounting_replicas_not_marked` |
| Data type 12 or above, naming no device: `1/1 [0]`, `0/1 [0]`, `1/1 [255]` | No refusal at accounting read. At check_allocations, "accounting mismatch for replicas (unknown data_type N): 1/1 [0]", "got 8", "should be 0" | `accounting_mismatch` |

Data types 0 to 11 print as `free`, `sb`, `journal`, `btree`, `user`, `cached`,
`parity`, `stripe`, `need_gc_gens`, `need_discard`, `unstriped` and `multiple`;
every value from 12 to 255 printed as `(unknown data_type N)` on `default.img`.
Types 4 to 11 are never "not marked", whatever the entry. `btree: 1/1 [0]` is
the only entry the fixtures' clean superblocks list (`03 01 00`), and
replicas_v0 holds no `nr_required`, so listed entries require one copy.

A key whose counters are all zero is judged by none of these, on any entry. The
first row reads every counter; the other three read only the first.

The reference also refused `2/2 [0 1]`, `3/3 [0 1 2]` and `4/4 [0 1 2 3]` as
"accounting key replicas entry with bad nr_required", deleting the key, even
holding nothing. `2/3` and `3/4` were not, nor is `1/1`, so the rule is a
`nr_required` above one that is not below `nr_devs`.

Two things stay open. The newer replicas field (type 7) is in no fixture, so
what it holds is unread, and the "not marked" rule is not applied to a
superblock without replicas_v0. The writer's raw insert does not plant into a
fixture shut down uncleanly, so these verdicts are unmeasured on one; the rules
apply there too, and the unclean fixtures' own keys give no finding.

### Replicas counters against held sectors (S3, #497)

The black-box guest probes recorded in issue #497 used reference checker
1.39.7 on copies of the reference-made `default.img`. Setting the first
`replicas btree: 1/1 [0]` counter to zero produced `got 0, should be 1408`.
Moving that counter to `replicas user: 1/1 [0]` produced `got 1408, should be
14809`, with the absent btree entry reported as `got 0, should be 1408`.
Adding a counter of eight at `cached`, `parity`, `stripe`, `need_gc_gens`,
`need_discard`, `unstriped` or `multiple` produced `got 8, should be 0`.
The same eight at `user: 0/1 [0]` or `user: 1/1 [255]` also produced
`got 8, should be 0`. The reference printed `accounting mismatch for
replicas` in each case and exited 9. No reference source was read.

For the clean single-device fixtures, the allocation btree's dirty-sector
totals by data type are an independent on-disk measure of these expected
counters. Comparing them is limited to the single-device, clean state whose
allocation accounting this checker already validates (#163).

### subvolume_children entries and their parent (S3, #219, #382)

Our own walker reads two `set` keys in `kernel.img`'s subvolume_children
btree (19): `1:2:0` and `1:3:0`. The reference lister shows subvolume 2
(`sv`) with `creation_parent 0 fs_parent 1`, and subvolume 3 (`snap`, the
snapshot of `sv`) with `creation_parent 2 fs_parent 1`. The reference
checker calls the unchanged image clean.

Three black-box cases in the harness guest (`tests/check_oracle.rs`, red
CI run [40534384950](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/40534384950))
each move one entry. Each writes a `deleted` key at the old position and
the entry at the new one:

- `1:3` to `2:3`, under `snap`'s `creation_parent`
- `1:3` to `U64_MAX:3`
- `1:2` to `1:4`, a child no subvolume is

The reference reports each one as "check_subvol_children...incorrect entry
in subvolume_children btree P:C, not fixing", with the new P:C. Before
that it reports "check_subvols...subvolume not set in subvolume_children
btree at 1:3" (or `1:2`) for the entry that is now missing.

An entry at `parent:child` therefore names subvolume `child`, and
`parent` is that subvolume's `fs_parent`, not its `creation_parent`: the
unchanged `1:3` is accepted and `2:3` is not. The checker reports
`subvol_children_entry_wrong` for a live `set` entry whose child the
subvolumes btree does not have, or whose subvolume's `fs_parent` (the high
half of the value's third word, "Snapshots and subvolumes -- read") is
not `parent`.

The reverse rule is not judged yet: a subvolume with a parent but no
entry. The reference names it "subvolume not set in subvolume_children
btree", but it was only seen together with a moved entry, never alone.
No reference source was read.

### Keys on a device the filesystem lacks (S3, #163)

Nightly differential run 38878947701 changed only the inode field, the
device, of a key in each of two btrees filed by `device:bucket`, and
committed it through the writer's raw `insert`, on one-device fixtures:

- an alloc key, moved from device 0 to device 1 on `aged.img` (at 1:28:0)
  and `kernel-written.img` (at 1:0:0), seed 1659438;
- a bucket_gens key, moved from 0:0:0 to 1:0:0 on `kernel.img`, seed 1659387.

Each time the reference checker stopped, exit 1, with "pointer to
nonexistent device 1": in check_allocations for the alloc key and in
alloc_read for the bucket_gens key. This crate had called each image clean,
because every pass over those btrees reads only the keys of the
filesystem's own device.

The checker now reports `pointer_to_nonexistent_device` for a live key of
alloc or bucket_gens whose position names a device other than the
filesystem's one device. A deleted key or a whiteout holds no bucket and is
not judged. No rule is inferred for the other btrees filed by device
(freespace, need_discard, backpointers, lru), because no run has moved one
of their keys to another device. The unit cases cover the rule, and
`tests/oracle_check_key_fields.rs` repeats the three mutations on the
fixtures they were seen on. Only black-box output was read.

Nightly differential run 39756419740, re-run on the top of stack #365 as run
39764355709, moved the backpointer at `0:390070272:0` of
`kernel-rootsnap.img` to inode U64_MAX, its device (seed 1659851). The
reference reported "check_btree_backpointers...backpointer for missing
device", where this checker had called the image clean (#383). The checker
now reports `backpointer_for_missing_device` for a live backpointer whose
device is not the filesystem's one device. Freespace, need_discard and lru
are still not judged by device.

### Snapshot inode positions (S3, #253)

The current-main nightly-equivalent [run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705)
at `08c02dc10add07ffce512a8787869c9a39abcd3c` judged 648 cases with reference
checker 1.39.7, 80 mutations per fixture starting at seed 1659440. Its
fixtures came from run 38741040375, artifact 11977252185, digest
`sha256:9f112ded30a1894c5d83948fb2c525ff075afaff74acc3e82b63deb98493007e`.

Three cases moved a snapshot key to inode U64_MAX while leaving its value,
offset and snapshot unchanged. The report's default and block4k examples
(seed 1659458) move the root snapshot to `U64_MAX:4294967295:0`; the
reference reports `snapshot_pos_bad` ("bad pos, deleting") and this crate
reported clean. Run 38878947701 had already observed the same refusal at
inode 1 (`default` seed 1659387). The checker now reports that problem for
snapshot keys in the snapshots btree with a nonzero inode position. No
rule for another key type, or for a snapshot's offset, is inferred here.

`oracle_check_key_positions.rs` repeats the U64_MAX mutation on default and
block4k; `check_oracle.rs` independently judges inode 1 and U64_MAX against
the reference checker in the guest, with unchanged controls and a check
that the stored snapshot value is unchanged. The unit regression keeps
inode 0 accepted and confines this rule to the observed btree/key-type pair.

### Snapshot-tree inode positions (S3, #254)

The same [run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705)
and pinned fixtures recorded above for #253 contain three snapshot-tree
inode disagreements. The report's default and block4k examples (seed
1659461) move snapshot tree 1 from `0:1:0` to `1:1:0`, keeping its value,
offset and snapshot unchanged. The reference checker 1.39.7 exits 9 and
reports `snapshot_tree_pos_bad` ("bad pos, deleting"); this crate reported
clean. This is black-box output only; no reference source was read.

The checker now reports that problem for a snapshot-tree key in the
snapshot_trees btree whose inode is nonzero, alongside its existing
offset-zero refusal. `oracle_check_key_positions.rs` repeats the reported
inode-1 mutation on default and block4k. `check_oracle.rs` requires the
reference checker to reject inode 1 and U64_MAX on fresh fixtures, after
both checkers accept unchanged controls; it verifies that the stored key
differs only in its inode. The unit regression covers inode 0, 1 and
U64_MAX, preserves the offset-zero refusal, and confines the rule to this
btree/key-type pair. These new regressions run in CI, not locally. No
snapshot-field rule or change to snapshot-tree link checks is inferred.

### Snapshot-tree offsets past U32_MAX (S3, #219)

[Nightly run 38878947701](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38878947701)
(reference checker 1.39.7) moved snapshot tree 1 of `kernel.img` (seed
1659362) to `0:U64_MAX:0`, keeping its value ("subvol 1 root snapshot
4294967295"). The reference exits 9 and reports `snapshot_tree_pos_bad`
("bad pos, deleting"); this crate reported clean. This is black-box output
only; no reference source was read.

A snapshot names its tree in a 32-bit field, and the checker already reads
a tree's id from its offset as 32 bits, so a tree whose offset is past
U32_MAX names no tree a snapshot can hold. The checker refuses a
snapshot_tree at such an offset. Only U64_MAX was observed: the bound is
the one step past what was seen, so `check_oracle.rs` also asks the
reference to refuse offset U32_MAX + 1 as well as U64_MAX, after both
checkers accept the unchanged control and the stored key differs only in
its offset. A reference that accepted U32_MAX + 1 would fail that test
rather than leave the bound assumed. `oracle_check_key_positions.rs`
repeats the observed U64_MAX mutation on `kernel.img`; the unit regression
keeps offsets 1 and U32_MAX accepted and confines the rule to this
btree/key-type pair.

### A backpointer key's snapshot and level (S3, #219)

The differential baseline's `node` class "invalid bkey in btree_node
btree=backpointers ... type backpointer ... : bucket=..." (replayed as
`kernel-53`, first described as a backpointer with a nonzero snapshot) was
pinned down by a black-box probe in the harness guest on 2026-10-27
(reference checker 1.39.7). The probe took the last backpointer of
`default.img` (`0:1444413440:0`, user data, value bytes 0..3 `00 00 04 00`)
and of `kernel.img` (`0:1614807040:0`, a btree node of reconcile_work at
level 1, bytes `12 01 03 00`), changed one field, committed it with the
writer's raw `insert` (a `deleted` key at the old position when the
position moved) and read the copy with `bcachefs-ref fsck -n`. Both
unchanged controls were clean to both checkers.

Refused on read, with the key printed as `bucket=... btree=... level=...
data_type=... suboffset=... len=... gen=... pos=...`, on both fixtures:

| change | the reference's reason | this crate before |
|---|---|---|
| snapshot 1, and U32_MAX | "nonzero snapshot, deleting" (`bkey_snapshot_nonzero`) | clean |
| size 1 | "size != 0, deleting" (`bkey_size_nonzero`) | already `bkey_size_nonzero` |
| level (value byte 1) 5, and 255 | "backpointer level bad: 5 >= 4, deleting" (`backpointer_level_bad`) | clean on the btree node; only the value mismatch on user data |

Levels 3 and 4 were accepted on both fixtures, although the reason line
reads ">= 4": the checker judges a level above 4, which is every value
observed, and `check_oracle.rs` keeps level 4 on a btree node accepted by
both. A value 8 bytes short is refused under another reason, "(value too
small: 24 < 32)" / "bad val size", outside this class. These cases were
accepted by the reference, or refused by a later pass rather than as an
invalid key, and are not judged here: device 1, a bucket past the device,
offset U64_MAX, sector 1, a sector inside bucket 0, a nonzero low 16 bits
of the offset, 8 trailing value bytes, btree id 200, data type 0 or 99,
length 0 or 0xffffff, and value byte 3 at 0xff. This is black-box output
only; no reference source was read.

### An inode key's hash type and fields_start (S3, #219)

The differential baseline's `node` class "check_allocations...invalid bkey
in btree_node btree=inodes ... type inode_v3 ..." had the reference checker
delete an inode key on read, with the reason cut off by the report's
signature. A guest probe on 2026-10-28 (reference checker 1.39.7) took the
inode_v3 key of `/many/file-0200.txt` (112-byte value) and of the root
(88 bytes) in `default.img`, and the root of `kernel.img` (96 bytes),
changed one field at a time, committed it with the writer's raw `insert`
(a `deleted` key at the old position when the position moved) and read the
copy with `bcachefs-ref fsck -n`. Every unchanged control was clean to both
checkers.

The third value word (`InodeV3Raw::flags`) of every fixture inode holds
hash type 3 in bits 20..24 and 3 in bits 32..36. Two rules on it were
refused on read while this checker called the image clean:

- A string hash type of every value from 4 to 15 was "invalid str hash
  type (N >= 4), deleting" on all three inodes, the lister printing
  `hash_type=(unknown str_hash_type N)` (`inode_str_hash_invalid`). Hash
  types 0, 1 and 2 were not refused on the key: the file was clean to both
  at each, and the roots were refused by later passes only.
- Bits 32..36 are read as fields_start at twice their value: n there
  printed "invalid fields_start (got 2n, min 6 max M), deleting", where M
  is the value's length in u64s (14, 11 and 12) (`inode_fields_start_bad`).
  Every value of n from 0 to 15 was tried on each inode; those with 2n
  from 6 to M were accepted, M itself included (n 7 on the file, n 6 on
  `kernel.img`'s root), and all others refused. Bit 31 was not varied, so
  whether it belongs to fields_start is an open question; the checker reads
  bits 32..36 only.

Refused under reasons this checker already reports with other kinds, and
not judged by these rules: offset 0 ("fs inode in blockdev range"),
snapshot 0 ("snapshot == 0"), and a value under 48 bytes ("bad val size
(40 < 48)", "(0 < 48)"), which the inode decoder names. Accepted on the key
by the reference: bi_flags bits 15, 17 and 19, mode bits above 52, a
nonzero version word, and 8 zero bytes after the value; mode type bits
were refused by later passes, not as an invalid key. This is black-box
output only; no reference source was read.

M belongs to the value in hand and not to the file (#495). The times are
varints, so the same file's value was 14 u64s in the fixture of one CI run
(41560732761) and 15 in another's (41560703940), and the reference printed
that M each time. A guest run on 2026-11-03 (reference checker 1.39.7)
encoded the times again, moved the inodes btree's byte counter with the
value, and read each copy with `bcachefs-ref fsck -n`. The lengths in u64s:

| inode | as made | first varint of each time 1 << 60 | all times zero |
|---|---|---|---|
| `/many/file-0200.txt`, `default.img` | 14 | 15 | 11 |
| `/`, `default.img` | 11 | 14 | 10 |
| `/`, `kernel.img` | 12 | 14 | 10 |

At every length the reference and this checker agreed on the out-of-range
values tried: n 2 on the file, the smallest n past M on the file and on
`default.img`'s root, and n 0 and 15 on `kernel.img`'s root, each printed
with the changed key's length as M. fields_start is even, so a value of odd
length has no fields_start equal to it: the file's 15 and 11 took 8 zero
bytes, and fields_start at the new end, 16 and 12, was clean to both. So
was fields_start at the end of the file's 14 and of `kernel.img`'s root at
10, 12 and 14. This is black-box output only; no reference source was read.

### The key types a btree holds (S3, #163)

`tests/check_oracle_key_types.rs` plants a key of every type into a copy
of `default` and reads the reference checker's verdict on each. Its runs
up to 39020187551 planted eight keys to an image, and the reference named
only some of the keys it refused: a dirent planted alone into
reconcile_work_phys is refused with "invalid key type for btree
reconcile_work_phys (dirent)" (`check_oracle_reconcile_dirent.rs`), and
drew no verdict among seven others. The matrix now plants one key to an
image. What those runs show regardless:

- The reference judges a key's type before its value size: an
  inode_generation key with no value is refused for its type in
  reconcile_work_phys and other btrees, and with "bad val size (0 < 8)" in
  inodes.
- A cookie with no value is refused only for its value size, in every
  btree, so its type passes everywhere. A whiteout and an error key are
  refused only for their snapshot ("snapshot == 0", damage) or size
  ("size == 0", extents, reflink, freespace), never for their type.

Before #305, the checker let every btree hold deleted, whiteout, error and
cookie keys, and judged selected btrees beyond them: logged_ops holds
the logged operations and the inode allocation cursor, and accounting the
accounting key. Those three btrees also permit `set` and unnamed
type 40 in the observed single-key cases below. The complete matrix below
resolves the other documented btrees (#305).

Completed merge-queue run
[39037096192](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39037096192),
at group head `1540ad069774d34b5a02be0a400545b6fb4a5fd4` containing PR
#218 head `5b152e5`, judged one planted key per image in logged_ops,
accounting and reconcile_work_phys. Its guest matrix reported zero
reference crashes or hangs, zero unresolved type verdicts and zero failed
plantings. The recorded refusal sets exclude `set` (25) and unnamed type
40 in all three trees, while this checker rejected those two types in
logged_ops and accounting, and type 40 in reconcile_work_phys. The first
two trees' retained `set` controls print no invalid key and complete clean
shutdown. This establishes the type verdict for those cases only; no
meaning or value layout is inferred for type 40, nor any rule for other
unnamed types. The matrix retains its probe one past the documented names.

The same run's exact-dirent case prints a type refusal naming
`btree=reconcile_work_phys`. This checker already found that planted dirent,
but its diagnostic used `btree24`, which the test could not recognize.
Tree 24 is now named using S1's existing documented order, also recorded
in the planting helper. These observations use only the reference tools'
printed output, never their source.

Two runs added one more btree's observed type refusals (#266). Nightly-seed
run 39018152705 (seed 1659445) changed the subvolume_children `set` key at
`1:2:0` of `kernel-rootsnap.img` into a `logged_op_truncate`, and nightly run
38878947701 (seed 1659394) changed it into a `logged_op_finsert`. The
reference deleted each with "invalid key type for btree subvolume_children"
(`bkey_invalid_type_for_btree`, exit 9), where this checker had called the
image clean. The checker now reports exactly those two pairs, with the code
it uses for an xattr found in dirents. Which other types subvolume_children
holds stays open (#305).

The same nightly-seed run changed the backpointer at `0:381681664:0` of
`kernel-rootsnap.img` into an `inode_v3`, keeping its 32-byte value (seed
1659466). The reference deleted it with "invalid key type for btree
backpointers (inode_v3)" (`bkey_invalid_type_for_btree`), where this checker
had called the image clean (#268). The checker now reports that one pair.
Which other types backpointers holds stays open (#305).

Nightly differential run 39756419740, re-run on the top of stack #365 as run
39764355709, changed the backpointer at `0:390070272:0` of
`kernel-rootsnap.img` into a `snapshot`, keeping its value (seed 1659883).
The reference refused it as "invalid bkey in btree_node btree=backpointers
level=0: u64s 9 type snapshot", where this checker had called the image
clean (#378). The checker now reports that pair too, with the code it uses
for #268's inode. The other types backpointers may hold are still #305's.

### Completing the key-type matrix (S3, #305)

The test-only head `44d0d129610aa27b7fe99ea0f22576cf6de8bc47` in
[run 39914688019](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39914688019)
reported 26 btrees disagreeing, four unresolved types, no failed plantings
and five reference crashes or hangs. Only the count of crashes is retained.
Its fixture artifact supplies the images used for the local guest runs below.

On 2026-10-26, black-box probes of the reference checker in the harness guest
established controls for the unresolved types. A reference-written dirent
and snapshot key pass unchanged at their original positions: appending the
same value had instead produced a self-reference or an out-of-range snapshot
position. Bucket-generation probes use an existing reference-written group.

For a stripe control, the reference printer reads the sector count from
bytes 0..2 and the pointer count from byte 3. A 24-byte value with bytes 0
and 3 set to one, a reference-written extent pointer in bytes 8..16, and
zero remaining bytes draws no invalid-key finding. The all-zero header
instead reports zero sectors; a pointer count of zero reports no pointers.
A damage control is a 16-byte value with byte 0 set to one and all other
bytes zero. An all-zero value reports an invalid entry with id zero.
These are observed test controls, not implementations of either value format.
The control probes completed with zero reference crashes or hangs.

The local guest matrix, with these controls and the checker unchanged,
then judged all 1,160 pairs: 26 btrees disagreed, zero types were unresolved,
zero plantings failed, and the reference crashed or hung on zero images
(`tmp/logs/key-types-red.log`). Every btree permitted whiteout, error,
cookie, set and unnamed type 40. Deleted keys are not retained by merging
and keep their earlier allowance. Beyond those common types, the accepted
sets were:

| Btree | Additional key types |
|---|---|
| extents | extent, reservation, reflink_p, inline_data, extent_whiteout |
| inodes | inode, inode_generation, inode_v2, inode_v3 |
| dirents | hash_whiteout, dirent |
| xattrs | hash_whiteout, xattr |
| alloc | alloc, alloc_v2, alloc_v3, alloc_v4 |
| quotas | quota |
| stripes | stripe |
| reflink | reflink_v, indirect_inline_data |
| subvolumes | subvolume |
| snapshots | snapshot |
| backpointers, reconcile_scan, stripe_backpointers | backpointer |
| bucket_gens | bucket_gens |
| snapshot_trees | snapshot_tree |
| logged_ops | logged_op_truncate, logged_op_finsert, inode_alloc_cursor, logged_op_stripe_update, logged_op_inode_opt_propagate |
| accounting | accounting |
| damage | damage |

All other documented btrees permitted only the common types. No other
unnamed type was judged. These observations use reference output and
reference-written image bytes only; no reference implementation source was read.

The same matrix, unchanged after its red run, then passed all 19 tests
with the checker table filled from those verdicts (`tmp/logs/key-types-green.log`).
Its first check after filling the table also exposed numeric diagnostic
fallbacks for ids 25..28. Their reference-printed names, matching S1's
documented order, are reconcile_hipri_phys, bucket_to_stripe,
stripe_backpointers and damage; the journal name table now includes them.

### Inode key inode positions (S3, #255)

The same [run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705)
and pinned fixtures recorded above for #253 contain five inode-position
disagreements. The report's default and block4k examples (seed 1659490)
move an inode_v3 key to `U64_MAX:2147483849:U32_MAX` in the inodes btree,
keeping its value, offset and snapshot unchanged. The reference checker
1.39.7 exits 9 and reports `inode_pos_inode_nonzero` ("nonzero k.p.inode,
deleting"); this crate reported clean. Only black-box output was read.

The checker now reports that problem for an inode_v3 key in the inodes
btree whose position's inode field is nonzero. The inode number remains in
the offset field. The unit regression uses the reported offset and
snapshot, accepts inode 0, rejects inode 1 and U64_MAX, and confines the
rule to this btree/key-type pair. `oracle_check_key_positions.rs` repeats
the inode-only U64_MAX mutation on default and block4k; it selects a
regular file by path because newly generated fixtures can renumber inodes.
`check_oracle.rs` requires the independent reference checker to reject
inode 1 and U64_MAX after both checkers accept unchanged controls, and
verifies that all other stored key fields remain unchanged. These new
regressions run in CI, not locally. No position rule for other inode key
versions or other btrees is inferred, and no GPL source was read.

### Xattr key sizes (S3, #258)

Nightly [run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705),
using the digest-pinned fixtures recorded above for #253, changed only the
size of an xattr key in `aged.img` at seed 1659486. The key is in btree 3
at `2147487679:2679498547732338290:U32_MAX`, with attribute `user.attr29`;
its size becomes 1. The reference checker 1.39.7 exits 9, prints
"size != 0, deleting" and counts `bkey_size_nonzero`; this crate reported
clean. This is black-box output, without reading reference source.

The checker now includes the observed xattrs-btree/xattr-key pair in its
existing zero-size rule. No size rule for other key types or btrees is
inferred. The test-only commit precedes the fix: the unit regression uses
the reported position, accepts size 0, rejects 1 and U32_MAX and checks
the rule's scope. The fixture and live independent-reference regressions
select `user.attr29` by name so regenerated inode numbers and hashes can
change. The latter requires clean controls, rejects sizes 1 and U32_MAX
and verifies that every other stored key field stays unchanged.

The differential workflow's digest-pinned job replays the exact seed,
checks the retained size-only mutation and requires `bkey_size_nonzero`.
Only #258's exact differential allowance is removed. The regressions and
the full 80-case-per-fixture replay from first seed 1659440 run in CI, not
locally; post-fix reference agreement remains for CI. No GPL source was read.

### Backpointer values against their extents (S3, S4, S8, #256)

The same nightly [run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705)
and fixtures recorded for #253 report two value-only disagreements:
`block4k` seed 1659443 at backpointer `0:1116733440:0`, and `aged` seed
1659460 at `0:3114205184:0`. The reference checker 1.39.7 exits 9 with
"backpointer doesn't match extent it points to" and
`backpointer_to_missing_ptr`; this crate reported clean. Report artifact
12096026183 has digest
`sha256:ad43d71ebff7928f2e92b16634da0880523ba8f865af3b30dfed32818b1b2670`.

The mutations replace the value's second little-endian word by 1 and 0,
respectively. That word carries the length and target snapshot: the
block4k value changes from length 8 and snapshot U32_MAX to length 1 and
snapshot 0; aged changes from length 22 and snapshot U32_MAX to zeros.
The referenced extents remain `2147483766:8:U32_MAX` and
`2147487978:22:U32_MAX`. This is black-box checker output and the already
observed value layout above, without reference-source access.

The checker now compares the documented btree, level, data type, physical
length and target position at each already-supported data backpointer
location. Whole compressed regions use their compressed length;
uncompressed pieces use their live length. The existing unclean-filesystem,
unwritten-extent and compressed-piece exclusions remain. Bytes 3 through 7
are not interpreted. #230's absent-backpointer disagreement and exact
baseline entry remain unchanged.

The target snapshot changed alone is not damage to the reference: in
[run 39094186901](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39094186901)
(#348) the `default` image passed the word-one and length mutations, and
the reference checker 1.39.7 judged the snapshot-only mutation (U32_MAX to
0) clean, with no finding. The comparison therefore covers the target
inode and offset, not its snapshot; the fixture and reference regression
requires both checkers to call that case clean. This is black-box checker
output only.

The test-only commit precedes the fix. Unit tests cover those fields,
short values and the existing lookup boundaries; fixture and independent
reference regressions change the length and snapshot together and alone,
with clean controls and unchanged extents. The digest-pinned CI job replays
both exact seeds. Tests run in CI, not locally; no GPL source was read.

### A backpointer's generation and its bucket's total (S3, S4, #562)

`kernel-written.img` of the fixtures of CI run 41424418346 (artifact
13132766753, image sha256
`656016ded97fb6aee5cc5d102be063acadf98d43c56db4e9db1c1d3b1f8ad6a8`) has 16
extents whose pointers are at generation 1 and whose backpointers are at
generation 0. The reference checker 1.39.7 exits 0 on it, printing
`scanning for missing backpointers in 0/2048 buckets, 2 buckets with no
backpointers`; this crate reported `backpointer_to_missing_ptr`, from the
comparison #427 added.

**Where the shape came from.** Those two files are this crate's writes, not the
module's: `scripts/kernel-oracle.sh` has `rust-fs-bcachefs` write them into the
image the module mounted (#141), and before c7822d2 (#479) the writer gave every
data backpointer generation 0. So the fixture build decides the shape, by commit
and not by chance. Of 20 builds sampled from the unexpired `fixtures` artifacts
(2026-10-29 to 2026-11-04), the 5 from before c7822d2, runs 40790826273 to
41409832403, have it, as does 41424418346; the 15 from run 41444787753, which is
c7822d2, on do not, and hold generation 1 on both sides. Every one has pointers
at generation 1. The reference's own writes never showed the shape:
`kernel-reuse.img` has 512 extents at generation 7 on both sides.

**The matrix.** Measured on 2026-11-04 in the harness guest (reference checker
1.39.7, `fsck -n`), on copies of `gzip`, `zstd`, `lz4`, `default`, `block4k`,
`kernel`, `kernel-reuse` and `kernel-written` of that fixture build, one change
committed through the writer's raw `insert` at a time. P is the pointer's
generation, and the keys named are those of one bucket.

| change | exit | the reference prints | this crate before |
|---|---|---|---|
| every key at P | 0 | nothing | clean |
| one key at another generation, the rest at P (P 0: 1, 2, 127, 128, 254, 255) | 9 | `1/2048 buckets, 0 buckets with no backpointers`, `backpointer doesn't match extent it points to` | reported |
| one key at P, the rest at another | 9 | `1/2048`, and the "found" key is a neighbour at the other generation | reported |
| every key at another generation, or two others mixed; P 0 and P 1 | 0 | `0/2048 buckets, 1 buckets with no backpointers` | reported |
| the only key of a bucket at another generation; P 0 and P 7, each of 0, 1, 2, P-1, P+1, P+2, 127, 128, 254, 255 | 0 | `0/2048 buckets, 1 buckets with no backpointers` | reported |
| one key's length changed, the rest unchanged | 9 | `1/2048`, `backpointer doesn't match` | reported |
| the only key's length changed, at P | 9 | `1/2048` | reported |
| the only key's length changed to 0, at P | 0 | `0/2048 buckets, 1 buckets with no backpointers` | reported |
| the only key's length changed, at another generation | 0 | `0/2048 buckets, 1 buckets with no backpointers` | reported |
| one key at another generation, and a neighbour at P carrying its length | 0 | nothing | reported |
| one key's length up by 1 and a neighbour's down by 1, at P | 0 | nothing | reported |
| one key's target inode, target offset, btree id, level or data type changed, at P | 0 | nothing | reported |
| one key's target snapshot changed, at P (#348) | 0 | nothing | clean |
| one key deleted | 9 | `1/2048`, `missing backpointer` | `missing_backpointer` |
| every key of a bucket deleted | 0 | `0/2048 buckets, 1 buckets with no backpointers` | `missing_backpointer` |

**The rule these fit.** Let T be the sectors of a bucket's backpointers at the
bucket's generation, and S its alloc key's `dirty_sectors` (`kernel-written`
bucket 82: the lister prints gen 1 and 23, its keys' lengths total 23). Where
T == S the reference compares nothing further. Where T == 0 it counts the bucket
under "buckets with no backpointers" and passes it. Otherwise it scans the bucket
and compares each extent's backpointer with what it wants, generation included.
This is an inference from black-box output: every row above fits it, and no
reference source was read.

**What the checker does.** The generation is compared only where T != 0, and a
bucket size is known. The T == S case needs a second change to reach: a neighbour's
length has to move too, and this checker reports that length itself, so the verdict
is the same with or without that half of the rule. #427's case stays reported: both
checkers still reject it (`both_checkers_reject_a_backpointer_value_that_disagrees_with_its_extent`).
The other fields are compared as before, which leaves the rows where the reference
exits 0 and this crate reports something: see #574.

The replay #562 reported, seeds 1660720 on at 80 cases a fixture over those
fixtures, judged in the guest with `fsck -n` and this fix, had all 8 controls clean
to both and none of its six `ours-only` classes of `check:backpointer_to_missing_ptr`.
What it did find outside the baseline is tracked already, in #449, #569, #570 and
#571.

`tests/data/kernel-written-41424418346.bin` is that image, packed: a raw deflate
stream (sha256
`a078dce2d02776e6acfe7a0705bf6c91b250278b538ffca5b33aee8642b39a26`) of the number
of non-zero 4096-byte blocks, each block's number, as little-endian u32s, and then
those 92 blocks. `src/check/backpointer_generation_tests.rs` reads it in the unit
tier, and `both_checkers_judge_a_backpointer_generation_beside_its_bucket` holds
the reference to the rule in the guest.

### A pinned extent checksum and the reference's data read (S3, S8, #219)

[Run 38783376400](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38783376400)
records two different observations from the reference tools 1.39.7. Its
checker accepts both the unchanged image and the changed image with status
0. Through its FUSE mount, inode 2147483904 in the unchanged image reads
successfully with SHA-256
`fd7023d87ea3679ca779d9e8d671ac04a58df4c91ce26b2774cd06623f1f6a9d`;
the same inode in the changed image returns `Input/output error`.

This observation is bound to fixtures artifact 11977252185 from run
38741040375, digest
`sha256:9f112ded30a1894c5d83948fb2c525ff075afaff74acc3e82b63deb98493007e`.
The changed image has SHA-256
`3b58375372070ca854c7600c54cca29d64a51921d68facea8eabaf4285e433eb`.
The reference's extent listing names key `2147483904:1:U32_MAX`, with
stored CRC32C `0x11ba7`; the unchanged image lists `0xa2f1ba7`, matching
the independently computed checksum. Artifact 11996897949 retains the
listing and read observations.

`scripts/pinned-default74-reference.sh` requires that exact fixture,
physical image, extent, inode and checksum binding, the recorded control
bytes, and the changed image's EIO. Its CI controls reject successful
reads, timeouts, permission failures, missing observations and mismatched
identity. The differential class remains open under #219; this evidence
establishes the distinction between the reference checker's acceptance
and its data reader's integrity refusal for this one pinned case.

### A primary-only bucket-size change (S3, S4, #247)

Nightly differential run
[38878947701](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/38878947701)
reported `aged.img` seed 1659384 as a crate-only
`missing_fragmentation_lru_entry`; the reference checker 1.39.7 accepted
the control and the changed image with exit 0. Its inputs were fixtures
artifact 11977252185 from run 38741040375, archive SHA-256
`9f112ded30a1894c5d83948fb2c525ff075afaff74acc3e82b63deb98493007e`,
tarball SHA-256
`27b15c9dffa3240b2ec3f3f3a84221c255c210b157f5888d2285f4e358025869`.

Replaying the mutation's RNG over the recorded 8272-byte superblock
identifies one flipped bit before re-stamping: byte 915, bit 5. The
fixture's bytes put that byte in member 0's `bucket_size` in `members_v2`:
the field starts at superblock byte 872, its member at 888, and the
little-endian bucket size at 914 changes from 256 to 8448 sectors.
Only the primary at sector 8 changes; its sequence stays 133, equal to
the copies at sectors 2056 and 522240. These are observations of the
image and the reference's output, not implementation-source facts.

`oracle_superblock_copies.rs` retains the primary-only regression by
locating the member field, so it also runs over rebuilt fixtures.
`check_oracle.rs` asks the reference checker about the control, each
changed copy at the same sequence, a newer primary, and all copies
changed together, before comparing this crate's verdicts.

## CLI device windows (#295)

`--offset` changes the device window, without adding any interpretation of
the on-disk format. `tests/cli/test-offset.sh` embeds the reference-made
default fixture at byte 1048576, compares read-only verb output byte for byte
with the offset-zero image, and checks every regular file against the guest's
recorded SHA-256 manifest (S3). The verb table requires every implemented
command, including later additions, to reject a past-end device offset;
unimplemented commands retain their refusal before opening any target.

`tests/cli/test-write.sh` repeats every write verb in place and through the
journal on an embedded reference-made image. Prefix and suffix sentinels
must survive. `cli_offset_writes_are_read_by_the_reference` in
`tests/write_oracle.rs` extracts the exact written partition bytes for the
guest's reference checker, lister and read-only mount to judge (S3, S8).
This is black-box CLI use only; no reference source is read or compared.

### Optional fields are validated after superblock selection (S3, S4, #261)

[Nightly run 39018152705](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/39018152705)
reported four crate-only `superblock_copy` disagreements. Its examples,
`aged-unclean` and `kernel` seed 1659440, change the primary superblock's
field-16 length at byte 7288 from 3 words to 0 and re-stamp its checksum.
The parser's diagnostic offset 6536 is relative to the optional-field area,
which starts at byte 752. Both reference verdicts are clean, exit 0.
The fixtures and their digests are the pinned artifact recorded for #253.

Fresh black-box observations on 2026-10-17 use that exact aged-unclean
fixture and the harness guest's installed reference build `1.39.7 fuse`.
[The retained observation](../tests/data/superblock-copy-261-reference.txt)
records the invocation, image hashes, mutations, statuses and exact diagnostic
text. The unchanged control, a primary-only zero-length field, and a
middle-copy-only zero-length field are accepted with exit 0 and no superblock
diagnostic. The same change to the last equal-sequence copy, a primary whose
sequence is incremented, or every copy is refused with exit 1 and
`invalid_sb_field_size`: "Invalid superblock: optional field with size 0
(type 16)". Thus optional-field validation applies to the sequence-winning
copy; an invalid selected field is not grounds for falling back to an older
copy. Existing last-copy sequence tie-breaking is corroborated here.

Two physical-damage controls also exit 0 but explicitly report "primary
superblock unreadable": one for a bad checksum, one for zeroed magic. The
checker retains those diagnostics. It verifies each candidate's header and
checksum before selection and parses optional fields only in the winner;
the standalone single-copy parser still rejects a zero-length field.

The test-only commit precedes the implementation. The pinned CI regression
replays both reported examples; ordinary fixture and live-reference cases
cover selected and unselected copies, a newer primary, all copies, and an
unrestamped mutation. Differential pull requests replay the same pinned
fixtures, 80 mutations per fixture and first seed 1659440. Only #261's exact
baseline allowance is removed. Suites run in CI, not locally. No reference
source was read; the observations above came only from its executable output.

## Oversized stale journal entries (#262, 2026-10-17)

Source: black-box execution of the harness guest's installed reference
checker, build marker `1.39.7 fuse`, on the reference-made aged-unclean
image from CI run 38741040375, artifact 11977252185. Artifact digest:
`sha256:9f112ded30a1894c5d83948fb2c525ff075afaff74acc3e82b63deb98493007e`;
tarball SHA-256:
`27b15c9dffa3240b2ec3f3f3a84221c255c210b157f5888d2285f4e358025869`.
[Retained observations](../tests/data/journal-length-262-reference.txt)
record the command, mutations, statuses and exact verdict lines. No reference
source was read.

The exact seed 1659479 changes jset-relative bytes [34,48) to ff at image
byte 2490368 (sector 4864, sequence 206). The baseline checker reports clean;
the reference exits 9, names `jset_past_bucket_end`, and prints
`journal entry too big (34359738416 bytes), fixing`. Its version label is
`(unknown version) (65473.39)`. The emitter calls this mutation re-stamped,
but its restamper actually leaves the checksum unchanged because the claimed
length exceeds its input buffer.

Isolation controls distinguish the cause from that version label. Changing
only the word at [40,44) to `u32::MAX`, without changing its checksum, gives
the same size diagnostic and exit 9 with the original version. Changing
only [34,36) to ff, with a recomputed CRC32C, is accepted with exit 0.
Changing [34,40) while preserving the size is also accepted. Thus this
evidence does not establish an unknown-version rejection rule. The printed
size equals 56 + 8 * the little-endian word at offset 40, corroborating the
existing header and length interpretation. The unchanged image and a control
with zeroed magic and an oversized length also exit 0.

The reference replays sequences 304 through 306 in all these cases, so the
size violation at sequence 206 is diagnosed even outside the replay window,
and before a checksum can be verified. The reader now reports an oversized
matching journal header immediately instead of treating it as absent. This
does not change the existing treatment of sub-entry damage outside replay,
wrong magic, or torn checksums. Tests cover the exact pinned mutation and
size/version isolation on freshly generated reference fixtures; the native
case requires the exact reference statuses and size diagnostic. Floors rise
by one unit, one oracle and one native case. Suites remain CI-only under the
issue-agent brief; local validation builds the test targets and reproduces
the differential verdict directly. Only #262's exact allowance is removed.

## The version of a journal entry (#921)

Black-box runs of `fsck -n` on 2026-12-22, in containers and not the harness
guest, on `aged-unclean.img` of the kept fixtures `fixtures-b1aa304871e3314a`.
One entry's version word, bytes [32,36), was replaced and its CRC32C
recomputed. Only the printed output, the exit status and the bytes on disk
were consulted.

Reference `1.40.2+git20261222164309.e4dc76a128a0`, the newest that day,
exited 1 on 0.0, 0.9, 0.10, 0.13, 2.0, 2.39, 63.1023 and on the words
0x10400, 0x10427, 0x80000427 and 0xffff0427. It printed "unknown journal entry
version X.Y" and ended the refusal with `Error:
EINVAL_journal_validate_version_incompatible at journal/validate.rs:<line>`,
so the test strips exactly that `EINVAL_<name> at <path>.rs:<line>` location
only on a finished exit 1 before judging fault markers (#921). It exited 0 on
0.14, 0.1023, 1.0, 1.38 to 1.41, 1.63 and 1.1023. So it takes 0.14 to the
last minor of major 1 and judges all 32 bits; a minor newer than it knows is
no finding. 0.14 is also the oldest minimum version it takes on a started
filesystem ("Superblock damage on a started filesystem").

On the four cases of `the_reference_reports_an_oversized_stale_journal_entry`,
the same newest reference exited 0 on the unchanged control and 1 on each
damaged one, the oversized entry included where 1.39.7 exited 9. An oversized
entry of a known version printed `journal entry too big (34359738416 bytes),
fixing` and `jset_past_bucket_end  1`; the unknown-version control exited 1
with the refusal above.

Reference 1.39.7 refused 0.0 and 2.0 the same way, and accepted 0.9, 0.10,
1.39, 1.40 and 0xffff0427. The last is why the section above found no
unknown-version rule: the low half of that word is 1.39, which fits 1.39.7
judging the low 16 bits only.

The newest reference refused 2.0 in stale entries (sequences 108, 109, 206)
and in the replay window (298, 299), and with a checksum that did not hold. On
`aged.img`, shut down cleanly, it exited 0 with 2.0 in sequences 108, 206 and
the newest: it does not judge the journal there, and neither does the checker.

An entry both oversized and of an incompatible version is reported by the
reference for its version only. The checker names its length. Both call the
image damaged.

## Journal survey recovery after an oversized entry (#868)

The recorded `aged-unclean.journal-headers.txt` from the reference lister
(S8) places entries 116 and 117 in the same bucket, seven filesystem
blocks apart. After changing only entry 116's length to overrun the bucket,
the regression requires the survey to report it as corrupt and recover
entry 117 with the header values recorded by the lister on the intact image.

## Snapshot pad, subvolume state and dirent type bytes (#465, #469, #473)

Black-box guest probes on 2026-11-02 used reference checker 1.39.7 and copies
of the reference-made fixtures from CI run 41476138017 (fixtures artifact
13159750269, digest
`sha256:7c2e8149a7a07eba961c7dd66a48e849ed1e1f0e436702ddbbd16f327f100ebc`).
The writer's raw insert committed each changed key to a separate sparse copy,
and only the printed verdict and exit status of `bcachefs-ref fsck -n` were
consulted, over 5,023 cases in run 41530193548 and 120 in run 41532644287. The
reference crashed, hung or faulted on none. No reference source was read.

**Snapshot pad (#465).** Every bit of every byte of a snapshot's 64-byte value
was flipped on `default.img` and on `kernel-rootsnap.img`. Each of the 32 bits
of bytes 60..64 gave "reserved pad field nonzero, deleting", in an `invalid
bkey` line naming the key, and nothing else did. Bytes 40..56 were not judged
at all. A value cut to 32, 40, 48 or 56 bytes was not refused for its pad, and
neither were 8 or 16 trailing bytes of ones. A nonzero byte 63 in a lengthened
value was still refused, so the field is fixed at bytes 60..64, not at the
value's end. Every snapshot of `kernel.img` and of `kernel-rootsnap.img` gave
the same results.

**Subvolume state (#469).** Every bit of every byte of a subvolume's 48-byte
value was flipped on `default.img`, `aged.img` and `kernel.img`. The state is
the little-endian word at bytes 40..44: `7e 44 d5 4a` in every fixture. The
reference calls it "subvolume state unset, recovering from legacy flags", and
counts `subvol_state_bad`, for exactly two things:

| Value | Reference verdict |
|---|---|
| Word zero, any value length of 48 bytes or more | unset, `subvol_state_bad` |
| Value of 16, 24, 32 or 40 bytes, ending before the word | unset, `subvol_state_bad` |
| Value of 0 or 8 bytes | refused: `bad val size (N < 16)` |
| Word one to six bits from the fixtures' word | "is a 1-bit flip of live" or "is N bits from live", corrected |
| Word 1 to 8, or all ones | "has invalid state", with its nearest codeword |

A word with any bit set is therefore not unset, whatever the other verdict is:
those verdicts are not judged by this rule. The next section measures them, and
what an older format version does with an unset word.

**Dirent type (#473).** All 256 values of a dirent's type byte were written to a
regular file on `default.img`, `lz4.img` and `kernel.img`, a directory on
`default.img`, a symlink on `aged.img`, both a file and a directory on
`casefold.img`, and a subvolume entry on `kernel.img` and
`kernel-rootsnap.img`. The byte is three fields:

- Bits 0..5 are the type. "incorrect d_type: got lnk, should be reg" for 0x0a,
  0x2a, 0x4a and 0x6a alike names it, and the same holds for every other type.
  A value of 16 makes the entry a subvolume entry.
- Bits 5 and 6 are not read. A file at 0x08, 0x28, 0x48 and 0x68 is clean (exit
  0), which is the case the differential run found. So is a directory at 0x04,
  0x24, 0x44 and 0x64, a symlink at 0x0a, 0x2a, 0x4a and 0x6a, and a subvolume
  entry at 0x10, 0x30, 0x50 and 0x70. A regular file at 0x30 is not clean, for
  the reference takes it as a subvolume entry.
- Bit 7 is the casefolded layout (see "Per-structure notes"). On a set that is
  not casefolded, setting it was `invalid bkey`; on `casefold.img`, clearing it
  was too. With it in place, 0x88, 0xa8, 0xc8 and 0xe8 are all a clean file.

The decoder therefore reads the type as the byte's low five bits.

Both the snapshot's state word at bytes 56..60 (`a2 47 7c 75` in every fixture)
and the subvolume's pad word at bytes 44..48 were also seen to be judged during
these probes. The next section measures them, and no differential baseline line
covers them.

## State and pad words of snapshots and subvolumes (#487)

Black-box guest probes on 2026-11-03 used reference checker 1.39.7 and copies
of the reference-made fixtures from CI run 41476138017 (fixtures artifact
13159750269, the digest above). The writer's raw insert committed each changed
key to a sparse copy, and only the printed verdict and exit status of
`bcachefs-ref fsck -n`, and of the reference formatter and key editor, were
consulted, over 841 cases in run 41608314979 and 703 in run 41613109770. No
reference source was read.

**The states.** The reference key editor's refusal of a state name lists the
names it accepts, and storing each shows its word. The subvolume's were checked
another way: walking the checker's printed distance from the nearest codeword
down one bit at a time reached `unlinked` from `0x3`, all ones and `0x0f0f0f0f`,
and `live` from `0x80000000`.

| Key | State | Word |
|---|---|---|
| Subvolume | live | `0x4ad5447e` |
| Subvolume | unlinked | `0x2d358e8f` |
| Subvolume | deleted | `0x3c6b2d4c` |
| Snapshot | live | `0x757c47a2` |
| Snapshot | will_delete | `0x3316a8d2` |
| Snapshot | no_keys | `0x372b5a01` |
| Snapshot | deleted | `0x7cd4a225` |

**The word.** A word is judged by its Hamming distance from the nearest state,
with three samples at each distance from 1 to 10 and one at each of 12, 14, 16,
18, 20 and 24, from every state of both keys. It is the little-endian word at
value bytes 56..60 of a snapshot and 40..44 of a subvolume:

| Distance | Snapshot | Subvolume |
|---|---|---|
| 0 | a state, see below | a state, see below |
| 1 or 2 | "is a N-bit flip of *state*", `snapshot_state_bitflip` | the same, `subvol_state_bitflip` |
| 3 to 6 | "is N bits from *state*", `snapshot_state_bad` | the same, `subvol_state_bad` |
| 7 or more | "is garbage, but the node is referenced - marking live", `snapshot_state_bad` | "has invalid state ... (nearest codeword *state* is N bits away)", `fsck_repair_unimplemented` and exit 1; no counter names it, and the checker calls it `subvol_state_invalid` |

Thirty random words gave the last row on each key. A zero word, or a value that
ends before the word, is "state unset, recovering from legacy flags" and
`snapshot_state_bad` for a snapshot of 24 bytes or more, as the section above
has it for a subvolume of 16 or more. Below those lengths the value is refused
for its size (#506). A zero word, a word at one and at seven bits from live, the
word 1 and all ones gave these verdicts on every snapshot and subvolume of
`default.img`, `aged.img`, `kernel.img` and `kernel-rootsnap.img`.

**The other states.** A word that is exactly a state is no finding of the word
alone. On a live, used key the reference finds the rest of the filesystem at
odds with it:

- A snapshot at `will_delete` whose `subvol` is a live subvolume: "snapshot
  marked will_delete but its subvolume is live",
  `snapshot_deleted_but_subvol_live`.
- A snapshot at `will_delete` with two live children: "snapshot marked
  will_delete but has two live children",
  `snapshot_deleted_has_live_children`.
- A snapshot at `no_keys` or `deleted` with keys accounted to it:
  "has data accounted" or "child pointer N is deleted but has N keys",
  `snapshot_deleted_but_has_data`. The checker reads this from the snapshot's
  per-snapshot counters, on clean images.
- A subvolume at `unlinked` or `deleted`: the contextual observations below
  settle #507, including a consistent deleted-subvolume control.

Every snapshot of every fixture is one of the first three, so these are all the
snapshot rules a probe of the fixtures can show. Such a state with nothing at
odds with it is not observed, and not judged. The consistent non-live control
below concerns a subvolume, not a snapshot.

**The pad.** Every bit of a subvolume's bytes 44..48 is "reserved pad field
nonzero, deleting", in an `invalid bkey` line naming the key, and exit 13. A
value lengthened by 8 or 16 bytes is refused for the same word, so the field is
fixed there, and trailing bytes of ones are not read. The checker calls it
`subvol_pad_nonzero`.

**Older format versions.** Formatting at `--version=1.N` writes no key until
the first start. A first start with `version_upgrade=none` kept the version at
1.33, 1.35, 1.36, 1.37 and 1.38, and went to 1.39 from 1.0, 1.5, 1.15, 1.20,
1.25, 1.26 and 1.30. In every case the subvolume and the snapshot hold their
state words at the same bytes. These tools therefore make no older subvolume
without the word, and whether an older tool's image is treated alike stays
unobserved: there is no older tool here.

What the word means at an older version was measured by lowering the version
words of every superblock copy of a `default.img` copy (bytes 0x10, 0x12, 0xb8,
0xbc and 0xbe, restamped). At 1.0, 1.5, 1.10, 1.15, 1.20, 1.25, 1.26, 1.27, 1.30,
1.33, 1.35, 1.36, 1.37 and 1.38 the output for a zero word and a value ending
before the word (subvolume at 40 and 16 bytes, snapshot at 56) is the same as the
unchanged copy's at that version. So it is for a snapshot word near no state.
The reference prints "Doing compatible version upgrade" and has no finding for
them: an older subvolume is not held to the unset rule. At 1.39 it reports each.
At 1.0, 1.20, 1.33, 1.35, 1.36 and 1.38 the same holds for a word three or six
bits from a state, on either key. There too, a word one or two bits from a state,
a subvolume's word more than six bits from one and the pad word are judged as at
1.39. The checker follows that line, and judges a state against the rest of the
filesystem only from 1.39, the one version it was measured at.

## No comparison against the reference source

Decided 2026-10-17 (#160). This record is evidence about the *process*: the
sources used and what each told us. The other half of a clean-room defence is
evidence about the *outcome*, that no expression of the GPL implementation
ended up here, and the obvious way to produce it is to compare this crate
against the reference source. **The project does not do that, in any form**:
no similarity scan, no CI job and no tool in this repository reads the
reference source beside this crate's code.

The reason is that a comparison needs the reference source as an input.
Built into the project, it becomes a standing channel from that source to the
people writing this crate: a report that a passage resembles the reference
tells its reader something about the reference, and a rewrite made to clear
the report is shaped by it. That is the contamination this record exists to
rule out. Shipping the tool would also invite the reading that the project
consults GPL code as a matter of routine, which is the opposite of what it
is meant to show. The DKMS oracle (S10) is different in kind: its container
builds the reference module and runs it, and nothing in it reads the source
or reports on its text.

If outcome evidence is ever needed, it comes from outside the project: an
independent audit commissioned by the owner, in which the auditor (a person
or a third-party agent) is given both this crate and the reference source,
and everything it worked with is discarded afterwards. The audit's report is
its only artifact. The report names this crate's side only and quotes
nothing from the reference, and nothing from the audit becomes part of this
repository's tooling.

## Allocation value-size fields (#452)

A black-box guest probe on 2026-11-02 used reference checker 1.39.7 and
copies of the reference-made fixtures from CI run 41476138017 (fixtures
artifact 13159750269, digest
`sha256:7c2e8149a7a07eba961c7dd66a48e849ed1e1f0e436702ddbbd16f327f100ebc`).
The first user-data alloc_v4 key in `default.img` was at `0:93:0`, with a
64-byte value and value word 1 starting with `23 00 00 00`. The writer's
raw insert committed each changed key to a separate sparse copy; only
the printed verdict of `bcachefs-ref fsck -n` was consulted. No reference
source was read.

Flipping bits 2, 3, 4, 6 and 7 of value word 1 independently made the
reference refuse the key as `alloc_v4_val_size_bad`: its reason needed
9, 10, 12, 24 and 40 value words, respectively, rather than the stored 8.
Flipping bits 8 through 13 independently needed 12, 16, 24, 40, 72 and
136 words. Bits 0, 1 and 14 through 31 did not cause a value-size refusal.
The observations identify a six-bit start at bits 2..8 and a six-bit
backpointer count at bits 8..14; each backpointer occupies four words.
A zero start means six words, not zero. Other starts, including 3 and 4,
were judged as their literal word offsets, not clamped to six.

Boundary probes, retained on both `default.img` and `lz4.img` in
`tests/common/alloc_v4.rs`, gave these results:

| Start | Backpointers | Stored bytes | Reference value-size verdict |
|---|---|---|---|
| 0 or 6 | 0 | 48 | accepted |
| 7 | 0 | 48 / 56 | refused: 7 > 6 words / accepted |
| 8 | 0 | 56 / 64 / 72 | refused: 8 > 7 words / accepted / accepted |
| 9 | 0 | 64 / 72 | refused: 9 > 8 words / accepted |
| 8 | 1 | 88 / 96 / 104 | refused: 12 > 11 words / accepted / accepted |
| 0 | 1 / 2 | 48 / 64 | refused: 10 > 6 words / 14 > 8 words |
| 6 | 1 | 72 / 80 | refused: 10 > 9 words / accepted |
| 3 | 1 | 48 / 64 | refused: 7 > 6 words / accepted |
| 4 | 1 | 64 | accepted |
| 5 | 1 | 64 | refused: 9 > 8 words |
| 63 | 0 | 64 | refused: 63 > 8 words |
| 8 / 63 | 63 | 64 | refused: 260 > 8 words / 315 > 8 words |

Truncating the unmodified value to 8, 16, 24, 32 or 40 bytes was refused
as `bad val size (N < 48)` before the allocation-specific size check.
At 48 and 56 bytes, the original start of 8 was instead refused as
`alloc_v4_val_size_bad`. Extra trailing words were accepted: this is a
lower bound, not an exact-length rule. The checker therefore requires
at least 48 bytes and enough words for the decoded start (six when zero)
plus four times the decoded count. The live guest regression independently
requires the reference to name the planted key and its exact size reason,
and compares this checker's finding on the same image.

The differential signatures are broader than this size rule. Run
41474397552, over fixtures of run 41444787753, also reported an alloc_v4
key refusal with the counter `alloc_key_io_time_bad`, both after an
allocation-pass prefix and without one. A value-size check cannot report
those clock-field refusals. Both measured signatures therefore remain in
the baseline; their disappearance is still unfinished work for #452.

## Inline backpointers in an alloc key (#920)

Black-box runs of `fsck -n` on 2026-12-22, in containers and not the harness
guest, over the kept fixtures `fixtures-b1aa304871e3314a`. The images are the
plants of `tests/common/alloc_v4.rs` on `default` and `lz4`. Only the printed
output and the exit status were consulted.

For the five cases whose nonzero backpointer count fits the value (starts
8, 8, 6, 3 and 4), reference 1.39.7 exited 0. References 1.40.1, 1.40.2 and
the five snapshots after 1.40.2 published that day, the newest being
`1.40.2+git20261222164309.e4dc76a128a0`, exited 1 and counted
`alloc_v4_inline_backpointers  1`, printing "backpointers inline, from before
they moved to the backpointers btree, deleting". The controls with a zero
count exited 0 on all eight versions.

On the newest version, counts of 2 and 5 and a start of 0 were reported alike.
A count that does not fit was reported as a value size only. The key was also
reported on `default` with its recorded version lowered to 1.0, 1.9, 1.20,
1.33 and 1.38, so the verdict does not depend on the recorded version. The
checker therefore names every nonzero count that fits.

**Open question:** those lowered images are current ones with only the version
words changed. No volume written by an old version was examined, so whether
one still holds such keys is not known.

## Snapshot and subvolume fixed-field value sizes (#506)

Black-box probes on 2026-11-03 used reference checker 1.39.7 inside the
harness guest, on private copies of `default.img`, `aged.img`, `kernel.img`
and `kernel-rootsnap.img` from fixtures artifact 13159750269 (CI run
41476138017). The archive SHA-256 is
`7d2625fd939cc994df96ac49c87059baa0317ea36b281dded7e8e4278465205a`.
Only the tool's printed verdict and exit status were consulted; no reference
source was read.

The writer replaced the first snapshot or subvolume key with a shortened
copy of its value, leaving its type and position unchanged. Across all four
fixtures, the 44 probes gave these results:

| Value | Bytes retained | Reference verdict |
|---|---|---|
| Snapshot | 0, 8, 16 | `invalid bkey` naming the key, `bad val size (N < 24)`, exit 13 |
| Snapshot | 24, 32 | No value-size refusal; the absent state word is reported as unset |
| Snapshot | 64, unchanged | Clean, exit 0 |
| Subvolume | 0, 8 | `invalid bkey` naming the key, `bad val size (N < 16)`, exit 13 |
| Subvolume | 16, 24 | No value-size refusal; the absent state word is reported as unset |
| Subvolume | 48, unchanged | Clean, exit 0 |

These are lower bounds, not exact lengths. The checker reports
`bkey_val_size_too_small` with the key's btree, position, actual size and
minimum, before the separate state-word checks. The new unit case covers
both sides of each byte boundary and unrelated tree/type pairs. The host
and live-reference regressions repeat all 20 undersized cases and eight
unchanged controls; the existing state-word regressions retain the minimum
length controls. The existing position-only unit test now supplies values
of these minimum lengths instead of empty values; its expected position
verdicts are unchanged. The new red regressions are unchanged.

## A snapshot two subvolumes claim (#521, 2026-11-03)

Black-box guest probes used reference checker 1.39.7 on copies of `default.img`,
`aged.img`, `kernel.img` and `kernel-rootsnap.img` from fixtures artifact
13159750269 (CI run 41476138017; archive SHA-256
`7d2625fd939cc994df96ac49c87059baa0317ea36b281dded7e8e4278465205a`), each given a
copy of a reference-made subvolume at an unused id, parents cleared. Only printed
output and exit status were consulted; no reference source was read. There were
no reference faults.

A subvolume's snapshot is bytes 4..8 of its value, as the reference printer's
`snapshot id` shows.

| The copy at id 4096 | Reference |
|---|---|
| live, unlinked, or with a zero word, which it reads as live | exit 1, "snapshot N is claimed by subvolume M, which it backrefs, and also by 4096" |
| one bit from live | the same, beside the bitflip finding |
| deleted | exit 0 |
| one bit from deleted | exit 9, the bitflip finding and no claim |
| a word far from every state | exit 1, the invalid state, where it stops |
| with its parents kept, or a second copy beside it | exit 1, the claim |
| unlinked beside a deleted copy | exit 1, the claim |
| live, with the original root unlinked | exit 9, "subvolume points to a snapshot that doesn't point back" |

A subvolume that is not the root is the same, on `kernel` and `kernel-rootsnap`.
Lowering a copy with a live or unlinked claimant to 1.0, 1.20, 1.33, 1.36 or 1.38
changes nothing, so the rule has no version. With the root deleted and a live
copy, one subvolume claims the snapshot and the reference exits 13; that is not
this rule, and #507 covers what a deleted subvolume fails to satisfy.

The checker reports `snapshot_claimed_twice`, naming the snapshot and the
subvolumes, for two or more subvolumes that name one snapshot and whose word is
not within two bits of deleted. It runs on a clean image only, as the checks
beside it do. A replayed image holding such keys stays unobserved: the writer
that plants them refuses an unclean one. The regressions are in
`tests/check_oracle_snapshot_claims.rs` and `src/check/snapshot_claims_tests.rs`.

## Non-live subvolumes and their references (#507, 2026-11-03)

Black-box guest probes used reference checker 1.39.7 and sparse copies of
the reference-made default, aged, kernel and kernel-rootsnap fixtures from
run 41476138017, artifact 13159750269. The downloaded fixture archive has
SHA-256 `7d2625fd939cc994df96ac49c87059baa0317ea36b281dded7e8e4278465205a`.
Only key bytes and printed reference-checker verdicts were consulted; no
reference source was read.

Setting root subvolume 1 to unlinked (`0x2d358e8f`) produces "root subvol
missing", exit 1, in all four fixtures. Setting non-root subvolumes 2 and 3
in kernel, or 2 in kernel-rootsnap, to unlinked produces "dirent points to
missing subvolume", exit 9. Setting those same non-root subvolumes to deleted
(`0x3c6b2d4c`) produces "snapshot live but its subvolume is deleted",
"incorrect entry in subvolume_children btree" and the missing-subvolume
dirent finding, exit 13. Kernel subvolume 2 is also a snapshot-tree master
and produces "snapshot tree points to missing subvolume". Live controls
remain clean, exit 0.

A consistent non-live control copies the reference-made root subvolume to
unused id 4096, clears its creation_parent and fs_parent bytes 16..24, and
sets its state to deleted, leaving the original root untouched. No live
reference names the new key. The reference checker and this checker accept
it on all four fixtures, exit 0. This is not a blanket refusal of non-live
keys: unlinked keys cannot serve as roots or dirent targets, while deleted
keys additionally cannot satisfy live snapshot, snapshot-tree-master or
subvolume-children references. The existing live and unlinked duplicate
snapshot-claim gap is tracked separately in #521.

The regressions are in `tests/common/subvolume_states.rs`,
`tests/oracle_subvolume_states.rs` and `tests/check_oracle.rs`. Contextual
root, snapshot and dirent state checks require a clean image of version
1.39 or later, matching the existing snapshot-state scope. No existing
assertion was changed. One reference fault was counted and kept private;
no reproducer or identifying case details are published.

## Superblock damage on a started filesystem (#533, 2026-11-04)

Black-box guest probes used the reference tools 1.39.7 on images the reference
formatter wrote at `--version=1.39`, which it starts itself, with the bytes of
every superblock copy edited and their checksum type set to none. Only the tools'
printed output and exit status were consulted; no reference source was read. The
walk began from the rules of "Images formatted and never started", measured each
one again, and added the edges those did not reach: 406 images at 3 runs each.

**What the reference does with one.** It refuses the superblock it believes, the
later copy on a tie, and reads no further; an edit to another copy changes nothing.
It exits 1 on nearly all of these, and exits 9 or 12 where it starts the filesystem
and refuses later. The rules are in `src/check/superblock_rules.rs`, shared with
an image nothing has started, and `src/check/started_superblock.rs`.

| Where | Reported on a started filesystem | On an image nothing has started |
|---|---|---|
| minimum version | below 0.14, "version_min < version_btree_ptr_sectors_written", or above the version | below 0.9, or above the version |
| incompatible version in use | above 1.39, or above the version, "version_incompat > incompat_allowed" | above 1.39 |
| first feature word | bit 24 or above; bit 9 clear, "new_extent_overwrite not set"; bit 21 set | bit 21 or above |
| `metadata_replicas` | outside 1..=4 | 0, or above the durability (#946) |
| `shard_inode_numbers_bits` | no value of it reported | above 8 |
| `gc_reserve_bytes` | no value of it reported, to 101% of the device | 97% of the device or more |
| member state, data allowed, durability | no value of member state or data allowed reported; durability 0 exits 8 (#954, below) | not rw, without journal and btree, durability 0 |

The other rows of the table in "Images formatted and never started" were measured
to hold as they stand: version, offset, UUIDs, device index, time precision,
checksum type, layout, block and btree node size, every other option, and the
member's size, UUID, buckets, first bucket, bucket size and bitmap shift.

**Bit 21 is reported two ways.** Beside a member marked as holding freespace it is
refused with the superblock, "freespace initialized but fs has no alloc info". With
that mark cleared as well the reference exits 12 after a pass over the filesystem.
The first feature word's bits 22 and 23 are accepted here, though not on an image
nothing has started.

**Findings reported after the reference accepts a superblock.** A layout of 1 or 2
copies or of size bits 5 or 10 is reported by the reference under
`freespace_key_wrong` (#553). This checker accounts for the sectors the layout
assigns to each superblock bucket and reports when those counts disagree with the
bucket allocation records (`src/check/bucket_sectors.rs`; the cases are in
`tests/common/started_superblock.rs`). `metadata_replicas` of 2, 3 or 4 on one
device is reported by the reference under `extent_io_opts_not_set` (#555); because
this checker currently reads one-device images only, a started superblock bounds
that value to the durability of the one device (#949, below). The btree bitmap shift below 58 and `members_v1` in place of
`members_v2` remain findings reported after the reference's filesystem pass under
`btree_bitmap_not_marked` (#554).

**`metadata_replicas` on a started filesystem is judged against the durability
(#949, 2026-12-23).** Black-box runs in a Debian 13 container used the newest
reference, resolved at run time as 1.40.2+git20261223042737.4a5d18716347, on
256 MiB images. Only printed output and exit status were consulted; no reference
source was read. Each image was checked three times with `fsck -n`, and every run
of one image agreed. The exit status, by the durability the reference prints:

| Durability | How the value was set | 1 | 2 | 3 | 4 |
|---|---|---|---|---|---|
| 1 | formatted at 1.38, started by `fsck -y`, then `set-fs-option` | 0 | 1 | 1 | not run |
| 2 | the same | 0 | 0 | 1 | 1 |
| 2 | formatted with it at 1.38 and started by `fsck -y` | 0 | 0 | does not start | does not start |
| 1 | superblock bytes edited on a started 1.39 image | 0 | 1 | 1 | 1 |
| 2 | the same | 0 | 0 | 1 | 1 |
| never set, printed as 1 | the same | 0 | 1 | 1 | 1 |
| 0 | the same | 8 (#954) | 1 | 1 | 1 |

- A value above a durability of 1 or 2 is reported under `extent_io_opts_not_set`
  once the filesystem has started. Formatted so, it never starts:
  "ENOSPC_disk_reservation".
- 1.39.7 agrees on the started images it was given: durability 2 with 2 replicas,
  formatted or changed later, exits 0, and with 3 exits 9.
- An image of durability 2 with 2 replicas, first started by a FUSE mount and
  written to, passed `fsck -n` as well.
- At a durability of 0, 1.39.7 exits 0 with one replica and the newest reference
  exits 8 for want of a journal device. That is #954, below.

So the earlier bound of one was the durability of the images it was measured on,
all 1. No kernel mount was tried.

**A started device of durability 0 is reported (#954, 2026-12-31).** Black-box
runs in a Debian 13 container used the newest reference, resolved at run time as
1.40.2+git20261229203156.44e3d2be544f, on 256 MiB images. Only printed output,
exit status and the image bytes were consulted; no reference source was read.
The formatter made its default image (1.40, started, clean). Editing every
superblock copy's member durability byte to 0, exactly as the table's
`member durability 0` row does, made `fsck -n` exit 8 on three runs of three;
it prints `insufficient_journal_devices at journal/reclaim.rs:365`, `emergency
read only at seq 6` and `fatal error (went emergency read-only)`. `fsck -y` on
another copy also exits 8 and leaves the subsequent `fsck -n` at 8. The control
without the edit exits 0 three runs of three. `set-fs-option -d 0
--durability=0` on the control exits 0 and its `fsck -n` then exits 8 with the
same output. Earlier reference 1.39.7 exits 0 on the same edited image, while
both versions' formatter with `--durability=0` fails (`no writeable journal
devices available`, `error starting filesystem: journal_shutdown`, exit 1),
showing a durability-0 device has no writeable journal. The owner's decision of
2026-12-31 (Option A) is to accept the newest reference's behaviour: the table
marks the row reported, this checker reports `invalid_sb_members` "durability
0", and the guest test accepts exit 8 for it.

**A started superblock needs its journal field.** The reference formatter at
version 1.38 with only the started bit set produces a superblock without
`journal_v2`. Read tools refuse the image as not implemented, but the reference
checker reports damage with exit 1 (#545). The started-superblock check now reports
the missing field before attempting journal replay, keeping the result a damage
verdict instead of an unrelated unsupported-operation error.

**The agreement measured.** The 211 rows in `tests/common/started_superblock.rs`
were each run 60 times, four at once: the reference kept its verdict on every row,
and in 3 rows its exit status moved between 1 and 12 with the verdict the same. Of
the 201 rows the table holds this checker to, it agreed with the reference on all
of them. Unedited images from 39 formatter options are held to acceptance by both.
`tests/check_oracle_started_superblock.rs` holds both checkers to the table in the
guest, and `src/check/started_superblock_tests.rs` holds this checker to it on
`tests/data/started-image-1.39.bin`: the nonzero 4 KiB runs of an image the formatter
wrote on a 256 MiB file, each an offset and a length as two little-endian u64s and
then its bytes. 9 runs where the reference crashed, hung or faulted across the
walk were counted and not kept, and the table's 12,660 runs had none.

## Images formatted and never started (#505, 2026-11-03)

Black-box guest probes used the reference tools 1.39.7 on images made by the
reference formatter with `--version=1.N`, and copies of them with bytes of the
superblock changed. Only the tools' printed output and exit status, and the
bytes of what they wrote, were consulted; no reference source was read.

**What one is.** At every version but the reference's current one (the table
below) the formatter says the filesystem "will be initialized when it is first
mounted". The image then holds its three
superblock copies and the layout at sector 7, and no other nonzero byte. Its
superblock has sequence 0, checksum type 0 and only the `members_v1`,
`members_v2` and `ext` fields. The reference checker exits 0 and prints
"initializing new filesystem". At its current version the formatter starts the
filesystem itself, and it holds keys.

**Which version the formatter starts (#950, 2026-12-23).** The one it formats
when no `--version` is given, and no other. Black box, 256 MiB files, formatted
with no `--version` and at 1.0, 1.37, 1.38, 1.39, 1.40 and 1.41; read from the
printer's version and sequence number and from what `fsck -n` prints:

| Reference | Starts itself (sequence 26 when measured) | Leaves to the first start (sequence 0) |
|---|---|---|
| 1.39.7 | 1.39, and no `--version` | 1.0, 1.37, 1.38, 1.40, 1.41 |
| 1.40.2+git20261223042737.4a5d18716347 | 1.40, and no `--version` | 1.0, 1.37, 1.38, 1.39, 1.41 |

So the version moves with the reference. A test that needs a started image
formats with no `--version`, or asks the reference for its current version, and
asserts that the image was started. The sequence is not always 26: 28 and 30
were seen from the newest reference at 1.40. It was never 0 on a started image.

**What the reference goes by.** Bit 0 of the first flag word, in the copy it
believes (the highest sequence, the later copy on a tie). With it clear, every
other mark of a start changes nothing: sequence 26, the compat features of a
started image, the clean bit, a `journal_v2` or `clean` field added, the
freespace bit, or a started image with only this bit cleared. With it set on a
formatted image the reference reports the missing filesystem, exit 1. What the
device holds outside the copies is not read: noise in the buckets a start would
use, or a started image's nodes, change nothing.

**Where this checker says more, on purpose.** A `journal_v2`, `journal` or
`clean` field is what a start leaves. A superblock with bit 0 clear that holds
one is damaged rather than new, so this checker reads it as the started
filesystem it records. The reference starts it anew and exits 0. On a started
image whose bit 0 and clean bit are cleared and whose journal is zeroed, the
reference exits 0 and this checker reports the journal. With those fields gone
as well, nothing in the superblock says it started, and both accept it.

**What the reference reports on one.** A walk changed every byte of the header
up to the layout's copies and of the member, to its complement and to zero, and
every bit of the flag words, 1,695 images. Values at the edges of each field
followed. These are the rules in `src/check/never_started.rs`; the name of an
option is what the reference printer calls those bits.

| Where | Reported |
|---|---|
| version | major above 1, or below 0.9 |
| minimum version | below 0.9, or above the version |
| incompatible version in use, bytes 0xbc..0xbe | above 1.39 |
| offset, bytes 0x68..0x70 | not the sector the copy was read from |
| internal or user UUID | zero |
| device index and count | index not below the count, or no devices |
| time precision | 0, or above 1e9 |
| checksum type, six bits | any type the bytes do not satisfy, unknown types among them |
| features | bit 21 or above, or any of the second word |
| layout | type not 0, no copies, more than 61, size bits above 19, smaller than the superblock, or copies that overlap |
| fields | a field of no size or past the end; no member field at all |
| block size | not a power of two, above 64 sectors, or above the bucket |
| btree node size | not a power of two, or above the bucket |
| `errors` | above 3 |
| `gc_reserve_percent` | outside 5..=20 |
| `root_reserve_percent` | above 100 |
| `metadata_checksum`, `data_checksum` | above 3 |
| `metadata_replicas` | 0, or above the durability of the one device (#946, below; 1.39.7 reported 2 at a durability of 2) |
| `data_replicas` | outside 1..=4 |
| `str_hash` | above 2 |
| `compression`, `background_compression` | above 3, or a level (flag word 4, bits 56..64) with no type |
| flag word 1, bits 10..14 | nonzero, "attempting to encrypt without encryption key" or a refused journal entry |
| `encoded_extent_max` | its log2 outside 3..=12 |
| `gc_reserve_bytes` | 97% of the device or more |
| `erasure_code` | above 1 |
| `version_upgrade`, `scrub_recent_journal_entries`, `write_degraded` | 3 |
| `shard_inode_numbers_bits` | above 8, which the reference reports on some runs of one image (below) |
| `write_error_timeout` | above 300 |
| `checksum_err_retry_nr` | above 32 |
| `ec_max_data_blocks` | above 15 |
| `ec_stripe_buf_limit`, in `ext` | above 25 |
| `scrub_journal_max_rewind_secs`, `missing_dev_timeout`, in `ext` | above 3600 |
| `journal_rewind_discard_buffer_percent`, in `ext` | above 10 |
| member size | below 56, or larger than its field |
| member UUID | zero |
| buckets | below 512, 2^31 - 64 or more, or past the device |
| first bucket | not 0 |
| bucket size | below the block or the btree node size |
| btree bitmap shift | 58 or above |
| member state | not rw |
| member data allowed | without journal and btree |
| member durability | 0 |

The reference reads `members_v1` only where there is no `members_v2`. It accepts
`members_v1` holding anything beside `members_v2`, and an absent `ext`.

**The rule for `gc_reserve_bytes` is the one measured rather than derived.**
The reference's verdict on one image varies from run to run near the edge (#548):

| Reserve, of 256 MiB | Runs | Accepted | Reported |
|---|---|---|---|
| 96.0% to 96.6%, four sizes | 60 each | 60 | 0 |
| 96.7% | 60 | 55 | 5 |
| 96.8% | 60 | 53 | 7 |
| 96.9% | 60 | 51 | 9 |
| 97.0% | 60 | 3 | 57 |
| 97.1% | 60 | 10 | 50 |
| 97.2% | 60 | 12 | 48 |
| 97.3%, 97.5% | 60 each | 0 | 60 |

On 512 MiB, 95%, 96% and 96.5% were accepted 30 of 30, 97% accepted 4 of 30, and
97.5% and 98% reported 30 of 30. The checker reports from 97%, which is inside the
band, and the guest holds the reference to no verdict inside it. It is an open
question where the band sits on a device of another size.

**The reference also reports rarely on an image it otherwise accepts.** Over 120
runs of `both_checkers_agree_on_every_superblock_edit`, which judges 58 such images
each run, it reported twice: once on the freespace bit set and once on sequence 26,
no image twice. Repeating those two images 3,000 times each, four at once, it
reported once, on the freespace image: "bch2_fs_initialize(): error creating
lost+found Device or resource busy". 600 repeats of the unedited image, 200 serially
and 400 eight at once, never reported. So in the guest an image expected to be
accepted gets up to three runs and one acceptance settles it, while an image it
reports every time still fails. An image expected to be reported gets one run; none
of those ever accepted.

**The agreement measured.** On the walk's 1,689 images the reference judged,
this checker reports all that the reference reports. One image the reference
accepts it reports: `shard_inode_numbers_bits` 14. That option shards new inode
numbers by the CPU a run happens to be on, and at 9 bits the same image was
reported twice, for no room, and accepted once, so above 8 this checker reports
what may fail and the guest does not hold the reference to one verdict. The rest
of the disagreements are the ones above, and a superblock copy that does not
read, which this checker reports on every image (#261) while the reference goes
on with another copy. An encrypted image is refused as every
encrypted image is, though the reference starts one made with `--no_passphrase`.

**`metadata_replicas` is judged against the durability (#946, 2026-12-23).**
Black-box runs in a Debian 13 container used the newest reference, resolved at run
time as 1.40.2+git20261223042737.4a5d18716347, and 1.39.7, on 256 MiB images the
reference formatter made at versions 1.0, 1.38 and 1.39. Only printed output and
exit status were consulted; no reference source was read. Each image was checked
three times with `fsck -n`, and every run of one image agreed.

| Durability | `metadata_replicas` | Newest reference | 1.39.7 |
|---|---|---|---|
| 1 | 1 | 0 | 0 |
| 1 | 2 | 1 | 1 |
| 2 | 1 | 0 | 0 |
| 2 | 2 | 0 | 1 |
| 2 | 3, 4 | 1 | 1 |

Every refusal is "error starting filesystem: ENOSPC_disk_reservation". The formatter
refuses a durability of 3. What tells the two references apart is only whether they
start the image with 2 and 2, and the newest one's start is sound:

- Started by its `fsck -y`, the image passed `fsck -n` three times. 1.39.7, which
  does not start it, exited 0 on the started image as well.
- Mounted through FUSE, the unstarted image took 41 files, unmounted, passed
  `fsck -n`, mounted again with the large file's hash unchanged, and passed again.
- The accounting it left equals that of durability 1 with 1 replica and of
  durability 2 with 1: `replicas btree: 1/1 [0]`, one copy of each node on the one
  device. The device's durability counts for the second replica.

So the earlier rule, not 1 at any durability, was a limit of 1.39.7. Which version
lifted it is not known, and no kernel mount was tried.

The verdicts are in `tests/common/never_started.rs`, and
`tests/check_oracle_never_started.rs` holds both checkers to them in the guest,
with each version, each formatter option, and smaller devices. The superblock in
`tests/data/never-started-superblock-1.38.bin` was written by the formatter at
`--version=1.38` on a 256 MiB image. 17 cases where the reference crashed, hung
or faulted across these probes were counted and not kept.

**What the reference shows on one, and what the read tools do (#534,
2026-11-04).** Black-box guest probes used reference tools 1.39.7 on images the
formatter made with `--version=1.38` on 256 MiB. Only their printed output, their
exit status and the SHA-256 of the image were consulted; no reference source was
read. The reference kernel module is not in this guest, so its mount was not
probed.

| The reference tool | Exit | Prints | Image after |
|---|---|---|---|
| printer, `show-super` | 0 | version 1.38, sequence 0, `Clean: 0`, sections `members_v1,members_v2,ext` | unchanged |
| lister, `list -b dirents` | 0 | "initializing new filesystem", then one entry in inode 4096, `lost+found`, a directory | unchanged |
| lister, `list -b inodes`, `-b subvolumes`, `-b snapshots`, `-b freespace` | 0 | the root inode, subvolume 1, its snapshot, one free run of 1987 buckets | unchanged |
| `list_journal -a`, `dump` | 0 | "initializing new filesystem" | unchanged |
| checker, `fsck -n` | 0 | "initializing new filesystem" | unchanged |
| checker, `fsck -y` | 0 | "initializing new filesystem" | written: version 1.39, sequence 26, `Clean: 1`, a `clean` and a `journal_v2` section |

So the lister starts the filesystem in memory and throws away what it made. Five
runs of it on one image, whose SHA-256 did not move, printed the entry's name and
type and the free run the same, and in every run a different root `hash_seed`, a
different entry offset and root times. The inode number of `lost+found` was
2147483648 on some runs and 4611686018427387904 on others.

**So a listing is refused.** The image holds no directory for a listing to agree
with: what the lister shows does not exist until a start, and a reader that made
it up would be stating numbers the next start will not have. Every verb that needs
a directory says the filesystem has not been started, exit 4, the volume's state
refusing rather than something this reader lacks. A write verb says the same.
Started once by the reference, the same image lists as the lister does.

**What can be read is read.** `get` reports the superblock, each value held to the
printer at every version the formatter leaves to the first start. `free_bytes` is
null: the 1987 buckets are the reference's arithmetic at a start, written nowhere
on the image, and this reader does not derive them. `bcachefs.started` is what
`Superblock::never_started` says, the rule above. It is public for the tools,
which are another crate.

`tests/read_oracle_never_started.rs` holds these to the reference tools in the
guest. 3 cases where the reference crashed, hung or faulted across these probes
were counted and not kept.

## A size on a reconcile_work key (#589)

Differential [run 41822822138](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/41822822138)
gave a `set` key in reconcile_work a size of 1 on `kernel.img` and committed it
through the writer's raw `insert`. This crate called the image clean. The
reference checker 1.39.7 exits 9, prints "invalid bkey in btree_node
btree=reconcile_work", "size != 0, deleting", and counts `bkey_size_nonzero`.

The guest test repeats that on the fixture's first `set` key in that btree, with
sizes 1 and U32_MAX, and finds the same reason for both. The checker now includes
this btree and key type in its zero-size rule. reconcile_work_phys and the other
reconcile btrees were not probed, so they are not judged. No GPL source was read.

## An extent checksummed with another type than its options ask for (#614, 2026-11-09)

Nightly differential run 42475842401 (main `8e06f5f`, reference checker 1.39.7)
judged `default.img` seed 1661200 over the fixtures of CI run 42229991088
(`fixtures.tar.gz` SHA-256
`0cb70cf325dec8989fab5694d8c953b619d6ddda2d5d5c86a0f191c95abe5398`, the
`fixtures-457531769dd4008f` release). The case re-stamps the extents node at byte
10878976 with three bytes cleared at node offset 0x1763: the checksum type
nibble and the low 16 bits of the checksum of the crc32 entry of extent
`2147483653:800:U32_MAX`. The fixture's own listing gives that entry as `csum
crc32c 0:b0e313ab`; the reference printed it as `csum none 0:b0e30000`. It
exited 9 with "extent with incorrect/missing reconcile opts", "new reconcile :
need_rb=data_checksum replicas=1 checksum=crc32c", "data_checksum 0 != 1" and
`extent_io_opts_not_set`. This checker called the image clean. The emitter
reproduces the case on the host from its seed. Black-box output only; no
reference source was read.

What the reference tools make, from their listings of the same fixtures: every
extent of `default.img`, `aged.img`, `block4k.img` and `lz4.img` is checksummed
crc32c, of `crc64.img` crc64 and of `xxhash.img` xxhash, the filesystem's
`data_checksum`; `nocsum.img` (none) has no crc entry at all. On `kernel.img`
the files whose inodes hold `bi_data_checksum=3` and `=4` (crc64 and xxhash,
the value plus one, open question 7) have crc64 and xxhash extents, with no
reconcile entry, and the reference passes the image. `bgcompress.img`'s
extents that are not yet compressed as `background_compression` asks carry a
reconcile entry (open question 19). So data is checksummed with the type the
option in force names, and an extent that is not records the work in a
reconcile entry.

Guest probes, on copies of the fixtures with one extent changed through the
writer (`tests/check_oracle_extent_checksum.rs`): the first `[crc32 crc32c,
ptr]` extent of `default.img` with its checksum type cleared to none, and the
first `[crc64 crc64, ptr]` extent of `crc64.img` given type crc32c and the
crc32c of its own data, which verifies. The reference refuses both, exit 9,
with the same finding: `need_rb=data_checksum`, and "data_checksum 0 != 1" and
"data_checksum 0 != 2". The second number is the option in force; the first is
0 in both, whatever the extent's checksum, so it is not the extent's checksum
type read as an option. The unchanged copies are clean to both checkers.

The checker reports `extent_io_opts_not_set` for an extent with a crc entry
whose checksum type (none 0, crc32c 5, crc64 6, xxhash 7, read as the options
none, crc32c, crc64, xxhash) is not the `data_checksum` in force, the inode's
own field minus one or the filesystem's when it is 0, and which has no
reconcile entry. Not judged, because no image has shown them: an extent with no
crc entry, the nonzero crc32c and crc64 types (1 and 2), an unwritten or
poisoned extent, an inode with `nocow` set, a filesystem-wide nocow option,
indirect extents in the reflink btree, and the other options a reconcile entry
records. The regressions are in `tests/check_oracle_extent_checksum.rs` and
`src/check/extent_checksum_tests.rs`.

## A stale backpointer (S3, S4, S8, #433, #563)

Reference checker 1.39.7 in the harness guest, 2026-11-04, on copies of `default`,
`block4k` and `casefold` of the fixtures of CI run 41805364959 (`casefold.img`
sha256 `49c98315e4ae4c328bab40a07bbe9f45b26bb901d08dcb80b226bbd57b75361f`, `default.img`
`8491aab7096a1986c6d69e5809a279aece9892875aeac394e716bc08f81ba83e`). A backpointer
is stale when it names an extent none of whose pointers land on its sector. Each
image below is written and read back: the backpointer is moved or added through the
writer's raw `insert`, and on the unclean rows the extent's file is then overwritten
through the reference's read-write mount, which moves the extent's data away and leaves
the image not shut down cleanly (the next `fsck -n` says `recovering from unclean
shutdown`). The extent itself is never written directly.

T is the sectors of the bucket's backpointers at the bucket's generation, as in the
rule #562 measured. S is the alloc key's `dirty_sectors`. Bucket numbers are for
`default.img`.

| where the stale backpointer is | T, S | clean image | unclean image |
|---|---|---|---|
| its own bucket, 255 lower or 1 higher, after the extent moved | T != S, user | not measured | exit 9, `backpointer_to_missing_ptr` |
| another user bucket, at its generation | T != S | exit 9, `backpointer_to_missing_ptr` | exit 9 |
| a btree bucket (82) | 72, 64 | exit 9, `backpointer_to_missing_ptr` | exit 9, `backpointer_to_missing_ptr` |
| a bucket waiting for discard or free (81, 326), generation 0 against the bucket's 1 | 0, 0 | exit 0 | exit 0 |
| the same buckets, at generation 1 | 8, 0 | exit 9, `backpointer_to_missing_ptr` | exit 9, `backpointer_to_missing_ptr` |
| a journal bucket (65) | 8, 64 | exit 0 | exit 0 |
| a superblock bucket (0) | 8, 64 | exit 0 | exit 0 |
| a bucket with no alloc key (400) | | exit 9, `backpointer_to_missing_alloc` | exit 9, `backpointer_to_missing_alloc` |
| its own bucket, 255 lower, while another file was written and the extent stayed | T == S | not measured | exit 0 |

So where a stale backpointer is reported depends on the bucket, and not on whether the
filesystem was shut down cleanly. A bucket is judged where T is neither 0 nor S, and
it holds neither a superblock nor a journal. A bucket with no alloc key is judged. Why
a journal bucket is passed is not known; only its verdict is measured. #563's report
that moving the backpointer to the next bucket gave exit 9 fits this: whether that
bucket is judged depends on its generation and what it holds, and on these fixtures
the next bucket (326) is at generation 1 and exits 0.

This judgement stays on after an unclean shutdown, while the checks of allocation data
do not (#214). It compares a backpointer with the extents and reads the alloc keys only
to choose the bucket, so an alloc key that lags cannot report an image by itself: every
backpointer on a filesystem that was not damaged still names an extent that points at it.
What it can do is hide or show a stale one, on an image that already holds one. The
same image's extents and backpointers come through one replay, and the replay's keys for
the backpointers btree are ordinary `btree_keys` entries (S4). Measured beside the table:
30 images from `default`, `gzip`, `lz4`, `block4k` and `aged`, three seeds each, written
through the mount by random overwrites, creations, truncations and removals, half of them
ended by killing the mount and half by unmounting. The new judgement reported nothing on any.

The other backpointer checks stay off after an unclean shutdown, and on a clean image
they still compare fields in buckets this rule would pass (#574).

`tests/data/unclean-moved-backpointer-41805364959.bin` and
`tests/data/unclean-unchanged-41805364959.bin` hold the unit tier to this. Both are
`casefold.img` with the file of inode 2147483651 overwritten by `dd if=/dev/zero bs=512
count=1 conv=notrunc,fsync` through the mount and unmounted, and the first has that
extent's backpointer moved first, from `0:390135808:0` to `0:390135553:0`. They are
the images' nonzero 4 KiB runs, each an offset and a length as two little-endian u64s
and then its bytes, in a raw deflate stream. Image sha256
`aef28ccb1f98accc342a4a8b6a9212085ee3de16a784bf988f1c4ffc0f36aae6` (moved, exit 9) and
`f3b8926ab112dea7fa43df8db770d43e84c8a0f81b0ff30272877395bdc51458` (unchanged, exit 0).
`tests/check_oracle.rs` holds the reference itself to the table's verdicts.

**What left those images not shut down cleanly (S8, #900).** Not the write: the
reference 1.39.7 daemon aborted after every unmount. Measured 2026-12-22 in Debian 13
containers on an undamaged `default.img`, over six ways of writing and unmounting, the
daemon aborted in 6 of 6 under 1.39.7, and in 0 of 6 under both 1.40.2 and
`1.40.2+git20261222064108.bb3d65943e74`. Under those two the unmount exits 0 and the
image is clean. So `tests/check_oracle.rs` makes the unclean image itself: it copies the
image while the daemon is stopped after the synced write, then resumes and unmounts it,
and the daemon must still exit cleanly.

## Nightly differential run 42217255346 (#228, 2026-11-06)

The run judged 648 cases over the fixtures of CI run 42128606436
(`fixtures.tar.gz` SHA-256
`f5c7bda71cc39633b249d215c20ef56dc91e88700be0229a38165f1732bb50bc`), 80 a
fixture from seed 1661040, with reference checker 1.39.7. It met three
classes the baseline did not hold. Each reproduces on the host from its seed:
the emitter's verdicts match the report. Black-box output only; no reference
source was read.

**An inode_v3 value's tail (#435).** Seed 1661113 sets value bytes 96..104 of
the inode of a file in `default.img`, `block4k.img` and `lz4.img` to the word
1. The varints of its 21 fields then end at byte 102, with `dir` and
`dir_offset` 0, and the old bytes of `dir_offset` stay behind them. The
reference checker calls all three clean (exit 0), and its lister prints
`bi_dir=0` and `bi_dir_offset=0` for that inode.

Guest regressions for #435 also clear the field count on the inode of
`/many/file-0200.txt` in a copy of `default.img`, keeping its original value
bytes, and append eight bytes ending in `0x55` to that file inode's value,
adjusting its btree byte counter by eight. The test checks that every declared
inode field stays unchanged. Replacing the original final byte is not a
portable tail mutation: fresh fixture builds can use it for a declared field.
The reference checker 1.39.7 calls both images clean. This checker now reads only
the declared varints and ignores all remaining value bytes, including nonzero
padding. `tests/check_oracle.rs` repeats both mutations against fresh copies
and requires both checkers to call them clean. The kernel module's verdict on
these tail mutations has not been measured; this support is limited to the
observed reference-checker behavior.

**A per-snapshot counter's btree.** Seed 1661092 copies `kernel-rootsnap.img`'s
accounting key at `0x05fdffffff000000:0:0` (snapshot 4294967293, extents) one
inode up, to `...000001`. The reference prints "accounting mismatch for
snapshot id=4294967293 btree=(unknown btree 65536): got 2 112 0, should be 0 0
0". The kind 5 position's bytes 5 to 8 are `00 00 01 00`. So the btree is a
32-bit field, little-endian like the snapshot id before it, and it ends in the
offset's top byte. This checker read only byte 5, took the copy for a second
extents counter of the same snapshot, and found its counts right. It now reads
the 32-bit field, and holds a counter whose id is past a byte, so names no
btree, to zero. An id below 256 that names no btree this checker walked was
not measured, and is still not judged.

**Two extents in one sector of one bucket (#604).** Seed 1661091 adds 1 to the
inode of one extent key of `default.img` and `lz4.img`. The insert overwrites
the next file's only extent with its value, and two files then point at one
sector. The reference lister's record of the unchanged fixtures puts both files'
sectors in one bucket: `0:336:41` and `0:336:42`, and `0:306:33` and `0:306:34`.
The bucket's extents and its backpointers still add up to its dirty sectors.
As with the generations of #562, the reference passes the image (exit 0), and
this checker reports `backpointer_to_missing_ptr`. The reference prints
`check_extents_to_backpointers... done` with no scanning line. On `block4k.img`
the same seed's two extents are in buckets 425 and 426. There the reference
prints "bucket 0:425 gen 0 data type user has wrong dirty_sectors: got 64,
should be 72" (and 0:426, 64 against 56), then "backpointer doesn't match
extent it points to" for `2147483915:8:U32_MAX`, and `scanning for missing
backpointers in 1/2048 buckets`. So it reports the shape wherever it looks, and
it looks only at a bucket whose totals do not balance. The finding is kept,
and the class is in the baseline against #604. The guest regression
`a_shared_extent_sector_is_reported_when_bucket_totals_balance` keeps both
same-bucket fixtures and the cross-bucket control measured against the pinned
reference. Physical placement varies between fixture builds: in the kept
fixture archive used on 2026-11-16, the originally selected `block4k` files
both occupy bucket 432, at sectors 0 and 8 within it. The regression therefore
selects adjacent one-extent files whose decoded pointers actually cross a
bucket boundary for that control, and asserts the placement before mutation.
The required reference rejection is unchanged; inode numbers alone do not
establish a cross-bucket case.

## Confirmation

This section previously stated that no GPL source code was read while writing
this crate. That statement was not true, as "The clean-room incident (#891)"
records: agents read GPL source on five tasks, and the `src/check.rs` hunk of
commit `0b38b30` came from an agent exposed to one of those comments. That
hunk has been reverted. No GPL source is read now by anyone working here;
the reference tools remain black-box oracles only. The only file from the
tools' repository that was opened for the documented format facts is
`INSTALL.md` (build instructions, S2); the other documented access was
GitHub API metadata (S7) and the package repository's index and dependency
metadata (S10). The reference kernel module is built by DKMS in a throwaway
container on the CI runner and its source discarded with it, unread (#110).

## The clean-room incident (#891, audit of 2026-12-16)

The owner ruled on 2026-12-25: **full clean room, route 1** of #891. The audit
of recorded commands found five tasks in which agents read GPL source:

| When (UTC) | Task | What was read |
|---|---|---|
| 2026-12-12 18:41 | #700 worker | `fs/alloc/check.c` at bcachefs-tools v1.39.7, fetched and printed by line range. |
| 2026-12-12 23:42 | #700 worker | A sparse checkout of bcachefs-tools v1.39.7, `fs/alloc/check.c` lines 105-260. |
| 2026-12-15 09:20 | #857 oracle investigation | About 30 files under `fs/alloc`, `fs/btree`, `fs/init`, `fs/journal` and `fs/sb` at v1.39.7 read by line range, and stepped through in gdb. |
| 2026-12-15 20:37 | #706 journal scan finding | Searched for the kernel's `journal_io.c`; the #868 body then described its behaviour. |
| 2026-12-16 09:13 | #872 + #858 fixture verification | Linux v6.12 `fs/fuse/inode.c` and `fs/fuse/virtio_fs.c`, and bcachefs-tools `src/commands/fusemount.rs`. |
| 2026-12-16 09:15 | #741 nightly differential | `fs/alloc/background.c` and `.h` and `fs/btree/bkey*.h` at v1.39.7. That agent stopped and wrote no code. |

The orchestrator's briefs for #857 and #741 had told agents to decide from
the v1.39.7 source. The affected code and its disposition:

- **`main`, `0b38b30` (#829), `src/check.rs`:** `accepted_need_discard_type`,
  and the `placed` set that stopped the checker reporting a missing
  need_discard entry when a whiteout, error key or type 40 sat at a waiting
  bucket's position. The agent that wrote it ran no source-reading command
  itself, but just before editing `src/check.rs` it read the last four
  comments on #700, one of which cited `fs/alloc/check.c`. Under the strict
  clean room that author was exposed, so the change is not clean. Its hunk
  is reverted on branch `fix/891-clean-room`, with a failing test commit
  before the revert.
- **#881 (draft):** closed under the ruling and never merged. Its fixture
  script was written by an exposed agent; the reconcile fsync work exists
  cleanly on #875, rewritten by an unexposed agent from the failing test and
  black-box counts (see "The reconcile fixture's fsyncs were rewritten").
- **#879 (draft, #857):** closed under the ruling. It held tests only, by an
  exposed author, and must not carry checker work.
- **#875:** commit `9c86a77` was dropped and replaced by `eebb34d` by an
  unexposed agent; no open pull request carries `9c86a77`.
- **#880:** found by a black-box nightly disagreement and correctly had no
  code written by the exposed agent.

### The need_discard rule, re-derived black box

After reverting the hunk, the question was re-derived only from the reference
checker's printed output and exit status over on-disk bytes. The newest
reference resolved at runtime on 2026-12-25 was `1.40.2` (`bcachefs version`).
The fixture was `aged.img` (SHA-256
`094b99a65ff0ac24068ab3ab71b11903a36d6374031613fadb3696b8626f93d7`), which
holds a waiting bucket at `journal_seq_empty : bucket` = `32:54:0` with a
`set` key there. Its key was changed in turn to each type at `32:54:0` with
this crate's writer on a copy of the image; each mutated image was then
checked ten times by the reference checker, and its SHA-256 was unchanged
before and after the ten runs. The reference printed no finding and exited 0
when it accepted a case; when it reported, the finding was
`need_discard_key_wrong` (for deleted, whiteout or error) or an invalid key
type (for cookie or type 40):

| Changed key type | Mutated image SHA-256 | Reference exit / finding over 10 runs | Checker after revert |
|---|---|---|---|
| deleted | `995052a9209160cf6c1d3e658f433aadee3f8d5787e28d08360fcea7ebd7b6` | 10 of 10 exit 1, `need_discard_key_wrong` | reports `missing_need_discard_entry` |
| whiteout | `ed34394c970219a441afeeffc9342559adeb3581bb6597a43cf2204dd69c08ce` | 2 of 10 exit 1 with `need_discard_key_wrong`; 8 of 10 exit 0 (same bytes) | reports `missing_need_discard_entry` |
| error | `1083f931f4bb1ea2dda35bf2f71c372d89502647338c91e6dd2c9ef502b6efd7` | 6 of 10 exit 1 with `need_discard_key_wrong`; 4 of 10 exit 0 (same bytes) | reports `missing_need_discard_entry` and `incorrect_need_discard_entry` |
| cookie (3) | `60588cefcbe82e2074be9b0f233c76da84298c986002a79c89113b54b2f25835` | 10 of 10 exit 1, `invalid bkey ... type cookie` | reports missing and incorrect |
| type 40 (1.40 `inline_data_v2`) | `50518fec22fc76a9d28aa978cfe74fbffb55c3a9d5baa8a70940bc36f71447c4` | 10 of 10 exit 1, `invalid key type for btree need_discard (inline_data_v2)` | reports missing and incorrect |

The bytes were identical across each case's ten repeats; the exit status
changed on identical bytes for whiteout and error. On `main` before the
revert this checker called the whiteout, error and type-40 images clean; the
reference reports `need_discard_key_wrong` on some runs for the first two and
always rejects type 40. That does not support treating any of the three as a
present key, so the reverted rule stands: a waiting bucket needs a `set` key,
and a whiteout, error key, cookie or type 40 there is reported. The full
trial outputs were produced from the reference checker's stdout/stderr and
exit status only; no reference source was read.

## Observations bound to fixtures that expired

The observations above that name fixtures artifact 11977252185 (CI run
38741040375) were made over bytes that no longer exist: the artifact expired on
2026-10-22 and no copy survives (#386). What each observed stands as a record of
that run, and cannot be repeated over those bytes.

The pinned regressions that rested on them are re-derived over the kept build,
`fixtures.tar.gz` of the `differential-fixtures-1` release (SHA-256
`6edbb7c0675ce7735a49ec173c0d371d707847a4885946d2010c1ebad51f36d7`), which also
holds the read observations of artifacts 11996897949 and 12011667570. Six seeds
of `differential.yml` reach the same kind of change there: #256's two, #258's,
#261's, #262's and the snapshot tree subvolume case's, with their positions as
this crate's tests now record them. Seed 74 of #219 reaches something else, so
seed 206 stands in for it: one extent's stored checksum changed and nothing else,
with the reference's verdicts on it taken by the same job.

## Nightly differential run 43591206493 (#662, 2026-11-14)

The run changed `logged_ops` key `1:2:0` to `logged_op_truncate` while keeping
its 16-byte value. The reference checker refused it with `bad val size
(16 < 24)`. `tests/check_oracle_key_types.rs` recreates that mutation in the
guest and checks both verdicts; the checker reports
`bkey_val_size_too_small`. The unit boundary test confirms that 24 bytes is
accepted and shorter values are refused.

## Pinned snapshot-tree replay (#609, now #662)

The `kernel-1659511` mutation from the kept fixture changes the snapshot of
subvolume 2 to `U32_MAX`. In reference run 43763749415, the checker reported
both that the snapshot tree points to a subvolume whose snapshot belongs to
another tree and that snapshot `U32_MAX` is claimed by subvolumes 1 and 2. Our
checker reports `snapshot_claimed_twice` first and
`snapshot_tree_to_wrong_subvol` afterward. The pinned replay now checks the
stable first finding, both reference messages, and the reference's rejection;
`tests/oracle_differential_snapshot_tree_subvolume.rs` separately keeps the
#265 finding required by the original issue.

## A reconcile_scan cookie at a snapshot (#717)

Nightly differential [run 45422331618](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/45422331618)
moved the `cookie` key at `0:2305843009213693961:0` of reconcile_scan on
`kernel.img` to snapshot 1 (seed 1662514) and committed it through the writer's
raw `insert`. This crate called the image clean. The reference checker 1.39.7
exits 9, prints "invalid bkey in btree_node btree=reconcile_scan", "nonzero
snapshot, deleting", and counts `bkey_snapshot_nonzero`. The checker now judges
this btree and key type by that rule. Other key types and the other reconcile
btrees were not probed, so they are not judged. No GPL source was read.

## The nr_inodes counter against the inodes (#564)

Nightly differential [run 41633956585](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/41633956585)
changed the position of the accounting key at POS_MIN on `default.img` (seed
1660827). The reference checker 1.39.7 exits 9 and prints "accounting mismatch
for nr_inodes : got 1 should be 316", counted as `accounting_mismatch`. Later
runs printed "got 0 should be 7" on `kernel-rootsnap.img`, where no key was left
at POS_MIN.

The checker counts the `inode`, `inode_v2` and `inode_v3` keys of the inodes
btree, in every snapshot, and compares a cleanly shut down filesystem's counter
with that number. That this count is the reference's is held by every fixture
checking clean, and by `check_oracle.rs`, which changes and removes the key in the
guest and requires both checkers to report it. No GPL source was read.

## A compression counter against its extents (#616)

Differential [run 42475842401](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/42475842401)
re-stamped a node of `lz4.img` (seed 1661200). This crate called the image
clean. The reference checker 1.39.7 exits 9 and prints "accounting mismatch for
compression incompressible: got 501 12730 12730 should be 500 12666 12666".

The counter is the accounting key of kind 4 with the compression type in the
next byte (`0x0405 << 48` for incompressible). Its three words are extents,
sectors before compression and sectors after, one extent counted for each extent
key whose crc entry names that type, with that entry's uncompressed and
compressed sizes. The unchanged `lz4.img` holds `[501, 12730, 12730]` at
`0x0405 << 48`, and the reference's "should be" on every changed copy below is
`501 12730 12730`. Through the writer on copies of `lz4.img` (2026-12-13, the
reference in the `bcachefs-oracle:1.39.7` container), each change printed the
mismatch with the counter as written after "got": one extent of 64 sectors
added to all three words (`got 502 12794 12794`), and 1, 64 and 64 added to each
word alone (`got 502 12730 12730`, `got 501 12794 12730`, `got 501 12730
12794`). This crate's checker on `main` called all four clean, and now reports
`accounting_mismatch` naming the same numbers. Every fixture still checks clean,
including `lz4`, `gzip`, `zstd`, `bgcompress` and `kernel`.

Not measured: an extent with more than one pointer, and a compressed indirect
extent in the reflink btree. Where the filesystem holds either, no compression
counter is judged. Like the other allocation figures, the counters are judged
only on a filesystem shut down cleanly. No GPL source was read.

## A set key with a value in the dirents btree (#775)

Differential [run 46765366924](https://github.com/antimatter-studios/rust-fs-bcachefs/actions/runs/46765366924)
changed the dirent at `4096:3547634960574669611:4294967293` of `kernel-rootsnap.img`
(seed 1663113) into a `set` key, keeping its 16-byte value, and committed it
through the writer's raw `insert`. This crate called the image clean. The
reference checker 1.39.7 exits 9, prints "invalid bkey in btree_node
btree=dirents ... type set" and "incorrect value size (16 != 0), deleting", and
counts `bkey_val_size_nonzero`. The checker now reports a `set` key with a value
in dirents by that name. `tests/check_oracle.rs` repeats the change on
`kernel.img` in the guest, and a control with the value removed, which neither
checker may call a value-size problem. Other btrees were not probed for this
rule, so they are not judged. No GPL source was read.
## Four key fields from the nightly differential runs (#700)

Each is a verdict the reference checker 1.39.7 printed in a nightly run; no GPL
source was read. `tests/check_oracle.rs` repeats each change in the guest and
requires both checkers to agree.

- reconcile_work_phys, run 41633956585, `kernel.img` seed 1660868: a size on a
  `set` key is deleted as "size != 0" (`bkey_size_nonzero`, #568).
- accounting, run 41447579088, `kernel.img` seeds 1660769 and 1660782: a
  nonzero snapshot field on a compression or per-snapshot key is "junk at end of
  accounting key" (`accounting_key_junk_at_end`, #569).
- accounting, run 42819634457, `kernel-rootsnap.img` seed 1661366: a key changed
  into a `set` key, keeping its 24-byte value, is deleted as "incorrect value
  size (24 != 0)" (`bkey_val_size_nonzero`, #623).
- accounting, run 42475842401, `default.img` seed 1661217: a re-stamped node
  holding a key of type 50 is clean to the reference (#615). Only this btree and
  type are accepted; no meaning is inferred.

## A metadata bucket's data type (#576)

Seen on a copy of `default.img` with the third superblock copy's layout offset
moved down by 64 sectors in every copy, each re-stamped. The reference checker
1.39.7 exited 9 and printed "bucket 0:2015 gen 0 has wrong data_type: got free,
should be sb" for the bucket the copy moved into, which had no alloc key (S3,
black box). No GPL source was read.

The checker therefore requires an alloc key of data type sb, journal or btree
for each bucket the superblock copies, the journal or a btree node hold, under
the conditions of "A bucket's sector counters". `tests/check_oracle.rs` changes
and removes the key of one bucket of each type in the guest and requires the
reference to print the same line this checker does.

## Three more accounting and backpointer findings (#741)

Observed in the reference checker's own printed output, nightly differential
runs 45837218401 and 46013685297 (reference 1.39.7, S3):

- A second backpointer at offset 1 of an extent's sector, in a bucket whose
  backpointers then exceed its dirty sectors, is reported as "backpointer
  doesn't match extent it points to", and the reference wants it at the
  extent's own position (default.img and block4k.img seed 1662678). This
  crate reports one only where every extent claim on that sector has an
  observed offset.
- A btree's own accounting key is judged for btrees other than logged_ops:
  "accounting mismatch for btree btree=dirents: got 320 1 1 should be 320 5
  1" (kernel-rootsnap.img seed 1662718), and, with the key's type changed,
  "btree btree=snapshot_trees: got 0 0 0 should be 64 1 0" (seed 1662737).
  A btree with no key at all is judged for logged_ops and snapshot_trees
  only; whether every btree with a root must have one is an open question.
- A per-snapshot counter over two inline_data keys has no data sectors:
  "got 2 112 4654105073906763887 should be 2 112 0" (seed 1662646). This
  crate wants 0 only where every counted key is inline_data or dirent. What
  the other key types count is an open question.

## A stripe refcount names a stripe bucket (#880)

Nightly run 49685366845 changed one word of `kernel.img`'s alloc key at
`0:90:0`, a need_discard bucket, and the reference lister printed its
`stripe_refcount` as 1356005818. The reference checker refused the key as
`alloc_key_data_type_bad`, and this checker called the image clean.

The guest test `both_checkers_agree_on_a_stripe_refcount_for_each_data_type`
changed only value bytes 40..44 (word 5's low half, the stripe refcount the
lister names) to 1. It did this on the first alloc_v4 key of each data type
in `default`, `kernel` and `aged`. The unchanged copies are clean to both
checkers. Focused run 49764380864
(S3): all fifteen changed keys were refused with exit 9 and
`alloc_key_data_type_bad`, each printing "invalid data type (got D should be
7)" for D = 1 (sb), 2 (journal), 3 (btree), 4 (user) and 9 (need_discard).

A later fixture set gave `aged` a free bucket (data type 0). The whole
guest run 49939799208 (#901) set its stripe refcount (`0:101:0`) to 1, and
the reference refused it with exit 9 and `alloc_key_data_type_bad`, printing
"invalid data type (got 0 should be 7)"; this checker reported nothing.

The checker therefore names `alloc_key_data_type_bad` for a nonzero stripe
refcount on those six data types: 0 (free), 1, 2, 3, 4 and 9. **Open
question:** the reference's own words name 7 as the required type, but no
run has set a refcount on a key of any other data type, or a zero refcount
on a type-7 key. Neither is judged.

## A key version past the recorded maximum (#624)

Nightly run 42819634457 left an inline_data key of `kernel-written.img` at
version 2^46. The reference printed "key version number higher than recorded
0" (`bkey_version_in_future`, exit 12), and this checker called the image
clean.

**Where the maximum is recorded.** S1 11.2 lists journal entry type `usage`,
fifth in its list and so type 5 by the list's order, as "Maximum key version
for encryption nonce derivation". S1 9.2.5 says accounting versions derive
from journal position. S4: every fixture's clean section carries one type-5
entry. Its header's third byte is 2, and its body is one u64. It is 0 on
`default`, `aged`, `kernel`, `kernel-written` and `zstd`. It is 541 on
`encrypted`, whose largest extent version is 541; 131114 on
`encrypted-compressed` (largest 65578); and 66109 on `encrypted-wide-macs`
(largest 573). Accounting keys carry nonzero versions on every fixture, and
no other btree's keys do.

**What the reference does.** The guest test
`both_checkers_agree_on_a_key_version_past_the_recorded_maximum` raised one
key's version by 1 and by 2^46 in extents, inodes, dirents and alloc
(neither fixture has an xattrs key), and in accounting, on `default` and
`kernel-written`. Focused run 49766378968 (S3): every non-accounting change
drew "check_allocations...key version number higher than recorded 0" and
exit 12, sixteen of sixteen. Both accounting changes were clean.

Differential dispatch run 52785317742 (#1014) mutated a re-stamped `lz4.img`
node (seed 59) so one extent key had `version_hi = 0xfffffffe` and
`version_lo = 0`, while the recorded maximum was 0. The reference exited 0
(clean), and this checker named `bkey_version_in_future`. Black-box checks
with reference 1.40.2 on copies of the same `lz4.img` (node at byte
3342336, key at `2147483914:1:U32_MAX`, recorded maximum 0): `version_hi = 1,
version_lo = 0` exited 0 (clean); `version_hi = 0xfffffffe, version_lo = 0`
exited 0 (clean); `version_hi = 0, version_lo = 1` exited 4 with
"check_allocations...key version number higher than recorded 0"; `version_hi
= 1, version_lo = 1` exited 4 with the same finding; `version_hi = 0,
version_lo = 542` exited 4. So the reference compares only the low 64 bits
(`version_lo`) with the recorded maximum and ignores `version_hi`.

**What the checker does.** On a cleanly shut down image it names
`bkey_version_in_future` for a key outside accounting whose `version_lo`
exceeds the clean section's recorded maximum; `version_hi` is not compared.
**Open question:** after an unclean shutdown the maximum is in the journal.
No run has measured that, so such an image is not judged.

## An lru entry under another id (#451)

Seed-0 run 49668891235 still met `check_lrus...incorrect lru entry: lru
fragmentation, expected id # time #` three times. The differential generator
inserts its changed key without deleting the original, so `default.img` seed
9 held bucket 346's fragmentation entry *and* a copy at `U64_MAX:346:0`. The
reference refused the image, and this checker called it clean.

The guest test `both_checkers_agree_on_an_extra_lru_entry_under_another_id`
added that copy at the same time, under ids 0, 1, 2, 3, 0x1fff, 0x2001,
0x4000, 0x6000, 0x8000, 0xe000 and 0xffff (an lru key's id is its inode
field's top 16 bits and its time the low 48; fragmentation is id 8192). It
did this beside the first fragmentation entry of `default` (bucket 345) and
`aged` (bucket 108). Focused run 49764993579 (S3): the reference exited 9 on
all 22 images. Under every id but 0xffff it printed "incorrect lru entry: lru
read, expected id 0 time 0". Under 0xffff it printed "lru fragmentation,
expected id 8192 time T", with the bucket's own entry's time. This checker
had named only the 0x2001 copy, the one inside the fragmentation id's range.

The checker now names `incorrect_lru_entry` for any lru `set` key for a
partly filled user or btree bucket other than the bucket's fragmentation
entry. Lru entries for buckets that are not partly filled, outside the
fragmentation range, are not judged: no run has measured them.

Nightly run 52306230769 (2026-12-28, reference 1.40.2+git20261228061604)
added an lru key whose inode field was changed to 0 on `default` and `lz4`
seed 1665272, beside the bucket's fragmentation entry, and the reference was
clean. An entry at id 0 time 0 is the read lru entry the reference expects
("expected id 0 time 0"), so it is not an entry under another id: the checker
now leaves inode 0 unjudged there.

## A backpointer's reconcile_phys (#449)

The reference prints a backpointer's `reconcile_phys` and refuses a value
other than `none` when nothing waits on it: "backpointer reconcile phys
should be none, is pending" (`default.img` seed 40, seed-0 run 49668891235),
and "... is normal" (`lz4.img` seed 1660723, nightly 41447579088). In both,
this checker called the image clean. The format notes had left a
backpointer's value bytes 3..8 unnamed.

The guest test `both_checkers_agree_on_a_backpointer_reconcile_phys_bit` set
one bit at a time in bytes 3..8 of the first user-data backpointer
(`0:390070272:0`) of `default` and of `lz4`, neither of which holds a key in
any reconcile btree. Focused run 49765253434 (S3): bit 0 of byte 4 drew "...
should be none, is hipri", and bit 1 drew "... is normal", each with exit 9
and on both fixtures. All 76 other bits were clean to the reference and to
this checker.

So `reconcile_phys` is the low two bits of byte 4, with 1 printed `hipri`
and 2 `normal`; the nightlies' `pending` is presumably 3, which no run has
isolated. The checker names `backpointer_reconcile_phys_wrong` for a
nonzero field when every reconcile btree (reconcile_work, reconcile_hipri,
reconcile_pending, reconcile_scan, reconcile_work_phys and
reconcile_hipri_phys) is empty. **Open question:** when work does wait,
which values the reference accepts. No run has measured it, so such an image
is not judged.

## An i_size whose rounding wraps (#570)

Two differential cases left an inode with `i_size` 2^64 - 1 and an extent at
its start. In each, the reference printed "extent type past end of inode ...,
i_size 18446744073709551615", and this checker called the image clean:
`lz4.img` seed 1660730 (nightly 41447579088) and `kernel-written.img` seed 19
(seed-0 run 49668891235).

The guest test `both_checkers_agree_on_an_extent_under_an_i_size_near_the_top`
set the `i_size` of the first extent's inode on `default` and
`kernel-written` (a 64-sector extent at its file's start in both) to 2^64
minus 1, 2, 511, 512, 513, 4096 and 4097, and to 2^63 and 2^62. Focused run
49767446516 (S3): the reference printed the finding with exit 9 for 2^64
minus 1, 2 and 511, and called every smaller size clean. On both fixtures the
boundary falls between 2^64 - 511 and 2^64 - 512. That is exactly where
adding 511 to the size in 64 bits wraps, so the size in sectors comes out as
0.

The checker now rounds the same way, `(i_size + 511) mod 2^64` divided by
512, where it had rounded without wrapping. Below 2^64 - 511 the two agree.

## Backpointer changes the reference does not look at (#428, #574)

#428 recorded four changes to a user-data backpointer that this checker
reports and the reference checker passes: level 3, level 4, btree id 200,
and the key moved to a nonzero low 16 bits of its position. #574's
black-box rule ("A backpointer's generation and its bucket's total") says the
reference compares a bucket's backpointers only when their total disagrees
with the alloc key's `dirty_sectors`.

To make the reference look, the guest test
`both_checkers_verdicts_on_the_backpointer_changes_only_this_one_reports`
also raised that bucket's `dirty_sectors` by one, on `default` (bucket 325)
and `block4k` (bucket 332). Focused run 49767880530 (S3): the reference
exited 9 on each such image, and its only finding was "bucket 0:N gen 0 data
type user has wrong dirty_sectors: got 65, should be 64, fixing", printed
from its allocation pass. Its backpointer passes then named nothing, for
every change and for the control that changed `dirty_sectors` alone. Without
the raised count it exited 0. This checker reported every change both ways.

So the allocation pass corrects the total before backpointers are compared,
and this way of unbalancing a bucket does not reach them. The run is no
evidence that the reference is wrong, and none that the changes are valid.
**Open question:** which side is right for these four changes. The
checker's rules are unchanged, and no baseline line is added.

## The reference formatter 1.40.2 aborts on lz4 compression (#897)

Observed in the fixtures job of CI run 49810279916 (job 153466350110) on #875
at 38251f6: the reference formatter 1.40.2, run as
`format -q --compression=lz4 --source=<tree> <image>` on a fresh 64 MiB image,
printed the following and exited 134 (S3, black box; no GPL source was read):

    compression opt lz4 set but not marked in superblock, fixing

    thread 'events_unbound/0' (17571) panicked at fs/data/compress.rs:546:57:
    bcachefs_kernel::util::mempool::Mempool<bcachefs_kernel::data::compress::Compress> used before it was made
    note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

    bcachefs: fatal SIGABRT

The same abort was seen for `--background_compression=lz4`, under 1.40.1 and
1.40.2 (#874). The reference formatter 1.39.7 formatted both sets cleanly.
The `lz4` and `bgcompress` fixture sets stay as they are; neither is skipped
or dropped.

Snapshot `1.40.2+git20261222064108.bb3d65943e74` of the same repository does
not abort. Measured 2026-12-22 in a Debian 13 container, on a source tree of
1 MiB of zeros, `seq 1 200000` and a two-letter file: `format --source` with
`--compression=lz4`, `gzip`, `zstd`, `--background_compression=lz4` and no
option all exited 0, and `fsck -n` exited 0 on each image. The reference lister
shows 8 extents `compress lz4` in the lz4 image and 11 `compress gzip` in the
gzip one. So the reference is the newest version across the release and the
snapshot suite.

Two more things the newest reference printed or did, black box, 2026-12-22:

- Its FUSE mount refuses a kernel older than Linux 6.7 ("FUSE mounts need
  io_uring with IORING_OP_FUTEX_WAIT", CI run 51074583134), so the guest is the
  harness's Debian 13, kernel 6.12.
- Asked for a sealed image's superblock with no terminal, it runs
  `systemd-ask-password --timeout=0` where that is installed, and waits. Where
  it is not, it exits 1 with "error reading passphrase: nothing on stdin to
  answer, and no systemd password agent". The oracle chroot has no systemd.

## The reconcile fixture's fsyncs were rewritten (#874, #891, 2026-12-23)

The first version of this fix was dropped, because its author had seen the
diff of a pull request whose author had read GPL source. An agent that had seen
neither that diff nor the dropped fix wrote the present one from the failing
test `tests/scripts/reconcile-fixture-fsyncs-before-the-kill.sh`,
`scripts/guest-age.py`, and black-box counts of the images that held all four
files after the reference's FUSE mount was killed: 3 of 5 with `sync`, 3 of 5
with `sync` and two seconds more, 9 of 9 with an fsync of each file (S8).

## The reconcile fixture verifies its staged files after replay (#872, #858, 2026-12-29)

The owner ruled on 2026-12-29 that all GPL-tainted work is deleted and redone by a clean-room agent; the exposed #881 branch and its artifacts were removed. This redo was written without reading GPL source, from the issue descriptions and comments for #872, #858 and #891 (black-box observations of images and reference tool output), on-disk bytes, and the fixture scripts and guards.

The set writes `/file0` to `/file3` (4,000 deterministic records, 176,000 bytes each) through the reference mount and fsyncs each before killing it (the measurement recorded above). After the reference checker replays the journal, the set now mounts the image read-only with the reference implementation and requires each of `/file0` to `/file3` to exist with exactly the staged 176,000 bytes, naming the file otherwise, before copying the image. The earlier images #872 measured held extents for three inodes only (their raw bytes held no `file3`, journal included), and one image stopped `/file2` at sector 336 (172,032 bytes) where the reference lister showed the missing last 8-sector extent; the queued-work key checks and clean `fsck -n` check stay as they were.

## The newest reference marks an idle mount clean (#962, 2026-12-23)

Measured black box (S8) with `1.40.2+git20261223145341.b25ace8dde4f`, in a
Debian 13 container on x86_64: eight files are written and fsynced through the
FUSE mount of an encrypted image (`journal_reclaim_delay=60000`), then the
daemon is killed after a wait. Two images per case; `Clean` is the superblock
printer's, the keys are the journal lister's `list_journal -d`.

| between the last fsync and the kill | `Clean` | keys to replay |
|---|---|---|
| idle 0.25 s | 0, 0 | 32, 20 |
| idle 1 s | 0, 0 | 0, 20 |
| idle 1.5 s, 2 s or 4 s | 1 in all six | none |
| `sync -f`, then no wait | 0, 0 | 20, 20 |
| `sync -f`, then 2 s | 1, 1 | none |
| 2 s of reading the whole tree | 1, 1 | none |
| 2 s or 4 s of one small fsynced write every 50 ms | 0 in all four | 4 to 11 |
| no wait, image copied from the stopped daemon | 0, 0 | 21, 21 |

So a mount that writes nothing is marked clean between 1 and 1.5 seconds after
its last write here, and reading it does not count as use. That the mark is
made by a timer inside the reference is inferred. The `encrypted-unclean` set
waited two seconds and listed the tree, so its image was clean. It now copies
the image from the stopped daemon, straight after the last fsync.


## The newest reference's format version 1.40 (#956, #960, #963, #969, 2026-12-24)

Black-box observations against `1.40.2+git20261223211012.3841dcfc735c` made in
the harness guest and recorded in the artifacts of run 51430467398:

- The formatter and the checker accept incompatible version 1.40 in use
  (`inline_data_csum`); the checker now allows up to 1.40 and counts key type
  40, `inline_data_v2`, as inline data. Both inline forms are accepted by the
  reader; type 17 is the 1.39 form and type 40 the 1.40 form. The writer
  still writes type 17, and `tests/oracle_refused_local.rs` plants and judges
  one so type 17 coverage stays after the reference stopped writing it.
- A never-started superblock with minimum version 0.9 is reported by the
  newest reference, so the minimum floor for both started and never-started
  images is 0.14. Version rows in the tables are relative to the image's own
  version and minimum.
- The newest formatter leaves no `bucket_gens` or `need_discard` key on
  `default`, `lz4` or `write-study/base` (0 of each), while `aged` holds 1 and
  24, `kernel` 1 and 4 and `kernel-rootsnap` 1 and 2. An image with no
  `bucket_gens` key is accepted clean by the reference, so it is complete;
  the five alloc oracle tests take their key from `aged`.
- The newest mount sets all five per-inode `bcachefs.*` options (observable in
  `write-study/options.inodes.txt` as `has_inode_opts`), while the offline key
  editor still refuses `bi_compression`, now saying `InodeUnpacked has no field
  'bi_compression'` with exit 1. The oracle compares every option field of the
  options image with the lister and requires that exit 1.
- The lister prints inode flag bits 0..24 only; bits 24..31 hold the number of
  varint fields that follow and are checked against the decoder.
- Reference 1.40.x exits 1 where 1.39.7 exited 9 when its checker finds and
  handles errors; the printed finding is the same and `fsck -n` leaves the
  image bytes unchanged (#909, measured 2026-12-22 with
  `1.40.2+git20261222064108.bb3d65943e74`). #920 measured exit 1 on the
  oversized alloc keys too. The owner ruled on 2026-12-29 to expect the
  current upstream exit status, 1, in the three accounting focused guest
  tests; the reference is resolved at run time and never pinned.
- The newest reference words an `nr_inodes` accounting key with no counters
  as `accounting key with 0 counters, should be 1`, where 1.39.7 called it
  `bad val size (0 < 8)` (focused run 52430786975 with
  `1.40.2+git20261228192254.74ba3a8b169b`). The focused guest test expects
  the newest wording and this checker's `accounting_key_counters_bad`.
- Under reference `1.40.2+git20261229203156.44e3d2be544f` (PR #877 complete
  guest run 52661392489) key type 40, `inline_data_v2`, is refused by the
  reference in every btree except extents, where it is accepted like type 17;
  the checker now allows type 40 only in extents. The same run measured: the
  formatter's minimum device is 32 MiB (`too small (16777216 bytes, min
  33554432)`), so the smaller-devices test uses 32 MiB instead of 16 MiB; the
  1.40 `write-study/base.img` has 64 KiB journal buckets, so the three
  one-entry journal refusal tests size their files from the image's own bucket
  size; the reference now prints `data_checksum none != crc32c` / `crc64` for
  the extent checksum tests and `old version in snapshot 4294967295 of a
  subvolume root has bi_subvol 0` for `bi_subvol=0`; and under the owner's
  2026-12-29 ruling to follow the current upstream exit status, the remaining
  guest tests that asserted 9 assert 1 (5 where the reference prints
  `still has errors`), with 5 allowed through the reference fault filter.

## Reference 1.40 no longer wraps an i_size near 2^64 when rounding (#978)

Black-box observation against the newest reference
`1.40.2+git20261229203156.44e3d2be544f` in the complete guest suite of run
52690561203 (job 163066129824, head `29fa119`, live `vm.log`): the test
`both_checkers_agree_on_an_extent_under_an_i_size_near_the_top` set the
first extent's inode size on `default` and `kernel-written` to 2^64-1, -2,
-511, -512, -513, -4096, -4097, 2^63 and 2^62. The reference exited 0 and
printed "extent type past end of inode" for none of the 18 cases, where
1.39.7 printed it for the three largest sizes and this checker still did.
The checker now rounds `(i_size + 511) >> 9` in 128 bits and the test expects
the reference to print the finding zero times, exactly as measured.

## Reference 1.40's fixture geometry and progress lines (#978)

Black-box observation against reference
`1.40.2+git20261229203156.44e3d2be544f`, complete guest suite of run
52690561203 (job 163066129824, head `29fa119`, live `vm.log`):

- On the reference's own `default.img` and `block4k.img`, every btree root is
  level 0, INODES included; `kernel-rootsnap.img` holds its INODES root at
  level 1. The `kernel-rootsnap.img` XATTRS leaf btree-node backpointer
  targets `4611686018427387903:U64_MAX:U32_MAX`, the first quarter of the key
  space. The fixture-geometry tests therefore take their interior inodes root
  and leaf children from `kernel-rootsnap.img` and locate that backpointer by
  the measured target `(1<<62)-1:U64_MAX:U32_MAX`.
- While `check_extents_to_backpointers` runs on `block4k.img`, the reference
  prints the progress line
  `check_extents_to_backpointers...scanning for missing backpointers in 0/1024
  buckets, 2 buckets with no backpointers` even when it reports no error; the
  backpointer-changes test records reference findings and ignores this
  progress line. Its exit status and verdicts (0 with balanced totals, 1 with
  `alloc_key_dirty_sectors_wrong` when the totals disagree) are unchanged.

## Which subvolume root inode owns bi_subvol (#834, #978)

Black-box observation against reference `1.40.2` on the 1.40 fixtures
(`default`, `aged`, `kernel`, `kernel-rootsnap`) with this crate's writer
changing only subvolume 1's root inode:

- Subvolume 1's entry names its root inode and its own snapshot (for
  `kernel-rootsnap`, inode 4096 at snapshot 4294967293). Setting that key's
  `bi_subvol` to 0, 2 or 4000 makes the reference exit 1 and print
  `subvol root 4096:<snapshot> has wrong bi_subvol field: got <value>, should
  be 1` and count `subvol_root_wrong_bi_subvol`; this checker reports
  `subvol_root_wrong_bi_subvol` for all twelve cases.
- `kernel-rootsnap` also holds an ancestor version of the same root inode at
  snapshot 4294967295. Changing that key instead is the old-version case: the
  reference prints `old version in snapshot 4294967295 of a subvolume root has
  bi_subvol 0` and counts `inode_snapshot_subvol_root_mismatch` only when
  `bi_subvol` is 0; it accepts 2 and leaves the 4000 value to its
  `accounting_mismatch` finding. The earlier #1004 wording expectation came
  from mutating that ancestor key; the oracle test now changes the subvolume's
  own root inode and expects `has wrong bi_subvol field` for every value.
