//! Shared helpers for the oracle tier: where the fixtures are, and readers
//! for what the reference tools recorded about each one.
//!
//! A fixture that is not there FAILS the test, naming `chore fixtures`.
//! Nothing skips: a skipped oracle reads exactly like a passing one.
#![allow(dead_code)]

#[cfg(feature = "write")]
pub mod alloc_v4;
#[cfg(feature = "write")]
pub mod backpointer;
#[cfg(feature = "write")]
pub mod bucket_counters;
#[cfg(feature = "write")]
pub mod bucket_types;
#[cfg(feature = "write")]
pub mod freespace;
pub mod journal_length;
#[cfg(feature = "write")]
pub mod key_field_bytes;
#[cfg(feature = "write")]
pub mod measured_keys;
pub mod never_started;
pub mod node_records;
#[cfg(feature = "write")]
pub mod node_splits;
#[cfg(feature = "write")]
pub mod nr_inodes;
pub mod plant;
pub mod reference_runs;
#[cfg(feature = "write")]
pub mod replicas_accounting;
pub mod started_superblock;
#[cfg(feature = "write")]
pub mod stripe_refcount;
pub mod subvolume_dirent;
#[cfg(feature = "write")]
pub mod subvolume_states;
pub mod superblock_copy;
pub mod superblock_field;
#[cfg(feature = "write")]
pub mod writer_superblock;

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Every clean fixture set scripts/guest-build-fixtures.sh builds: eight
/// the reference formatter populated, and `aged`, which the reference
/// implementation mounted and aged (scripts/guest-age.py).
pub const SETS: &[&str] = &[
    "default", "lz4", "zstd", "gzip", "nocsum", "xxhash", "crc64", "block4k", "aged",
];

pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".vm-share/fixtures")
}

/// SIGKILL every process in `child`'s group, which `child` must lead (started
/// with `process_group(0)`) and which must not have been waited for yet.
///
/// A program run under `timeout` needs this: SIGKILL sent to `timeout` alone
/// cannot be forwarded, and leaves the program running with no deadline (#929).
pub fn kill_process_group(child: &std::process::Child) {
    // SAFETY: a plain signal; the unreaped child keeps its process id, and so
    // its group's, from being reused.
    unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
}

/// Path of a fixture file, failing the test when it is absent.
pub fn fixture(name: &str) -> PathBuf {
    let p = fixtures_dir().join(name);
    assert!(
        p.exists(),
        "{} is missing: build the fixtures with `chore fixtures` (the reference tools run in the harness VM)",
        p.display()
    );
    p
}

/// Copy an image, leaving its zero blocks as holes; a plain file copy writes
/// them. A fixture is mostly zeros, and in the guest every block a
/// copy writes stays in the disposable overlay on the host after the copy is
/// deleted: full copies filled a runner's disk and stopped the guest (#504).
pub fn copy_sparse(src: impl AsRef<std::path::Path>, dst: impl AsRef<std::path::Path>) {
    use std::io::{Read, Seek, SeekFrom, Write};
    const BLOCK: usize = 4096;
    const BLOCKS_READ_AT_ONCE: usize = 256;

    let (src, dst) = (src.as_ref(), dst.as_ref());
    let mut from =
        std::fs::File::open(src).unwrap_or_else(|e| panic!("cannot open {}: {e}", src.display()));
    let mut to = std::fs::File::create(dst)
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", dst.display()));
    let len = from.metadata().unwrap().len();

    let mut buf = vec![0u8; BLOCK * BLOCKS_READ_AT_ONCE];
    for (start, end) in data_ranges(&from, len) {
        let mut at = start;
        from.seek(SeekFrom::Start(at)).unwrap();
        while at < end {
            let want = usize::try_from((end - at).min(buf.len() as u64)).unwrap();
            from.read_exact(&mut buf[..want]).unwrap();
            for (i, block) in buf[..want].chunks(BLOCK).enumerate() {
                if block.iter().any(|&byte| byte != 0) {
                    to.seek(SeekFrom::Start(at + (i * BLOCK) as u64)).unwrap();
                    to.write_all(block).unwrap();
                }
            }
            at += want as u64;
        }
    }
    // Last, not first: APFS allocates the space a file is extended by, and only
    // what a seek past the end skips is a hole.
    to.set_len(len).unwrap();
}

