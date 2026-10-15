#!/usr/bin/env bash
# The real guest script, with external tools replaced by tiny stand-ins.
# No reference source, VM, mount privileges, or filesystem fixtures are used.
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$repo/scripts/guest-write-study.sh" <<'PY'
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

script = Path(sys.argv[1])
# These stand-ins model tool boundaries, not the reference filesystem format.
# Persistent trees make the script's unchanged fixture operations executable.
stub = r'''import json, os, shutil, sys, time
from pathlib import Path
name = Path(sys.argv[0]).name
args = sys.argv[1:]
case = Path(os.environ['STUDY_CASE'])
root = Path(os.environ['BCACHEFS_REF_ROOT'])
mode = os.environ['STUDY_MODE']
state = case / 'mount.json'
def record(kind, **kw):
    with (case / 'events').open('a') as f:
        f.write(json.dumps(dict(kind=kind, pid=os.getpid(), **kw)) + '\n')
def pause():
    while not (case / 'release').exists(): time.sleep(.02)
def tree(img): return Path(str(img) + '.tree')
def image(arg): return root / arg.lstrip('/')
if name == 'bcachefs-ref':
    op = args[0]
    if op == 'format':
        img = image(args[-1])
        record('format', image=str(img), scratch=str(img.parent))
        if mode == 'format-fail': sys.exit(31)
        if mode == 'hold':
            (case / 'ready').write_text(str(os.getpid()))
            pause()
        tree(img).mkdir(exist_ok=True)
    elif op == 'fusemount':
        img, mnt = image(args[-2]), image(args[-1])
        record('fuse', mount=str(mnt), image=str(img))
        if mode == 'mount-fail': sys.exit(32)
        # The private mount directory is the only location this fake mount owns.
        shutil.rmtree(mnt)
        shutil.copytree(tree(img), mnt)
        state.write_text(json.dumps(dict(image=str(img), mount=str(mnt), pid=os.getpid())))
        if mode == 'mount-hold':
            (case / 'ready').write_text(str(os.getpid()))
        while True: time.sleep(1)
    elif op == 'fsck' and mode == 'check-fail': sys.exit(33)
    elif op == 'kvdb':
        # Model the printed CLI result from completed CI run 38763620048,
        # not reference implementation source. The expected refusal must
        # remain fixture evidence without aborting the fixture producer.
        command = sys.stdin.read().strip()
        record('kvdb', command=command)
        if command.startswith('get inodes '):
            assert '--rw' not in args
            print('  bi_compression=0')
        elif command.startswith('update inodes ') and command.endswith(' bi_compression=2'):
            assert '--rw' in args
            print("Error: bch_inode_v3 has no field 'bi_compression'")
            sys.exit(1)
        else: raise AssertionError(('unexpected offline editor command', command))
    else: print('stand-in oracle output')
elif name == 'mountpoint':
    mounted = state.exists() and json.loads(state.read_text())['mount'] == args[-1]
    # Keep the real script waiting for mount readiness to exercise its live
    # FUSE child on signal; the unmount stand-in still observes the resource.
    if mode == 'mount-hold' and mounted and not (case / 'signalled').exists():
        sys.exit(1)
    sys.exit(0 if mounted else 1)
elif name in ('fusermount3', 'umount'):
    if not state.exists(): sys.exit(1)
    data = json.loads(state.read_text())
    assert args[-1] == data['mount'], 'attempt to unmount another invocation'
    try: os.kill(data['pid'], 0)
    except ProcessLookupError: pass
    else: raise AssertionError('FUSE child was not killed and reaped before unmount')
    mnt = Path(data['mount'])
    assert mnt.parent.exists(), 'scratch was removed before unmount'
    record('unmount', mount=str(mnt))
    shutil.rmtree(tree(data['image']))
    shutil.copytree(mnt, tree(data['image']))
    state.unlink()
elif name == 'cp':
    src, dst = map(Path, args[-2:])
    record('copy', source=str(src), destination=str(dst))
    if mode == 'copy-fail': sys.exit(34)
    if mode == 'copy-hold':
        (case / 'ready').write_text(str(os.getpid()))
        pause()
    shutil.copyfile(src, dst)
    if tree(src).exists() and str(dst).startswith(str(root)):
        shutil.copytree(tree(src), tree(dst), dirs_exist_ok=True)
elif name == 'truncate':
    Path(args[-1]).write_bytes(b'stand-in image\n')
elif name == 'seq':
    if args == ['1', '60']: print('\n'.join(map(str, range(1, 61))))
    else: print(args[0] if len(args) > 1 else '1')
elif name == 'sleep':
    time.sleep(.02)
elif name in ('sync', 'python3'):
    pass
elif name == 'rm':
    # The obsolete script's blanket fixture deletion must fail safely, too.
    for arg in args:
        if not arg.startswith('-'):
            p = Path(arg)
            assert p.is_relative_to(root) or p.is_relative_to(Path(os.environ['BCACHEFS_STUDY_OUT'])), p
            assert p.name not in ('write-study', 'cached.txt'), 'blanket fixture/work deletion'
            if p.is_dir(): shutil.rmtree(p)
            elif p.exists(): p.unlink()
elif name in ('pkill', 'pgrep'):
    raise AssertionError('process-name matching can affect another invocation')
else: raise AssertionError(name)
'''

