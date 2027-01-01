//! `fs.bcachefs`'s write verbs: write (alias put), mkdir, rm, rmdir, mv, ln, chmod, chown,
//! truncate, setfattr, rmfattr, xattr. EXPERIMENTAL: each is one transaction of
//! `fs_bcachefs::write::Writer`, which the tests hold to the reference
//! checker and the reference mount; `--journal` commits it through the
//! journal instead of in place. `xattr` is read-only.

use std::ffi::OsString;
use std::io::{Read, Write};

use super::device::{Device, Target};
use clap::{value_parser, Arg, ArgAction, ArgMatches, Command as Cmd};
use fs_bcachefs::write::{AtomicRefusal, Writer};
use fs_bcachefs::Filesystem;
use fs_core::cli::{CliError, Json, Outcome};

const VERBS: &[&str] = &[
    "write", "mkdir", "rm", "rmdir", "mv", "ln", "chmod", "chown", "truncate", "setfattr",
    "rmfattr", "xattr",
];

fn journal() -> Arg {
    Arg::new("journal")
        .long("journal")
        .help("Commit through the journal: the filesystem is replayed when next opened")
        .action(ArgAction::SetTrue)
}

fn path(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name).value_name("PATH").help(help).required(true)
}

/// The write verbs, added to `fs.bcachefs`'s command.
pub fn subcommands(cmd: Cmd) -> Cmd {
    cmd.subcommand(
        Cmd::new("write")
            .visible_alias("put")
            .about("(experimental) Create or replace a file with stdin, or --from FILE")
            .arg(path("path", "The file to write"))
            .arg(
                Arg::new("from")
                    .long("from")
                    .value_name("FILE")
                    .value_parser(value_parser!(OsString))
                    .help("Read the contents from FILE instead of stdin"),
            )
            .arg(
                Arg::new("at")
                    .long("at")
                    .value_name("BYTES")
                    .value_parser(value_parser!(u64))
                    .help("Write into the existing file starting this many bytes in, truncating nothing"),
            )
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_name("OCTAL")
                    .default_value("644"),
            )
            .arg(journal())
            .arg(
                Arg::new("atomic")
                    .long("atomic")
                    .help("Replace the file in one step: a crash leaves the old file or the new one (implies --journal)")
                    .action(ArgAction::SetTrue),
            )
            .after_help(
                "Examples:\n  printf 'hello\\n' | fs.bcachefs disk.img write /hello.txt\n  fs.bcachefs disk.img write /hello.txt --from hello.txt\n  fs.bcachefs disk.img write /hello.txt --from hello.txt --mode 640 --journal\n  fs.bcachefs disk.img write /hello.txt --from hello.txt --atomic\n  printf 'v2' | fs.bcachefs disk.img write --at 4096 /data.bin\n\nput is an identical alias. --mode sets permissions only when creating a file. Each --journal write is one journal entry; a write that does not fit one journal bucket is refused, and an existing file is left unchanged. Without --atomic an existing file is rewritten in place, and a crash part way through can leave it part old, part new.\n\n--atomic implies --journal. The new contents go into a temporary name beside PATH, then one rename, one journal entry, replaces PATH with them, keeping the old file's mode, owner and extended attributes. The new file's modification and change times are the time of the write, its access and creation times are new too, and inode flags are not carried over. A crash leaves exactly the old file or the new one under PATH; a crash before the rename can leave the temporary name (.fs-bcachefs-atomic-*.partial), mode 0600 and owned by root, which the next --atomic write of PATH removes. --atomic refuses, exit 3, with nothing written, a file with several names (replacing one would leave the others on the old contents), a file whose removal does not fit one journal entry or whose data is reflinked, a file carrying an extended attribute this tool cannot write (or the stage marker itself) or a data option set on the file itself, and a temporary name taken by anything but PATH's own stage.\n\nWith --at the bytes go into a regular file that is there, starting that many bytes in (a position inside the file; --offset stays where the filesystem starts in TARGET). Nothing else in the file changes, and a write past the end grows it, the gap reading back as zeros. Nothing is created and a symlink is never followed. --atomic does not apply to --at.",
            ),
    )
    .subcommand(
        Cmd::new("mkdir")
            .about("(experimental) Create a directory; --parents makes every missing one on the way")
            .arg(
                Arg::new("parents")
                    .short('p')
                    .long("parents")
                    .action(ArgAction::SetTrue)
                    .help("Make every missing directory on the way; one already there is success"),
            )
            .arg(path("path", "The directory to create"))
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_name("OCTAL")
                    .default_value("755"),
            )
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img mkdir /srv\n  fs.bcachefs disk.img mkdir /srv/private --mode 700 --journal\n  fs.bcachefs disk.img mkdir -p /srv/2026/10/22\n\nWith --parents every missing directory on the way to PATH is made, mode 0755, and the report lists those it made: none, and nothing written, when the whole chain is already there. A file, a symlink or a name too long anywhere on the way is refused before the image is opened for writing, so a refused command makes no part of the chain. A symlink is never followed, even one naming a directory."),
    )
    .subcommand(
        Cmd::new("rm")
            .about("(experimental) Remove a file or symlink")
            .arg(path("path", "The name to remove"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img rm /hello.txt\n  fs.bcachefs disk.img rm /srv/link --journal\n\nEach --journal removal is one journal entry. Removing a file whose extents do not fit one journal bucket is refused, and the file is left in place."),
    )
    .subcommand(
        Cmd::new("rmdir")
            .about("(experimental) Remove an empty directory")
            .arg(path("path", "The directory to remove"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img rmdir /srv/empty\n  fs.bcachefs disk.img rmdir /srv/empty --journal"),
    )
    .subcommand(
        Cmd::new("mv")
            .about("(experimental) Rename: FROM to TO, which must not exist")
            .arg(path("from", "The name to move"))
            .arg(path("to", "Its new name"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img mv /hello.txt /srv/hello.txt\n  fs.bcachefs disk.img mv /srv/old /srv/new --journal"),
    )
    .subcommand(
        Cmd::new("ln")
            .about("(experimental) Make a hard link, or with -s a symlink to TARGET")
            .arg(
                Arg::new("symbolic")
                    .short('s')
                    .action(ArgAction::SetTrue)
                    .help("Make a symlink whose target is TARGET, as given"),
            )
            .arg(Arg::new("target").value_name("TARGET").required(true))
            .arg(path("path", "The new name"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img ln /hello.txt /hello-again.txt\n  fs.bcachefs disk.img ln -s hello.txt /hello-link"),
    )
    .subcommand(
        Cmd::new("chmod")
            .about("(experimental) Set permissions")
            .arg(Arg::new("mode").value_name("OCTAL").required(true))
            .arg(path("path", "The path to change"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img chmod 600 /hello.txt\n  fs.bcachefs disk.img chmod 755 /srv --journal"),
    )
    .subcommand(
        Cmd::new("chown")
            .about("(experimental) Set owner and group: UID:GID, UID: or :GID")
            .arg(Arg::new("owner").value_name("UID:GID").required(true))
            .arg(path("path", "The path to change"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img chown 1000:1000 /hello.txt\n  fs.bcachefs disk.img chown :100 /srv"),
    )
    .subcommand(
        Cmd::new("setfattr")
            .about("(experimental) Set an extended attribute (user.* or trusted.*)")
            .arg(Arg::new("name").value_name("NAME").required(true))
            .arg(Arg::new("value").value_name("VALUE").required(true))
            .arg(path("path", "The path to change"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img setfattr user.origin backup /hello.txt\n  fs.bcachefs disk.img setfattr trusted.note kept /srv --journal"),
    )
    .subcommand(
        Cmd::new("rmfattr")
            .about("(experimental) Remove an extended attribute")
            .arg(Arg::new("name").value_name("NAME").required(true))
            .arg(path("path", "The path to change"))
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img rmfattr user.origin /hello.txt\n  fs.bcachefs disk.img rmfattr trusted.note /srv --journal"),
    )
    .subcommand(
        Cmd::new("truncate")
            .about("(experimental) Set a regular file's length, releasing what lies past a shorter one")
            .arg(path("path", "The file to truncate"))
            .arg(
                Arg::new("size")
                    .value_name("SIZE")
                    .help("The new length, a count of bytes")
                    .required(true)
                    .value_parser(value_parser!(u64)),
            )
            .after_help("Examples:\n  fs.bcachefs disk.img truncate /var/log/syslog 0\n  fs.bcachefs disk.img truncate /sparse.img 1073741824\n  fs.bcachefs disk.img truncate --text /notes.txt 4096\n\nA shrink releases the blocks past the new end; a grow reads back as zeros and allocates nothing. Only a regular file that is there is truncated: nothing is created, and a symlink is never followed. A directory, a missing path, a symlink and a name too long are refused before the image is opened for writing."),
    )
    .subcommand(
        Cmd::new("xattr")
            .about("List a path's extended attributes, or read one value's raw bytes")
            .arg(
                Arg::new("path")
                    .value_name("PATH")
                    .required(true)
                    .value_parser(value_parser!(OsString)),
            )
            .arg(
                Arg::new("name")
                    .value_name("NAME")
                    .help("The attribute to read, namespace prefix included (user.capability)")
                    .value_parser(value_parser!(OsString)),
            )
            .arg(
                Arg::new("output")
                    .short('o')
                    .long("output")
                    .value_name("FILE")
                    .value_parser(value_parser!(OsString))
                    .requires("name")
                    .help("Write the named attribute's value here instead of stdout"),
            )
            .after_help("Examples:\n  fs.bcachefs disk.img xattr /data.bin\n  fs.bcachefs disk.img xattr --text /data.bin\n  fs.bcachefs disk.img xattr /data.bin user.capability -o capability.bin\n\nWithout NAME, list each attribute's name, namespace prefix included, and the size of its value, sorted by name bytes; --text lists size, a tab and name. With NAME, write the value's raw bytes, even with --text; an empty value succeeds and a missing attribute fails (exit 1). A symlink's own attributes are read, never its target's. -o writes FILE.partial and renames it, as read does."),
    )
}

/// A writer's error. Too few free buckets is the volume's state refusing the
/// write, exit 4, in the writer's own words (#456); anything else `Unsupported`
/// is what this driver cannot do.
pub(super) fn failed(e: fs_bcachefs::Error) -> CliError {
    let refused = e.is_state_refusal();
    match e {
        fs_bcachefs::Error::Unsupported(m) if refused => CliError::refused_by_state(m),
        fs_bcachefs::Error::Unsupported(m) => CliError::not_implemented(m),
        fs_bcachefs::Error::NotFound(m) => CliError::not_found(format!("not found: {m}")),
        e => CliError::failed(e.to_string()),
    }
}

/// A namespace verb's error: what the volume's state refuses (a name not
/// there, a name already taken, a directory that is not empty, a name that
/// is not a directory where one is needed) is the CLI contract's exit 4,
/// `refused` (EXIT_REFUSED); anything else is [`failed`]'s.
fn state_failed(e: fs_bcachefs::Error) -> CliError {
    if e.is_state_refusal() && !matches!(e, fs_bcachefs::Error::Unsupported(_)) {
        CliError::refused_by_state(e.to_string())
    } else {
        failed(e)
    }
}

/// Reject `.` and `..` components in every CLI path operand: these verbs
/// name an entry to create or modify, so a dot component is a usage error
/// rather than a lexical lookup (the library resolves them lexically, #986).
fn no_dot_components(p: &str) -> Result<(), CliError> {
    if p.split('/').any(|s| s == "." || s == "..") {
        return Err(CliError::usage(format!("{p:?} is not a valid file path")));
    }
    Ok(())
}

/// A path's parent directory, by inode, and its last component.
fn split(target: &Target<'_>, p: &str) -> Result<(u64, Vec<u8>), CliError> {
    no_dot_components(p)?;
    let trimmed = p.trim_end_matches('/');
    let (dir, name) = match trimmed.rfind('/') {
        Some(i) => (&trimmed[..i], &trimmed[i + 1..]),
        None => ("", trimmed),
    };
    if name.is_empty() {
        return Err(CliError::usage(format!("{p:?} names no entry")));
    }
    let fs = Filesystem::open(target.open()?).map_err(failed)?;
    let dir = fs
        .lookup(if dir.is_empty() { "/" } else { dir })
        .map_err(state_failed)?;
    Ok((dir, name.as_bytes().to_vec()))
}

fn lookup(target: &Target<'_>, p: &str) -> Result<u64, CliError> {
    no_dot_components(p)?;
    let fs = Filesystem::open(target.open()?).map_err(failed)?;
    fs.lookup(p).map_err(failed)
}

fn octal(s: &str) -> Result<u32, CliError> {
    u32::from_str_radix(s, 8).map_err(|_| CliError::usage(format!("{s:?} is not an octal mode")))
}

fn writer(dev: Device, journal: bool) -> Result<Writer<Device>, CliError> {
    if journal {
        Writer::open_journalled(dev).map_err(failed)
    } else {
        Writer::open(dev).map_err(failed)
    }
}

/// Resolve and validate through the library's reader before any writable
/// handle is opened. Only a missing final entry is a create; unsupported
/// paths and damaged metadata must retain their own errors.
pub(super) fn write_path(
    target: &Target<'_>,
    p: &str,
    journal: bool,
) -> Result<(u64, Vec<u8>, Option<u64>), CliError> {
    no_dot_components(p)?;
    let (parent, name) = p.rsplit_once('/').unwrap_or(("", p));
    if name.is_empty() || name.len() > 255 {
        return Err(CliError::usage(format!("{p:?} is not a valid file path")));
    }
    // These constructors only read. A read-only device lets the library
    // check its existing capabilities and journal without risking writes.
    writer(target.open()?, journal)?;
    let fs = Filesystem::open(target.open()?).map_err(failed)?;
    if fs.root().snapshot != u32::MAX {
        return Err(CliError::not_implemented(
            "writing a snapshotted root subvolume",
        ));
    }
    let dir = fs
        .lookup(if parent.is_empty() { "/" } else { parent })
        .map_err(failed)?;
    let parent_inode = fs.inode(dir).map_err(failed)?;
    if !parent_inode.is_dir() {
        return Err(CliError::failed(format!("{parent}: not a directory")));
    }
    let existing = match fs.lookup(p) {
        Ok(ino) => Some(ino),
        Err(fs_bcachefs::Error::NotFound(_)) => None,
        Err(e) => return Err(failed(e)),
    };
    let inode = match existing {
        Some(ino) => {
            let inode = fs.inode(ino).map_err(failed)?;
            if !inode.is_file() {
                return Err(CliError::failed(format!("{p}: not a regular file")));
            }
            inode
        }
        None => {
            if parent_inode.is_casefolded()
                || fs_bcachefs::inode::name_hash(
                    parent_inode.hash_type(),
                    parent_inode.hash_seed,
                    name.as_bytes(),
                )
                .is_none()
            {
                return Err(CliError::not_implemented(
                    "creating entries in a casefolded directory or one with an unknown string hash",
                ));
            }
            parent_inode
        }
    };
    let opts = inode.options;
    if opts.data_replicas > 2 {
        return Err(CliError::not_implemented(
            "writing more than one data replica on one device",
        ));
    }
    let checksum = if opts.data_checksum == 0 {
        u64::from(fs.superblock().data_checksum_opt())
    } else {
        opts.data_checksum - 1
    };
    let compression = if opts.compression == 0 {
        u64::from(fs.superblock().compression_opt())
    } else {
        opts.compression - 1
    };
    if checksum > 3 || compression > 3 || (checksum == 0 && compression != 0) {
        return Err(CliError::not_implemented(
            "the file's data checksum or compression",
        ));
    }
    Ok((dir, name.as_bytes().to_vec(), existing))
}

/// `write --atomic`'s refusals (#777), judged through a writer on a
/// read-only device, so a refused write opens nothing for writing.
fn atomic_preflight(target: &Target<'_>, p: &str, dir: u64, name: &[u8]) -> Result<(), CliError> {
    let w = Writer::open_journalled(target.open()?).map_err(failed)?;
    let stage = atomic_stage(name);
    let nothing = "nothing was written";
    match w.atomic_refusal(dir, name, &stage).map_err(failed)? {
        None => Ok(()),
        Some(AtomicRefusal::Names(n)) => Err(CliError::refused(format!(
            "--atomic: {p} has {n} names; replacing one would leave the others on the old contents; {nothing}"
        ))),
        Some(AtomicRefusal::TooBig) => Err(CliError::refused(format!(
            "--atomic: replacing {p} does not fit one journal entry on this image; {nothing}"
        ))),
        Some(AtomicRefusal::Metadata(m)) => Err(CliError::refused(format!(
            "--atomic: {p} carries {m}, which replacing it would lose; {nothing}"
        ))),
        Some(AtomicRefusal::StageTaken) => Err(CliError::refused(format!(
            "--atomic: the temporary name {} beside {p} is taken by an entry this tool did not stage for it; {nothing}",
            String::from_utf8_lossy(&stage)
        ))),
    }
}

/// The temporary name `write --atomic` stages `name` under, in the same
/// directory: fixed for a name, so the next `--atomic` write of it finds and
/// removes a stage a crash left, and short whatever the name's length.
pub(super) fn atomic_stage(name: &[u8]) -> Vec<u8> {
    // FNV-1a, 64 bits: stable across builds, which std's hasher is not.
    let hash = name.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!(".fs-bcachefs-atomic-{hash:016x}.partial").into_bytes()
}

/// A path for messages and reports: lossy, while the bytes are what is resolved.
fn show(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// A report's `path`, with its exact bytes in `path_hex` when it is not UTF-8.
fn path_fields(path: &[u8]) -> Vec<(&'static str, Json)> {
    let mut fields = vec![("path", Json::from(show(path)))];
    if std::str::from_utf8(path).is_err() {
        fields.push((
            "path_hex",
            Json::from(path.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ));
    }
    fields
}

fn os_bytes(s: &OsString) -> &[u8] {
    s.as_encoded_bytes()
}

/// Find `name` in directory `node` by exact stored bytes.
fn child_entry(
    fs: &Filesystem<Device>,
    node: fs_bcachefs::fs::Node,
    name: &[u8],
) -> Result<Option<(u64, u8)>, CliError> {
    for d in fs.readdir_at(node).map_err(state_failed)? {
        if d.name == name {
            return Ok(Some((d.inum, d.d_type)));
        }
    }
    Ok(None)
}

/// Resolve `path` as bytes to an existing regular file, distinguishing the
/// state refusals (missing, not a directory: exit 4) from the driver's own
/// refusals (a directory, a trailing slash, a symlink, a long name: exit 1).
fn regular_for_update(
    fs: &Filesystem<Device>,
    path: &[u8],
) -> Result<(fs_bcachefs::fs::Node, fs_bcachefs::inode::Inode), CliError> {
    let shown = show(path);
    if path.is_empty() {
        return Err(CliError::refused_by_state(format!("{shown:?}: not found")));
    }
    let mut node = fs.root();
    let mut inode = fs.inode_at(node).map_err(state_failed)?;
    for part in path.split(|b| *b == b'/').filter(|p| !p.is_empty()) {
        if !inode.is_dir() {
            return Err(CliError::refused_by_state(format!(
                "{shown}: not a directory"
            )));
        }
        if part.len() > 255 {
            return Err(CliError::failed(format!("{shown}: name too long")));
        }
        if part == b"." {
            continue;
        }
        if part == b".." {
            let raw = fs.inode_raw_at(node).map_err(failed)?;
            let parent = if node.ino == fs_bcachefs::inode::ROOT_INO {
                node.ino
            } else {
                raw.field("dir").unwrap_or(fs_bcachefs::inode::ROOT_INO)
            };
            node = fs_bcachefs::fs::Node {
                ino: parent,
                snapshot: node.snapshot,
            };
            inode = fs.inode_at(node).map_err(state_failed)?;
            continue;
        }
        let Some((inum, d_type)) = child_entry(fs, node, part)? else {
            return Err(CliError::refused_by_state(format!("{shown}: not found")));
        };
        if d_type == 16 {
            return Err(CliError::not_implemented(
                "writing into a subvolume other than the root one",
            ));
        }
        node = fs_bcachefs::fs::Node {
            ino: inum,
            snapshot: node.snapshot,
        };
        inode = fs.inode_at(node).map_err(state_failed)?;
    }
    if inode.is_dir() || path.ends_with(b"/") {
        return Err(CliError::failed(format!("{shown}: is a directory")));
    }
    if inode.is_symlink() {
        let target = fs.read_at(node).map_err(failed)?;
        return Err(CliError::failed(format!(
            "{shown}: a symlink is not followed: name the file it points at ({})",
            show(&target)
        )));
    }
    if !inode.is_file() {
        return Err(CliError::failed(format!("{shown}: not a regular file")));
    }
    if fs.root().snapshot != u32::MAX {
        return Err(CliError::not_implemented(
            "writing a snapshotted root subvolume",
        ));
    }
    let opts = inode.options;
    if opts.data_replicas > 2 {
        return Err(CliError::not_implemented(
            "writing more than one data replica on one device",
        ));
    }
    let checksum = if opts.data_checksum == 0 {
        u64::from(fs.superblock().data_checksum_opt())
    } else {
        opts.data_checksum - 1
    };
    let compression = if opts.compression == 0 {
        u64::from(fs.superblock().compression_opt())
    } else {
        opts.compression - 1
    };
    if checksum > 3 || compression > 3 || (checksum == 0 && compression != 0) {
        return Err(CliError::not_implemented(
            "the file's data checksum or compression",
        ));
    }
    Ok((node, inode))
}

fn check_parent_create(
    fs: &Filesystem<Device>,
    node: fs_bcachefs::fs::Node,
    parent: &fs_bcachefs::inode::Inode,
    shown: &str,
) -> Result<(), CliError> {
    if fs.root().snapshot != u32::MAX {
        return Err(CliError::not_implemented(
            "writing a snapshotted root subvolume",
        ));
    }
    if parent.is_casefolded()
        || fs_bcachefs::inode::name_hash(parent.hash_type(), parent.hash_seed, b"").is_none()
    {
        return Err(CliError::not_implemented(format!(
            "{shown}: creating entries in a casefolded directory or one with an unknown string hash"
        )));
    }
    let opts = parent.options;
    if opts.data_replicas > 2 {
        return Err(CliError::not_implemented(
            "writing more than one data replica on one device",
        ));
    }
    let checksum = if opts.data_checksum == 0 {
        u64::from(fs.superblock().data_checksum_opt())
    } else {
        opts.data_checksum - 1
    };
    let compression = if opts.compression == 0 {
        u64::from(fs.superblock().compression_opt())
    } else {
        opts.compression - 1
    };
    if checksum > 3 || compression > 3 || (checksum == 0 && compression != 0) {
        return Err(CliError::not_implemented(
            "the directory's data checksum or compression",
        ));
    }
    let _ = node;
    Ok(())
}

fn write_value(output: Option<&OsString>, bytes: &[u8]) -> Result<(), CliError> {
    match output {
        None => {
            let mut out = std::io::stdout().lock();
            out.write_all(bytes)
                .map_err(|e| CliError::failed(format!("write: {e}")))?;
            out.flush()
                .map_err(|e| CliError::failed(format!("write: {e}")))
        }
        Some(file) => {
            let dest = std::path::Path::new(file);
            let mut partial = dest.as_os_str().to_owned();
            partial.push(".partial");
            let partial = std::path::PathBuf::from(partial);
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&partial)
                .map_err(|e| CliError::failed(format!("create {}: {e}", partial.display())))?;
            let result = f
                .write_all(bytes)
                .and_then(|()| f.flush())
                .map_err(|e| CliError::failed(format!("write: {e}")));
            drop(f);
            let result = result.and_then(|()| {
                std::fs::rename(&partial, dest)
                    .map_err(|e| CliError::failed(format!("rename to {}: {e}", dest.display())))
            });
            if result.is_err() {
                let _ = std::fs::remove_file(&partial);
            }
            result
        }
    }
}

fn xattr(
    fs: &Filesystem<Device>,
    path: &[u8],
    name: Option<&[u8]>,
    output: Option<&OsString>,
) -> Result<Outcome, CliError> {
    let node = fs.resolve_bytes(path).map_err(failed)?;
    let mut attrs = fs.xattrs_at(node).map_err(failed)?;
    attrs.sort_by(|a, b| a.name.cmp(&b.name));
    if let Some(name) = name {
        let value = attrs
            .into_iter()
            .find(|a| a.name == name)
            .map(|a| a.value)
            .ok_or_else(|| {
                CliError::failed(format!("{}: no attribute {}", show(path), show(name)))
            })?;
        write_value(output, &value)?;
        return Ok(Outcome::done());
    }
    let text: Vec<String> = attrs
        .iter()
        .map(|a| format!("{}\t{}", a.value.len(), show(&a.name)))
        .collect();
    let entries: Vec<Json> = attrs
        .into_iter()
        .map(|a| {
            let mut fields = vec![("name", Json::from(show(&a.name)))];
            if std::str::from_utf8(&a.name).is_err() {
                fields.push((
                    "name_hex",
                    Json::from(
                        a.name
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                    ),
                ));
            }
            fields.push(("size", Json::from(a.value.len() as u64)));
            Json::object(fields)
        })
        .collect();
    Ok(Outcome::report(Json::Arr(entries)).with_text(text.join("\n")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Existing(u64),
    Made(usize),
}

struct Step<'p> {
    parent: Dir,
    name: &'p [u8],
    shown: &'p [u8],
}

/// The directories `mkdir --parents` makes for `path`, in order, after every
/// refusal has been decided on a read-only open.
fn chain<'p>(fs: &Filesystem<Device>, path: &'p [u8]) -> Result<Vec<Step<'p>>, CliError> {
    if path.is_empty() {
        return Err(CliError::refused_by_state("an empty path: not found"));
    }
    let mut parts = Vec::new();
    let mut at = 0usize;
    for part in path.split(|&b| b == b'/') {
        let end = at + part.len();
        if !part.is_empty() {
            parts.push((part, end));
        }
        at = end + 1;
    }
    let mut steps: Vec<Step<'p>> = Vec::new();
    let mut here = Dir::Existing(fs.root().ino);
    for (i, &(name, end)) in parts.iter().enumerate() {
        if name == b"." {
            continue;
        }
        if name == b".." {
            here = match here {
                Dir::Existing(ino) => {
                    let node = fs_bcachefs::fs::Node {
                        ino,
                        snapshot: fs.root().snapshot,
                    };
                    let raw = fs.inode_raw_at(node).map_err(failed)?;
                    let parent = if ino == fs_bcachefs::inode::ROOT_INO {
                        ino
                    } else {
                        raw.field("dir").unwrap_or(fs_bcachefs::inode::ROOT_INO)
                    };
                    Dir::Existing(parent)
                }
                Dir::Made(j) => steps[j].parent,
            };
            continue;
        }
        if name.len() > 255 {
            return Err(CliError::failed(format!(
                "{}: name too long",
                show(&path[..end])
            )));
        }
        let planned = steps
            .iter()
            .position(|step| step.parent == here && step.name == name);
        let existing = match (planned, here) {
            (Some(_), _) | (None, Dir::Made(_)) => None,
            (None, Dir::Existing(dir)) => {
                let node = fs_bcachefs::fs::Node {
                    ino: dir,
                    snapshot: fs.root().snapshot,
                };
                match child_entry(fs, node, name)? {
                    Some((ino, d_type)) => {
                        if d_type == 16 {
                            return Err(CliError::not_implemented(
                                "writing into a subvolume other than the root one",
                            ));
                        }
                        let inode = fs
                            .inode_at(fs_bcachefs::fs::Node {
                                ino,
                                snapshot: node.snapshot,
                            })
                            .map_err(state_failed)?;
                        Some((ino, inode))
                    }
                    None => None,
                }
            }
        };
        here = match (planned, existing) {
            (Some(j), _) => Dir::Made(j),
            (None, Some((ino, inode))) if inode.is_dir() => Dir::Existing(ino),
            (None, Some(_)) if i + 1 == parts.len() => {
                return Err(CliError::refused_by_state(format!(
                    "{}: already exists",
                    show(&path[..end])
                )));
            }
            (None, Some(_)) => {
                return Err(CliError::refused_by_state(format!(
                    "{}: not a directory",
                    show(&path[..end])
                )));
            }
            (None, None) => {
                if let Dir::Existing(dir) = here {
                    let node = fs_bcachefs::fs::Node {
                        ino: dir,
                        snapshot: fs.root().snapshot,
                    };
                    let parent = fs.inode_at(node).map_err(state_failed)?;
                    check_parent_create(fs, node, &parent, &show(&path[..end]))?;
                }
                steps.push(Step {
                    parent: here,
                    name,
                    shown: &path[..end],
                });
                Dir::Made(steps.len() - 1)
            }
        };
    }
    Ok(steps)
}

/// Run a write verb, or `None` when `verb` is not one.
pub fn run(target: &Target<'_>, verb: &str, m: &ArgMatches) -> Option<Result<Outcome, CliError>> {
    if !VERBS.contains(&verb) {
        return None;
    }
    Some(run_verb(target, verb, m))
}

fn run_verb(target: &Target<'_>, verb: &str, m: &ArgMatches) -> Result<Outcome, CliError> {
    let s = |k: &str| m.get_one::<String>(k).cloned().unwrap_or_default();
    let open = || -> Result<Writer<Device>, CliError> {
        let dev = target.open_rw()?;
        if m.get_flag("journal") {
            // Continues a journal an earlier --journal left for replay.
            Writer::open_journalled(dev).map_err(failed)
        } else {
            Writer::open(dev).map_err(failed)
        }
    };
    let mut report = vec![("verb", Json::Str(verb.into()))];
    match verb {
        "write" if m.get_one::<u64>("at").is_some() => {
            if m.get_flag("atomic") {
                return Err(CliError::not_implemented(
                    "--atomic does not apply to --at, which writes in place",
                ));
            }
            if m.get_flag("journal") {
                return Err(CliError::not_implemented(
                    "--journal does not apply to --at, which writes in place",
                ));
            }
            let at = *m.get_one::<u64>("at").expect("checked");
            let path = s("path").into_bytes();
            let mut data = Vec::new();
            match m.get_one::<OsString>("from") {
                Some(f) => {
                    data = std::fs::read(f).map_err(|e| CliError::failed(format!("{f:?}: {e}")))?
                }
                None => {
                    std::io::stdin()
                        .read_to_end(&mut data)
                        .map_err(|e| CliError::failed(e.to_string()))?;
                }
            }
            let fs = Filesystem::open(target.open()?).map_err(failed)?;
            let (_, inode) = regular_for_update(&fs, &path)?;
            if at.checked_add(data.len() as u64).is_none() {
                return Err(CliError::failed(format!(
                    "{}: file too large: a write at {at} of {} bytes overflows",
                    show(&path),
                    data.len()
                )));
            }
            // The writer's own capability and state checks happen on a
            // read-only device, before the image is opened for writing.
            writer(target.open()?, false)?;
            let size = if data.is_empty() {
                inode.size
            } else {
                let mut w = Writer::open(target.open_rw()?).map_err(failed)?;
                w.write_at(inode.ino, at, &data).map_err(failed)?;
                inode.size.max(at + data.len() as u64)
            };
            let mut fields = path_fields(&path);
            fields.push(("at", Json::from(at)));
            fields.push(("bytes", Json::from(data.len() as u64)));
            fields.push(("size", Json::from(size)));
            return Ok(Outcome::report(Json::object(fields)).with_text(format!(
                "wrote {} bytes at {at} into {} ({size} bytes)",
                data.len(),
                show(&path)
            )));
        }
        "write" => {
            let p = s("path");
            let mode = octal(&s("mode"))?;
            if mode > 0o7777 {
                return Err(CliError::usage("mode must be between 0 and 7777 octal"));
            }
            let atomic = m.get_flag("atomic");
            let (dir, name, existing) = write_path(target, &p, atomic || m.get_flag("journal"))?;
            if atomic {
                // Refused before the image is opened for writing (#777).
                atomic_preflight(target, &p, dir, &name)?;
            }
            let mut data = Vec::new();
            match m.get_one::<OsString>("from") {
                Some(f) => {
                    data = std::fs::read(f).map_err(|e| CliError::failed(format!("{f:?}: {e}")))?;
                }
                None => {
                    std::io::stdin()
                        .read_to_end(&mut data)
                        .map_err(|e| CliError::failed(e.to_string()))?;
                }
            }
            if atomic {
                let mut w = Writer::open_journalled(target.open_rw()?).map_err(failed)?;
                let stage = atomic_stage(&name);
                let ino = match w.write_atomically(dir, &name, &stage, &data, mode) {
                    Ok(ino) => ino,
                    Err(e) => {
                        // A writer a failed commit left is not trusted with
                        // the clean-up; a fresh one removes the stage, and
                        // only when it is this name's stage.
                        drop(w);
                        let _ = Writer::open_journalled(target.open_rw()?)
                            .and_then(|mut w| w.remove_atomic_stage(dir, &name, &stage));
                        return Err(failed(e));
                    }
                };
                report.push(("ino", Json::UInt(ino)));
                report.push(("size", Json::UInt(data.len() as u64)));
                report.push(("journal", Json::Bool(true)));
                report.push(("atomic", Json::Bool(true)));
                return Ok(Outcome::report(Json::object(report)));
            }
            let mut w = open()?;
            let ino = match existing {
                Some(ino) => {
                    w.write_file(ino, &data).map_err(failed)?;
                    ino
                }
                None => w.create_file(dir, &name, &data, mode).map_err(failed)?,
            };
            report.push(("ino", Json::UInt(ino)));
            report.push(("size", Json::UInt(data.len() as u64)));
        }
        "mkdir" if m.get_flag("parents") => {
            let path = s("path").into_bytes();
            let mode = octal(&s("mode"))?;
            if mode > 0o7777 {
                return Err(CliError::usage("mode must be between 0 and 7777 octal"));
            }
            let fs = Filesystem::open(target.open()?).map_err(failed)?;
            let steps = chain(&fs, &path)?;
            if !steps.is_empty() {
                writer(target.open()?, m.get_flag("journal"))?;
                let mut w = if m.get_flag("journal") {
                    let dev = target.open_rw()?;
                    Writer::open_journalled(dev).map_err(failed)?
                } else {
                    let dev = target.open_rw()?;
                    Writer::open(dev).map_err(failed)?
                };
                let mut made: Vec<u64> = Vec::with_capacity(steps.len());
                let parent_ino = |step: &Step, made: &[u64]| match step.parent {
                    Dir::Existing(ino) => ino,
                    Dir::Made(i) => made[i],
                };
                for step in &steps {
                    match w.mkdir(parent_ino(step, &made), step.name, mode) {
                        Ok(ino) => made.push(ino),
                        Err(e) => {
                            for pstep in steps[..made.len()].iter().rev() {
                                let _ = w.rmdir(parent_ino(pstep, &made), pstep.name);
                            }
                            return Err(state_failed(e));
                        }
                    }
                }
            }
            let text = if steps.is_empty() {
                format!("{} exists; nothing created", show(&path))
            } else {
                steps
                    .iter()
                    .map(|step| format!("created {}", show(step.shown)))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let created: Vec<Json> = steps
                .iter()
                .map(|step| Json::from(show(step.shown)))
                .collect();
            let mut fields = path_fields(&path);
            fields.push(("created", Json::from(created)));
            return Ok(Outcome::report(Json::object(fields)).with_text(text));
        }
        "mkdir" => {
            let (dir, name) = split(target, &s("path"))?;
            let mode = octal(&s("mode"))?;
            let ino = open()?.mkdir(dir, &name, mode).map_err(state_failed)?;
            report.push(("ino", Json::UInt(ino)));
        }
        "rm" => {
            let (dir, name) = split(target, &s("path"))?;
            open()?.unlink(dir, &name).map_err(state_failed)?;
        }
        "rmdir" => {
            let (dir, name) = split(target, &s("path"))?;
            open()?.rmdir(dir, &name).map_err(state_failed)?;
        }
        "mv" => {
            let (from_dir, from) = split(target, &s("from"))?;
            let (to_dir, to) = split(target, &s("to"))?;
            open()?
                .rename(from_dir, &from, to_dir, &to)
                .map_err(state_failed)?;
        }
        "ln" => {
            let (dir, name) = split(target, &s("path"))?;
            let t = s("target");
            if m.get_flag("symbolic") {
                let ino = open()?
                    .symlink(dir, &name, t.as_bytes())
                    .map_err(state_failed)?;
                report.push(("ino", Json::UInt(ino)));
            } else {
                no_dot_components(&t)?;
                let ino = Filesystem::open(target.open()?)
                    .map_err(failed)?
                    .lookup(&t)
                    .map_err(state_failed)?;
                open()?.link(ino, dir, &name).map_err(state_failed)?;
                report.push(("ino", Json::UInt(ino)));
            }
        }
        "chmod" => {
            let ino = lookup(target, &s("path"))?;
            open()?
                .set_attributes(ino, Some(octal(&s("mode"))?), None, None)
                .map_err(failed)?;
        }
        "chown" => {
            let ino = lookup(target, &s("path"))?;
            let owner = s("owner");
            let (u, g) = owner
                .split_once(':')
                .ok_or_else(|| CliError::usage("owner is UID:GID, UID: or :GID"))?;
            let num = |v: &str| -> Result<Option<u32>, CliError> {
                if v.is_empty() {
                    Ok(None)
                } else {
                    v.parse()
                        .map(Some)
                        .map_err(|_| CliError::usage(format!("{v:?} is not a number")))
                }
            };
            open()?
                .set_attributes(ino, None, num(u)?, num(g)?)
                .map_err(failed)?;
        }
        "truncate" => {
            let path = s("path").into_bytes();
            let size = *m.get_one::<u64>("size").expect("required");
            let fs = Filesystem::open(target.open()?).map_err(failed)?;
            let (_, inode) = regular_for_update(&fs, &path)?;
            writer(target.open()?, false)?;
            let mut w = Writer::open(target.open_rw()?).map_err(failed)?;
            w.truncate(inode.ino, size).map_err(failed)?;
            let mut fields = path_fields(&path);
            fields.push(("size", Json::from(size)));
            return Ok(Outcome::report(Json::object(fields))
                .with_text(format!("{} is {size} bytes", show(&path))));
        }
        "xattr" => {
            let fs = Filesystem::open(target.open()?).map_err(failed)?;
            let path = os_bytes(m.get_one::<OsString>("path").expect("required")).to_vec();
            let name = m.get_one::<OsString>("name").map(|s| os_bytes(s).to_vec());
            return xattr(&fs, &path, name.as_deref(), m.get_one::<OsString>("output"));
        }
        "setfattr" => {
            let ino = lookup(target, &s("path"))?;
            open()?
                .set_xattr(ino, s("name").as_bytes(), s("value").as_bytes())
                .map_err(failed)?;
        }
        "rmfattr" => {
            let ino = lookup(target, &s("path"))?;
            open()?
                .remove_xattr(ino, s("name").as_bytes())
                .map_err(failed)?;
        }
        _ => unreachable!("checked against VERBS"),
    }
    report.push(("journal", Json::Bool(m.get_flag("journal"))));
    Ok(Outcome::report(Json::object(report)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_help_offers_atomic_and_says_what_it_refuses() {
        let mut cmd = subcommands(Cmd::new("fs.bcachefs"));
        let help = cmd
            .find_subcommand_mut("write")
            .expect("write is a verb")
            .render_long_help()
            .to_string();
        assert!(help.contains("--atomic"), "{help}");
        assert!(help.contains("implies --journal"), "{help}");
        assert!(help.contains("several names"), "{help}");
        assert!(help.contains("does not fit one journal entry"), "{help}");
        assert!(help.contains("part old, part new"), "{help}");
    }

    #[test]
    fn an_atomic_stage_is_fixed_for_a_name_and_fits_any_name() {
        let long = vec![b'n'; 255];
        assert_eq!(atomic_stage(b"a"), atomic_stage(b"a"));
        assert_ne!(atomic_stage(b"a"), atomic_stage(b"b"));
        for name in [&b"a"[..], &long] {
            let stage = atomic_stage(name);
            assert!(stage.starts_with(b".fs-bcachefs-atomic-"));
            assert!(stage.ends_with(b".partial"));
            assert_eq!(
                stage.len(),
                ".fs-bcachefs-atomic-".len() + 16 + ".partial".len()
            );
        }
    }
}