/// The byte ranges of `file` that hold data, from `SEEK_DATA` and
/// `SEEK_HOLE`, so a copy reads a fixture's few MiB of data and not its tens
/// or hundreds of MiB of holes: in the guest every byte read crosses virtiofs
/// and the host's page cache, inside the job's memory (#759). Ranges start
/// and end on block boundaries as the filesystem reports them, so the copy's
/// zero-block test still runs inside each one. A filesystem that cannot say
/// (`EINVAL`, `ENOTSUP`) gets the whole file as one range, as before.
fn data_ranges(file: &std::fs::File, len: u64) -> Vec<(u64, u64)> {
    use std::os::fd::AsRawFd;
    let fd = file.as_raw_fd();
    let seek = |at: u64, whence| {
        // SAFETY: lseek on a descriptor this function borrows; the offset
        // is not used for I/O here, and the caller seeks before reading.
        let r = unsafe { libc::lseek(fd, at as libc::off_t, whence) };
        if r < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(r as u64)
        }
    };
    let mut ranges = Vec::new();
    let mut at = 0u64;
    while at < len {
        let start = match seek(at, libc::SEEK_DATA) {
            Ok(start) => start,
            // ENXIO: no data at or after `at`.
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => break,
            Err(_) if ranges.is_empty() && at == 0 => return vec![(0, len)],
            Err(e) => panic!("SEEK_DATA at {at}: {e}"),
        };
        if start >= len {
            break;
        }
        let end = seek(start, libc::SEEK_HOLE).map_or(len, |end| end.min(len));
        ranges.push((start, end));
        at = end;
    }
    ranges
}

/// A scratch image opened for writing that does not wait for the disk: every
/// write reaches the file, and `flush` does nothing. Each commit of the writer
/// flushes, and a test that commits thousands of times spent nearly all its
/// time in `fdatasync` on a busy disk: `oracle_failed_write` made 2,495 of
/// them in 400 s for under a second of work, and the oracle job was cancelled
/// in it at 45 minutes (run 46759366938). These tests read the file back on
/// the same machine; none is about surviving a power cut.
pub struct UnsyncedDevice(fs_core::FileDevice);

impl UnsyncedDevice {
    pub fn open_rw(path: impl AsRef<std::path::Path>) -> UnsyncedDevice {
        UnsyncedDevice(fs_core::FileDevice::open_rw(path.as_ref()).unwrap())
    }
}

impl fs_core::BlockRead for UnsyncedDevice {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> fs_core::Result<()> {
        self.0.read_at(offset, buf)
    }

    fn size_bytes(&self) -> u64 {
        self.0.size_bytes()
    }
}

impl fs_core::BlockDevice for UnsyncedDevice {
    fn write_at(&self, offset: u64, buf: &[u8]) -> fs_core::Result<()> {
        self.0.write_at(offset, buf)
    }

    fn flush(&self) -> fs_core::Result<()> {
        Ok(())
    }

    fn is_writable(&self) -> bool {
        self.0.is_writable()
    }

    fn set_len(&self, new_len: u64) -> fs_core::Result<()> {
        self.0.set_len(new_len)
    }
}

/// An image file read and changed in place at byte offsets. A test that
/// damages an image copies the fixture with `copy_sparse` and patches the
/// copy here: only the bytes it reads or writes are ever in memory, never the
/// image, which libtest would otherwise hold once per test running at once.
pub struct ImageFile {
    file: std::fs::File,
    path: PathBuf,
}

impl ImageFile {
    /// The most `read` returns: a structure, never an image.
    pub const READ_LIMIT: usize = 16 << 20;

    /// Open `path` to read and write in place.
    pub fn open(path: impl AsRef<std::path::Path>) -> ImageFile {
        let path = path.as_ref().to_path_buf();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap_or_else(|e| panic!("cannot open {}: {e}", path.display()));
        ImageFile { file, path }
    }

    /// The image's length in bytes.
    pub fn size_bytes(&self) -> u64 {
        self.file.metadata().unwrap().len()
    }

    /// The `len` bytes at `at`, at most `READ_LIMIT`.
    pub fn read(&self, at: u64, len: usize) -> Vec<u8> {
        use std::io::{Read, Seek, SeekFrom};
        assert!(
            len <= Self::READ_LIMIT,
            "{}: a read of {len} bytes is an image, not a structure",
            self.path.display()
        );
        let mut out = vec![0u8; len];
        let mut f = &self.file;
        f.seek(SeekFrom::Start(at)).unwrap();
        f.read_exact(&mut out).unwrap_or_else(|e| {
            panic!("{}: reading {len} bytes at {at}: {e}", self.path.display())
        });
        out
    }

