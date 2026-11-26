#!/usr/bin/env bash
set -uo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

# Every guest test target is held to the same rule: a reference tool, a chroot
# or a mount helper is never launched with no deadline (#702).
python3 - "$repo/tests" <<'PY' || exit 1
from pathlib import Path
import re
import sys

launch = re.compile(
    r'Command::new\(\s*(?:"(?:bcachefs-ref|chroot|mountpoint|fusermount3)"|REFERENCE\b)')
found = [
    f"{path.name}:{source.count(chr(10), 0, match.start()) + 1}"
    for path in sorted(Path(sys.argv[1]).rglob("*.rs"))
    for source in [path.read_text()]
    for match in launch.finditer(source)
]
if found:
    print("FAIL  reference or mount processes launched with no deadline: " + ", ".join(found))
    raise SystemExit(1)
PY

python3 - "$repo/tests/write_oracle.rs" <<'PY' || exit 1
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
processes = ("bcachefs-ref", "chroot", "mountpoint", "fusermount3")
unbounded = [name for name in processes if f'Command::new("{name}")' in source]
if unbounded:
    print("FAIL  write_oracle has unbounded process launches: " + ", ".join(unbounded))
    raise SystemExit(1)
if 'Command::new("timeout")' not in source or "--kill-after=5" not in source:
    print("FAIL  write_oracle does not put external commands behind a kill-after deadline")
    raise SystemExit(1)
PY

# The checker oracle's mount lifecycle, driven with stand-ins for the daemon,
# the mount probe and the unmount helper: no VM and no FUSE.
export PATH="$PATH:$repo/tests/scripts/support"
sandbox="$(mktemp -d)"
trap 'rm -rf -- "$sandbox"' EXIT
cat >"$sandbox/lifecycle.rs" <<EOF
#[allow(dead_code)]
mod common {
    #[path = "$repo/tests/common/reference_runs.rs"]
    pub mod reference_runs;
}
#[path = "$repo/tests/common/owned_mount.rs"]
mod owned_mount;
EOF
cat >>"$sandbox/lifecycle.rs" <<'RUST'
use common::reference_runs::once;
use owned_mount::{with_mount, Limits, Tools};
use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

struct StandIn {
    root: PathBuf,
    probe: String,
    unmount: String,
}

impl StandIn {
    /// `unmount` is the body of the stand-in unmount helper: `$2` is the mount.
    fn new(name: &str, unmount: &str) -> Self {
        let root = Path::new(env!("SANDBOX")).join(name);
        std::fs::create_dir_all(&root).unwrap();
        let script = |name: &str, body: &str| {
            let path = root.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_str().unwrap().to_owned()
        };
        let probe = script("probe", "test -e \"$2/mounted\" || exit 32");
        let unmount = script("unmount", unmount);
        Self { root, probe, unmount }
    }

    fn run<T>(&self, starts: bool, body: impl FnOnce(&Path) -> T) -> T {
        let pid = self.root.join("daemon.pid");
        with_mount(
            &self.root.join("mnt"),
            "stand-in",
            |_, dir| {
                let mut daemon = Command::new("sh");
                daemon
                    .args(["-c", if starts {
                        "echo $$ >\"$2\"; touch \"$1/mounted\"; while test -e \"$1/mounted\"; do sleep .05; done"
                    } else {
                        "echo $$ >\"$2\"; exit 7"
                    }, "daemon"])
                    .arg(dir)
                    .arg(&pid)
                    .stdout(Stdio::null());
                daemon
            },
            Tools { probe: &self.probe, unmount: &self.unmount },
            Limits {
                startup: Duration::from_secs(2),
                unmount: Duration::from_secs(2),
                stop: Duration::from_secs(2),
            },
            body,
        )
    }

    fn left(&self) -> usize {
        std::fs::read_dir(self.root.join("mnt")).unwrap().count()
    }

    fn daemon_runs(&self) -> bool {
        let pid = std::fs::read_to_string(self.root.join("daemon.pid")).unwrap();
        Command::new("sh")
            .args(["-c", "kill -0 \"$1\" 2>/dev/null", "kill", pid.trim()])
            .status()
            .unwrap()
            .success()
    }
}

fn message(panic: Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap()
}

#[test]
fn concurrent_invocations_own_distinct_mounts() {
    let tools = StandIn::new("distinct", "rm -f \"$2/mounted\"");
    let seen = RefCell::new(Vec::new());
    tools.run(true, |outer| {
        tools.run(true, |inner| seen.borrow_mut().push(inner.to_owned()));
        assert_ne!(seen.borrow()[0], outer);
        assert!(outer.join("mounted").exists());
    });
    assert_eq!(tools.left(), 0);
}

#[test]
fn a_busy_mount_is_asked_again_and_leaves_nothing() {
    let tools = StandIn::new(
        "busy",
        "n=\"$(dirname \"$0\")/asked\"; echo x >>\"$n\"; [ \"$(wc -l <\"$n\")\" -ge 3 ] || exit 1; rm \"$2/mounted\"",
    );
    tools.run(true, |_| ());
    assert_eq!(tools.left(), 0);
    assert!(!tools.daemon_runs());
}

#[test]
fn a_mount_that_stays_busy_fails_by_name_and_leaves_no_daemon() {
    let tools = StandIn::new("stuck", "exit 1");
    let panic = catch_unwind(AssertUnwindSafe(|| tools.run(true, |_| ()))).unwrap_err();
    let said = message(panic);
    assert!(said.contains("unmount") && said.contains("remains mounted"), "{said}");
    assert!(!tools.daemon_runs());
}

#[test]
fn a_failed_startup_leaves_nothing() {
    let tools = StandIn::new("startup", "rm -f \"$2/mounted\"");
    let panic = catch_unwind(AssertUnwindSafe(|| tools.run(false, |_| ()))).unwrap_err();
    assert!(message(panic).contains("did not mount"));
    assert_eq!(tools.left(), 0);
    assert!(!tools.daemon_runs());
}

#[test]
fn a_panic_under_the_mount_is_kept_and_leaves_nothing() {
    let tools = StandIn::new("panic", "rm -f \"$2/mounted\"");
    let panic = catch_unwind(AssertUnwindSafe(|| {
        tools.run(true, |_| -> () { panic!("the test's own failure") })
    }))
    .unwrap_err();
    assert_eq!(message(panic), "the test's own failure");
    assert_eq!(tools.left(), 0);
    assert!(!tools.daemon_runs());
}

#[test]
fn a_single_run_at_its_deadline_fails_with_counts_only() {
    let asked = std::cell::Cell::new(0);
    let panic = catch_unwind(AssertUnwindSafe(|| {
        once(|| {
            asked.set(asked.get() + 1);
            Command::new("sh")
                .args(["-c", "echo synthetic-private; exit 124"])
                .output()
                .unwrap()
        })
    }))
    .unwrap_err();
    assert_eq!(asked.get(), 1);
    assert_eq!(
        message(panic),
        "reference crashes or internal faults: 0; reference timeouts: 1; no case details retained"
    );
}
RUST
if ! SANDBOX="$sandbox" rustc --edition 2021 --test "$sandbox/lifecycle.rs" -o "$sandbox/lifecycle" >"$sandbox/out" 2>&1 ||
    ! "$sandbox/lifecycle" --quiet >"$sandbox/out" 2>&1; then
    cat "$sandbox/out" >&2
    echo "FAIL  the reference mount lifecycle does not hold" >&2
    exit 1
fi
echo "write-oracle-reference-tools-are-bounded: reference and mount helpers are bounded and owned"
