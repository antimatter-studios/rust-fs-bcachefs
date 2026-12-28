//! How the guest targets run the reference tools under their deadline, and
//! what a run that reaches it means. Nothing here needs the reference, so
//! tests/scripts/reference-key-field-outcomes.sh drives all of it with stand-in
//! process results. docs/oracle-reference-failures.md gives the policy.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many runs of one image may reach the deadline before it has no verdict.
/// Measured in the guest on the image that reached it most: 58 of 800 runs, and
/// after a run at the deadline the next was at it once in 58, so four in a row
/// are about one in 36,000 (docs/oracle-reference-failures.md).
pub const RUNS_PER_IMAGE: usize = 4;

/// One run's deadline, two minutes, is far beyond a judgement (about 0.2 s an
/// image in queue run 39895568461, 59.53 s the longest measured on any) and short
/// of letting a few hangs run out the job. Its signal diagnostics are in the C
/// locale so that `reached_deadline` can read them, because a deadline that
/// escalates to SIGKILL does not exit 124.
pub const WRAPPER: &str =
    "ulimit -c 0; export LC_ALL=C; exec timeout --verbose --kill-after=5 120 bcachefs-ref \"$@\"";

/// Ten minutes, for the one case the reference is measured to be slow on in CI
/// rather than stopped: an unlinked root subvolume beside a live claimant
/// (#636). Its four images took 31.2, 160.7, 58.7 and 28.1 s under a 900 s
/// deadline in run 43737346548, where every other reference run in the suite
/// took under five seconds. A run that does not end still reaches this deadline
/// `RUNS_PER_IMAGE` times and fails (docs/oracle-reference-failures.md).
pub const SLOW_WRAPPER: &str =
    "ulimit -c 0; export LC_ALL=C; exec timeout --verbose --kill-after=5 600 bcachefs-ref \"$@\"";

/// How long one reference tool run may take when a test starts it itself, as
/// [`WRAPPER`] gives every other run: the same two minutes (#702 RUN-01).
pub const TOOL_LIMIT: &str = "120";

/// How long `mountpoint` or `fusermount3` may take: each answers at once, so a
/// call that does not has hung on the mount, and fails instead of holding the
/// test binary (#702 RUN-01).
pub const MOUNT_HELPER_LIMIT: &str = "5";

/// `program` under GNU timeout with `seconds` as its deadline and five seconds'
/// grace before SIGKILL, its diagnostics in the C locale so that a run that
/// reached the deadline is recognised by [`finished`]. Every external process a
/// guest test starts goes through this or [`WRAPPER`];
/// tests/scripts/reference-processes-have-deadlines.sh refuses one that does not.
pub fn deadline(program: &str, seconds: &str) -> Command {
    let mut command = Command::new("timeout");
    command
        .args(["--verbose", "--kill-after=5", seconds, program])
        .env("LC_ALL", "C");
    command
}

static RETRIED: AtomicUsize = AtomicUsize::new(0);

fn reached_deadline(run: &Output) -> bool {
    run.status.code() == Some(124)
        || String::from_utf8_lossy(&run.stderr).contains("timeout: sending signal ")
}

/// The first of `run`'s results that finished before the deadline.
///
/// A run at the deadline gave no verdict, so the image is run again and the run
/// counted. Only a deadline is repeated: a run that finishes is returned whatever
/// it says, so a verdict that disagrees is never run away from. `RUNS_PER_IMAGE`
/// deadlines on one image leave nothing to judge it by, and fail with counts only.
pub fn finished(mut run: impl FnMut() -> Output) -> Output {
    let mut timeouts = 0;
    loop {
        let output = run();
        if !reached_deadline(&output) {
            return output;
        }
        timeouts += 1;
        assert!(
            timeouts < RUNS_PER_IMAGE,
            "reference crashes or internal faults: 0; reference timeouts: {timeouts}; no case details retained"
        );
        let retried = RETRIED.fetch_add(1, Ordering::Relaxed) + 1;
        // To the stream itself: the test harness keeps what `eprintln!` says about
        // a test that passes, and this count has to reach the log.
        let _ = writeln!(
            std::io::stderr(),
            "reference timeouts retried in this test binary: {retried}; no case details retained"
        );
    }
}

/// The reference tool's finished run with these arguments, then the image.
pub fn output(args: &[&str], image: &Path) -> Output {
    output_under(WRAPPER, args, image)
}

/// The minor version the reference printer shows for this image, as `40` in
/// `Version: name (1.40)`. On an image formatted with no `--version` it is the
/// reference's current version: the one version its formatter starts itself,
/// which moves with the reference (docs/clean-room.md, "Images formatted and
/// never started").
pub fn minor_version(image: &Path) -> u32 {
    let out = output(&["show-super"], image);
    assert!(out.status.success(), "the reference printer refused it");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("Version:"))
        .and_then(|version| version.rsplit_once("(1."))
        .and_then(|(_, minor)| minor.trim_end().strip_suffix(')'))
        .and_then(|minor| minor.parse().ok())
        .expect("the reference printer shows a version 1.N")
}

