"""bounded_output -- run a command and keep a bounded part of what it prints.

The reference tools can print one line tens of millions of times before they
exit: `fsck -n` on a planted subvolume printed "reconstructing subvol 1 with
root inode 4096" 41,636,629 times, 1.87 GB. Every judge that reads a tool's
output reads it through here, never through subprocess.run(capture_output=True)
or .communicate(), which hold all of it (tests/common/reference_runs.rs keeps
the same bound for the Rust tests).
"""

import os
import subprocess
import threading
from collections import deque

# How much of the output is kept from its start, and from its end.
KEPT_HEAD = 8 << 20
KEPT_TAIL = 1 << 20

def bounded_run(cmd, timeout, reject=None):
    """The reference's exit status and output, read as a stream without
    holding all of it: a line that repeats the one before it is kept once, and
    past KEPT_HEAD bytes only the last KEPT_TAIL are kept, as in
    tests/common/reference_runs.rs. `fsck -n` on one planted subvolume printed
    one line 41,636,629 times, 1.87 GB; captured whole, decoded and split, it
    took the judge past the runner's 4 GiB and the runner was lost with no log
    (run 46541103012). Past `timeout` seconds the command is killed and the
    status is 124 with no output, as subprocess.run's TimeoutExpired was.
    Return no text if reject matches anywhere, including omitted output."""
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    expired = threading.Event()

    def kill():
        # The whole group: a child left holding the pipe would keep the read open.
        expired.set()
        try:
            os.killpg(proc.pid, 9)
        except ProcessLookupError:
            pass

    timer = threading.Timer(timeout, kill)
    timer.start()
    head, size, tail, tail_size, last = [], 0, deque(), 0, None
    rejected = False
    try:
        for line in iter(lambda: proc.stdout.readline(1 << 20), b""):
            if line == last:
                continue
            last = line
            if reject and reject(line.decode("utf-8", "replace")):
                rejected = True
            if not tail and size + len(line) <= KEPT_HEAD:
                head.append(line)
                size += len(line)
                continue
            tail.append(line)
            tail_size += len(line)
            while tail_size > KEPT_TAIL and len(tail) > 1:
                tail_size -= len(tail.popleft())
        status = proc.wait()
    finally:
        timer.cancel()
        proc.stdout.close()
        if proc.poll() is None:
            kill()
            proc.wait()
    if expired.is_set():
        return 124, ""
    if rejected:
        return status, None
    return status, b"".join(head + list(tail)).decode("utf-8", "replace")