    /// Write `bytes` at `at`, inside the image.
    pub fn write(&self, at: u64, bytes: &[u8]) {
        use std::io::{Seek, SeekFrom, Write};
        assert!(
            at.checked_add(bytes.len() as u64)
                .is_some_and(|end| end <= self.size_bytes()),
            "{}: a write of {} bytes at {at} runs past the end",
            self.path.display(),
            bytes.len()
        );
        let mut f = &self.file;
        f.seek(SeekFrom::Start(at)).unwrap();
        f.write_all(bytes)
            .unwrap_or_else(|e| panic!("{}: writing at {at}: {e}", self.path.display()));
    }

    /// The byte at `at`.
    pub fn byte(&self, at: u64) -> u8 {
        self.read(at, 1)[0]
    }

    /// Flip the bits of `mask` in the byte at `at`.
    pub fn xor(&self, at: u64, mask: u8) {
        self.write(at, &[self.byte(at) ^ mask]);
    }

    /// Read `len` bytes at `at`, change them with `edit`, and write them
    /// back.
    pub fn update(&self, at: u64, len: usize, edit: impl FnOnce(&mut [u8])) {
        let mut b = self.read(at, len);
        edit(&mut b);
        self.write(at, &b);
    }
}

/// Keep an owned sparse snapshot of an image for a later no-write check.
pub fn sparse_snapshot(src: impl AsRef<std::path::Path>, tag: &str) -> ScratchImage {
    let snapshot = ScratchDir::new(tag).into_image("snapshot.img");
    copy_sparse(src, &snapshot);
    snapshot
}

/// Assert two images match while holding at most 2 MiB of image data.
/// On mismatch, report the first differing byte offset.
pub fn assert_files_equal(
    expected: impl AsRef<std::path::Path>,
    actual: impl AsRef<std::path::Path>,
    context: &str,
) {
    use std::io::Read;

    const CHUNK: usize = 1 << 20;
    let (expected, actual) = (expected.as_ref(), actual.as_ref());
    let mut expected_file = std::fs::File::open(expected)
        .unwrap_or_else(|e| panic!("cannot open {}: {e}", expected.display()));
    let mut actual_file = std::fs::File::open(actual)
        .unwrap_or_else(|e| panic!("cannot open {}: {e}", actual.display()));
    let expected_len = expected_file.metadata().unwrap().len();
    let actual_len = actual_file.metadata().unwrap().len();
    assert_eq!(
        expected_len,
        actual_len,
        "{context}: image lengths differ at offset {}",
        expected_len.min(actual_len)
    );

    let mut expected_buf = vec![0; CHUNK];
    let mut actual_buf = vec![0; CHUNK];
    let mut offset = 0u64;
    while offset < expected_len {
        let len = usize::try_from((expected_len - offset).min(CHUNK as u64)).unwrap();
        expected_file.read_exact(&mut expected_buf[..len]).unwrap();
        actual_file.read_exact(&mut actual_buf[..len]).unwrap();
        if expected_buf[..len] != actual_buf[..len] {
            let within = expected_buf[..len]
                .iter()
                .zip(&actual_buf[..len])
                .position(|(left, right)| left != right)
                .unwrap();
            panic!(
                "{context}: first differing byte at offset {}",
                offset + within as u64
            );
        }
        offset += len as u64;
    }
}

/// Hash a file in bounded memory.
pub fn sha256_file(path: impl AsRef<std::path::Path>) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let path = path.as_ref();
    let mut file =
        std::fs::File::open(path).unwrap_or_else(|e| panic!("cannot open {}: {e}", path.display()));
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let len = file.read(&mut buffer).unwrap();
        if len == 0 {
            return hash.finalize().into();
        }
        hash.update(&buffer[..len]);
    }
}

pub fn read_text(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).unwrap()
}

/// The reference superblock printer's report as `key -> value`, for the
/// lines before the device section, with the device section's keys
/// prefixed `dev.`.
pub fn super_report(set: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut prefix = "";
    for line in read_text(&format!("{set}.super.txt")).lines() {
        if line.starts_with("Device 0:") {
            prefix = "dev.";
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            if k.is_empty() {
                continue;
            }
            out.entry(format!("{prefix}{k}"))
                .or_insert_with(|| v.trim().to_string());
        }
    }
    out
}

/// "32.0k" / "512" / "1.00M" -> bytes.
pub fn parse_size(s: &str) -> u64 {
    let s = s.trim();
    let (num, mult) = match s.chars().last() {
        Some('k') => (&s[..s.len() - 1], 1024.0),
        Some('M') => (&s[..s.len() - 1], 1024.0 * 1024.0),
        Some('G') => (&s[..s.len() - 1], 1024.0 * 1024.0 * 1024.0),
        _ => (s, 1.0),
    };
    (num.parse::<f64>().unwrap_or_else(|_| panic!("size {s:?}")) * mult).round() as u64
}

