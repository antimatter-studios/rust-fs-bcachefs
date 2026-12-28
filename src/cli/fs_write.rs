//! `fs.bcachefs`'s write verbs: write (alias put), mkdir, rm, rmdir, mv, ln, chmod, chown,
//! setfattr, rmfattr. EXPERIMENTAL: each is one transaction of
//! `fs_bcachefs::write::Writer`, which the tests hold to the reference
//! checker and the reference mount; `--journal` commits it through the
//! journal instead of in place.

use std::ffi::OsString;
use std::io::Read;

use super::device::{Device, Target};
use clap::{value_parser, Arg, ArgAction, ArgMatches, Command as Cmd};
use fs_bcachefs::write::{AtomicRefusal, Writer};
use fs_bcachefs::Filesystem;
use fs_core::cli::{CliError, Json, Outcome};

const VERBS: &[&str] = &[
    "write", "mkdir", "rm", "rmdir", "mv", "ln", "chmod", "chown", "setfattr", "rmfattr",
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
                "Examples:\n  printf 'hello\\n' | fs.bcachefs disk.img write /hello.txt\n  fs.bcachefs disk.img write /hello.txt --from hello.txt\n  fs.bcachefs disk.img write /hello.txt --from hello.txt --mode 640 --journal\n  fs.bcachefs disk.img write /hello.txt --from hello.txt --atomic\n\nput is an identical alias. --mode sets permissions only when creating a file. Each --journal write is one journal entry; a write that does not fit one journal bucket is refused, and an existing file is left unchanged. Without --atomic an existing file is rewritten in place, and a crash part way through can leave it part old, part new.\n\n--atomic implies --journal. The new contents go into a temporary name beside PATH, then one rename, one journal entry, replaces PATH with them, keeping the old file's mode, owner and extended attributes. The new file's modification and change times are the time of the write, its access and creation times are new too, and inode flags are not carried over. A crash leaves exactly the old file or the new one under PATH; a crash before the rename can leave the temporary name (.fs-bcachefs-atomic-*.partial), mode 0600 and owned by root, which the next --atomic write of PATH removes. --atomic refuses, exit 3, with nothing written, a file with several names (replacing one would leave the others on the old contents), a file whose removal does not fit one journal entry or whose data is reflinked, a file carrying an extended attribute this tool cannot write (or the stage marker itself) or a data option set on the file itself, and a temporary name taken by anything but PATH's own stage.",
            ),
    )
    .subcommand(
        Cmd::new("mkdir")
            .about("(experimental) Create a directory")
            .arg(path("path", "The directory to create"))
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_name("OCTAL")
                    .default_value("755"),
            )
            .arg(journal())
            .after_help("Examples:\n  fs.bcachefs disk.img mkdir /srv\n  fs.bcachefs disk.img mkdir /srv/private --mode 700 --journal"),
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
}

/// A writer's error. Too few free buckets is the volume's state refusing the
/// write, exit 4, in the writer's own words (#456); anything else `Unsupported`
/// is what this driver cannot do.
pub(super) fn failed(e: fs_bcachefs::Error) -> CliError {
    let refused = e.is_state_refusal();
    match e {
        fs_bcachefs::Error::Unsupported(m) if refused => CliError::refused_by_state(m),
        fs_bcachefs::Error::Unsupported(m) => CliError::not_implemented(m),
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