with tempfile.TemporaryDirectory(prefix='guest-write-study-test.') as tmp:
    sandbox = Path(tmp)
    tools = sandbox / 'bin'
    tools.mkdir()
    executable = tools / 'stand-in'
    executable.write_text('#!' + sys.executable + '\n' + stub)
    executable.chmod(0o755)
    for name in ('bcachefs-ref', 'mountpoint', 'fusermount3', 'umount', 'cp',
                 'truncate', 'seq', 'sleep', 'sync', 'python3', 'rm', 'pkill', 'pgrep'):
        (tools / name).symlink_to(executable)
    watchdog = sandbox / 'watchdog.sh'
    watchdog.write_text('step() { :; }\n')
    root = sandbox / 'ref'
    old = root / 'var/tmp/write-study'
    old.mkdir(parents=True)
    (old / 'keep.img').write_text('unmarked old work')
    fixtures = sandbox / 'fixtures/write-study'
    fixtures.mkdir(parents=True)
    cached = fixtures / 'cached.txt'
    cached.write_text('cached oracle output')
    processes = []

    def start(label, mode):
        case = sandbox / label
        case.mkdir()
        env = dict(os.environ, PATH=str(tools) + os.pathsep + os.environ['PATH'],
                   BCACHEFS_REF_ROOT=str(root), BCACHEFS_STUDY_OUT=str(fixtures),
                   BCACHEFS_STUDY_WATCHDOG=str(watchdog), STUDY_CASE=str(case),
                   STUDY_MODE=mode, WATCHDOG_PID='inherited-not-owned')
        log = (case / 'log').open('w')
        proc = subprocess.Popen(['bash', str(script)], env=env, stdout=log,
                                stderr=log, start_new_session=True)
        log.close()
        processes.append(proc)
        return proc, case

    def events(case):
        p = case / 'events'
        return [json.loads(line) for line in p.read_text().splitlines()] if p.exists() else []

    def await_ready(proc, case):
        end = time.monotonic() + 10
        while time.monotonic() < end:
            if (case / 'ready').exists(): return
            assert proc.poll() is None, (case / 'log').read_text()
            time.sleep(.02)
        raise AssertionError('stand-in child did not become ready')

    def finish(proc, case, status):
        actual = proc.wait(timeout=120)
        assert actual == status, (actual, status, (case / 'log').read_text())
        records = events(case)
        allocations = {e['scratch'] for e in records if e['kind'] == 'format'}
        assert allocations, 'the formatter was never reached'
        assert all(not Path(p).exists() for p in allocations), 'owned scratch survived'
        assert not (case / 'mount.json').exists(), 'owned mount survived'
        for event in records:
            if event['kind'] in ('format', 'fuse', 'copy'):
                try: os.kill(event['pid'], 0)
                except ProcessLookupError: pass
                else: raise AssertionError('owned child survived')
        assert (old / 'keep.img').read_text() == 'unmarked old work'
        assert cached.read_text() == 'cached oracle output'
        return allocations

    try:
        for mode, status in [('format-fail', 31), ('mount-fail', 1),
                             ('check-fail', 1), ('copy-fail', 34)]:
            proc, case = start(mode, mode)
            finish(proc, case, status)
        for sig in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
            for mode in ('hold', 'mount-hold', 'copy-hold'):
                proc, case = start(f'{sig.name}-{mode}', mode)
                await_ready(proc, case)
                # Signal only the supervisor; it must kill/reap its child.
                (case / 'signalled').touch()
                proc.send_signal(sig)
                finish(proc, case, 128 + sig)
        first, a = start('concurrent-a', 'hold')
        second, b = start('concurrent-b', 'hold')
        await_ready(first, a)
        await_ready(second, b)
        a_root = events(a)[0]['scratch']
        b_root = events(b)[0]['scratch']
        assert a_root != b_root
        first.send_signal(signal.SIGTERM)
        finish(first, a, 143)
        assert second.poll() is None and Path(b_root).exists(), 'other invocation was touched'
        (b / 'release').touch()
        finish(second, b, 0)
        assert (fixtures / 'base.img').read_bytes() == b'stand-in image\n'
        assert (fixtures / 'xcollide-reset.img').exists(), 'success stopped before the last fixture'
        assert (fixtures / 'xcollide-reset.fsck.txt').read_text().strip() == 'stand-in oracle output'
        commands = [e['command'] for e in events(b) if e['kind'] == 'kvdb']
        assert len(commands) == 2, ('offline editor probe was not completed', commands)
        position = commands[0].removeprefix('get inodes ')
        assert commands == [f'get inodes {position}',
                            f'update inodes {position} bi_compression=2'], commands
        transcript = (fixtures / 'kvdb-options.txt').read_text()
        assert f'## get inodes {position}\n  bi_compression=0\n' in transcript, transcript
        assert (f'## update inodes {position} bi_compression=2\n'
                "Error: bch_inode_v3 has no field 'bi_compression'\nexit 1\n") in transcript, transcript
        assert sorted(p.name for p in (root / 'var/tmp').iterdir()) == ['write-study']
    finally:
        # The regression itself owns only these process groups and this sandbox.
        for proc in processes:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
print('PASS  write-study removes only owned scratch after success, failure and signals')
PY