/// The bracketed choice of an option line: "none [crc32c] crc64" -> "crc32c".
pub fn selected(v: &str) -> String {
    if let (Some(a), Some(b)) = (v.find('['), v.find(']')) {
        v[a + 1..b].to_string()
    } else {
        v.trim().to_string()
    }
}

/// One entry of the tree that was fed to the reference formatter.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
    pub kind: String,
    pub mode: u32,
    pub size: Option<u64>,
    pub sha256: Option<String>,
    pub target: Option<String>,
    /// The exact bytes of `path` when the name is not UTF-8, as hex.
    pub path_hex: Option<String>,
    /// The inode number and link count the mount reported (aged sets only).
    pub ino: Option<u64>,
    pub nlink: Option<u32>,
    /// Extended attributes as the mount listed them: `name=hex;...`, sorted
    /// by name (aged sets only, and only where there are any).
    pub xattrs: Option<String>,
}

/// The manifest, read with a hand-rolled scan of the fixed shape
/// guest-build-fixtures.sh writes (one key per line, `indent=1`).
pub fn manifest(set: &str) -> Vec<Entry> {
    let text = read_text(&format!("{set}.json"));
    let mut out = Vec::new();
    let mut cur: Option<Entry> = None;
    for line in text.lines() {
        let t = line.trim().trim_end_matches(',');
        if t == "{" {
            cur = Some(Entry {
                path: String::new(),
                kind: String::new(),
                mode: 0,
                size: None,
                sha256: None,
                target: None,
                path_hex: None,
                ino: None,
                nlink: None,
                xattrs: None,
            });
            continue;
        }
        if t == "}" {
            if let Some(e) = cur.take() {
                if !e.path.is_empty() {
                    out.push(e);
                }
            }
            continue;
        }
        let Some(e) = cur.as_mut() else { continue };
        let Some((k, v)) = t.split_once(": ") else {
            continue;
        };
        let k = k.trim_matches('"');
        let s = v.trim_matches('"').to_string();
        match k {
            "path" => e.path = s,
            "path_hex" => e.path_hex = Some(s),
            "type" => e.kind = s,
            "mode" => e.mode = s.parse().unwrap(),
            "size" => e.size = Some(s.parse().unwrap()),
            "sha256" => e.sha256 = Some(s),
            "target" => e.target = Some(s),
            "ino" => e.ino = Some(s.parse().unwrap()),
            "nlink" => e.nlink = Some(s.parse().unwrap()),
            "xattrs" => e.xattrs = Some(s),
            _ => {}
        }
    }
    assert!(!out.is_empty(), "{set}.json holds no entries");
    out
}

/// A private directory removed on return or unwind. The test runner sets a
/// run-owned root so it can also clean up after an abort or terminated child.
/// Direct cargo invocations fall back to Cargo's target scratch directory.
pub struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    pub fn new(tag: &str) -> ScratchDir {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        assert!(
            !tag.is_empty()
                && tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "scratch tags must be nonempty filename components"
        );
        let root = std::env::var_os("FS_BCACHEFS_TEST_SCRATCH_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")));
        std::fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "rust-fs-bcachefs-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return ScratchDir { path },
                // Never remove an existing path: it may belong to a live test.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create scratch directory {}: {e}", path.display()),
            }
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn join(&self, name: impl AsRef<std::path::Path>) -> PathBuf {
        let name = name.as_ref();
        assert!(
            !name.as_os_str().is_empty()
                && name
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "scratch paths must stay below their owner"
        );
        self.path.join(name)
    }

    /// A private copy of a fixture, inside this directory.
    pub fn copy_fixture(&self, name: &str) -> PathBuf {
        let dst = self.join(name);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        copy_sparse(fixture(name), &dst);
        dst
    }

    /// Transfer the directory's lifetime with a path returned by a helper.
    pub fn into_image(self, name: impl AsRef<std::path::Path>) -> ScratchImage {
        let path = self.join(name);
        ScratchImage { path, _owner: self }
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.path) {
            let message = format!(
                "cannot remove owned scratch directory {}: {e}",
                self.path.display()
            );
            if std::thread::panicking() {
                eprintln!("{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

/// An image path that keeps its containing directory alive in the caller.
pub struct ScratchImage {
    path: PathBuf,
    _owner: ScratchDir,
}

impl ScratchImage {
    pub fn as_path(&self) -> &std::path::Path {
        &self.path
    }
}

impl AsRef<std::path::Path> for ScratchImage {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

impl std::ops::Deref for ScratchImage {
    type Target = std::path::Path;

    fn deref(&self) -> &Self::Target {
        &self.path
    }
}