/// Fails unless the reference printer shows that this image was started: a
/// formatted image nothing has started has sequence 0 (docs/clean-room.md,
/// "Images formatted and never started"). A test of a started filesystem that
/// gets the other kind checks less than its name says (#950).
pub fn assert_started(image: &Path) {
    let out = output(&["show-super"], image);
    assert!(out.status.success(), "the reference printer refused it");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let sequence = text
        .lines()
        .find_map(|line| line.strip_prefix("Sequence number:"))
        .expect("the reference printer shows the sequence number")
        .trim();
    assert_ne!(
        sequence, "0",
        "the reference formatter did not start this image"
    );
}

/// [`output`], under [`SLOW_WRAPPER`]'s deadline: only for a case measured to
/// be slow, never to make a hang pass.
pub fn slow_output(args: &[&str], image: &Path) -> Output {
    output_under(SLOW_WRAPPER, args, image)
}

fn output_under(wrapper: &str, args: &[&str], image: &Path) -> Output {
    assert!(
        Path::new("/usr/local/bin/bcachefs-ref").exists(),
        "the reference tools are required: run `chore test:vm`"
    );
    finished(|| {
        let child = Command::new("sh")
            .args(["-c", wrapper, "reference"])
            .args(args)
            .arg(image)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("chore test:vm provides the reference tools");
        collect_bounded(child)
    })
}

/// A command's status and output, each stream read through [`bounded`]:
/// what a test asks of a reference tool instead of `Command::output`, which
/// holds every byte the tool prints.
pub fn bounded_output(command: &mut Command) -> std::io::Result<Output> {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    Ok(collect_bounded(child))
}

fn collect_bounded(mut child: std::process::Child) -> Output {
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let err = std::thread::spawn(move || bounded(stderr));
    let stdout = bounded(stdout);
    let stderr = err.join().unwrap();
    let status = child.wait().unwrap();
    Output {
        status,
        stdout,
        stderr,
    }
}

/// How much of a stream [`bounded`] keeps from its start, and from its end.
pub const KEPT_HEAD: usize = 8 << 20;
pub const KEPT_TAIL: usize = 1 << 20;

/// A stream as the tests read it, without holding all of it: a line that
/// repeats the one before it is kept once, and past [`KEPT_HEAD`] bytes only
/// the last [`KEPT_TAIL`] are kept. The reference can print one line tens of
/// millions of times before it exits: `fsck -n` on a subvolume whose state is
/// three bits from deleted printed "reconstructing subvol 1 with root inode
/// 4096" 41,636,629 times, 1.87 GB, in the 2 GiB guest, and the whole capture
/// had the guest kill the test binary (#767, run 46481718627).
pub fn bounded(stream: impl std::io::Read) -> Vec<u8> {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::new(stream);
    let mut head = Vec::new();
    let mut tail = std::collections::VecDeque::new();
    let mut last = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
            break;
        }
        if line == last {
            continue;
        }
        if head.len() + line.len() <= KEPT_HEAD {
            head.extend_from_slice(&line);
        } else {
            tail.extend(line.iter().copied());
            let over = tail.len().saturating_sub(KEPT_TAIL);
            tail.drain(..over);
        }
        std::mem::swap(&mut last, &mut line);
    }
    head.extend(tail);
    head
}

/// What two runs of the reference on one image can be compared by: the lines of
/// `text`, without where the image is kept, the journal sequence, how long a pass
/// took, and the name of a pass in progress.
///
/// A pass names itself and ends its line only when it finishes, so whatever is
/// printed meanwhile can follow its name on the same line, or come before it
/// (queue runs 39847363486 and 41795571429). The text after the name is kept, so a
/// finding one run has and the other does not still differs.
pub fn comparable_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| {
            !line.contains(".img") && !line.contains("journal seq") && !line.contains("seconds)")
        })
        .map(without_pass_in_progress)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn without_pass_in_progress(line: &str) -> &str {
    match line.split_once("...") {
        Some((pass, rest))
            if !pass.is_empty()
                && pass.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                }) =>
        {
            rest
        }
        _ => line,
    }
}

/// The reference's printed text without the source location of an ordinary
/// refusal: `EINVAL_<name> at <path>.rs:<line>`, which the newest reference
/// prints on a finished exit 1. Every other `.rs:` line, any location on
/// another exit status, and a crash's own output stay as they are (#921).
pub fn without_ordinary_refusal_location(status: Option<i32>, text: &str) -> String {
    if status != Some(1) {
        return text.to_string();
    }
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("EINVAL_") {
        let after = &rest[start + "EINVAL_".len()..];
        let name_len = after
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        let name_end = start + "EINVAL_".len() + name_len;
        if name_len != 0 {
            if let Some(tail) = rest[name_end..].strip_prefix(" at ") {
                let token_len = tail
                    .bytes()
                    .take_while(|byte| !byte.is_ascii_whitespace())
                    .count();
                if is_rust_source_location(&tail[..token_len]) {
                    kept.push_str(&rest[..start]);
                    rest = &tail[token_len..];
                    continue;
                }
            }
        }
        kept.push_str(&rest[..name_end]);
        rest = &rest[name_end..];
    }
    kept.push_str(rest);
    kept
}

fn is_rust_source_location(token: &str) -> bool {
    let Some((path, line)) = token.rsplit_once(':') else {
        return false;
    };
    let Some(stem) = path.strip_suffix(".rs") else {
        return false;
    };
    !stem.is_empty()
        && !stem.contains(':')
        && !line.is_empty()
        && line.bytes().all(|byte| byte.is_ascii_digit())
}
