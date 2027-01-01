#!/usr/bin/env bash
# Everything a write-study pair changes through the reference's mount is fsynced
# before the daemon is killed (#936). A `sync` and a timed wait do not make a
# write durable on a busy disk: #933 has the measurement.
#
# This runs the whole of scripts/guest-write-study.sh over stand-ins for the
# reference tools and the mount, so it needs no VM. The study's own operations
# really happen, in a directory that stands for the mount. When a mount is
# detached, each file and directory created or changed since it was attached
# must have been fsynced (os.fsync, os.fdatasync or `sync PATH`) after its last
# change. Directories count because an unlink, a rename or a mkdir changes
# nothing else. A bare `sync`, `sync -f` and `sleep` count for nothing. This
# checks what the study asks for, not that the reference honours it.
#
#   bash tests/scripts/write-study-mount-writes-are-fsynced.sh
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

python3 -B - "$repo" <<'PY' || exit 1
import json, os, signal, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

repo = Path(sys.argv[1])

# The steps that change something through the mount. One missing from a run
# means the run saw less than it should, so it fails; a step added later is
# judged unlisted.
WRITERS = set('''
    base base-bs4k base-small-nodes small-nodes-grown
    create-small create-empty create-large mkdir unlink rename truncate
    overwrite rename-over move-dir inline-default inline-bs4k
    collide collide-unlink collide-recreate options kvdb-options
    xattr-first xattr-dir xattr-second xattr-together xattr-lengths
    xcollide xcollide-remove xcollide-reset
'''.split())
# Only so that a stuck run ends: a whole run takes well under a minute idle.
LIMIT = 900

stub = r'''import json, os, shutil, sys, time
from pathlib import Path
name, args = Path(sys.argv[0]).name, sys.argv[1:]
case = Path(os.environ['STUDY_CASE'])
root = Path(os.environ['BCACHEFS_REF_ROOT'])
state, ledger = case / 'mount.json', case / 'fsynced'

def stamp(st):
    # ctime, not mtime: a rename or an xattr moves only that.
    return [st.st_dev, st.st_ino, st.st_ctime_ns, st.st_size]

def entries(mnt):
    return {str(p.relative_to(mnt)): stamp(p.lstat())
            for p in [mnt, *sorted(mnt.rglob('*'))] if not p.is_symlink()}

def fsynced(st):
    if not os.environ.get('STUDY_IGNORE_FSYNC'):
        with ledger.open('a') as f:
            f.write(json.dumps(stamp(st)) + '\n')

def tree(img):
    return Path(str(img) + '.tree')

def mounted_at():
    return json.loads(state.read_text())['mount'] if state.exists() else None

def run(code, argv):
    # The study's own program, with its fsyncs noted and the host's disk
    # spared. An xattr only moves the ctime: the host may refuse the name.
    note = lambda f: fsynced(os.fstat(f if isinstance(f, int) else f.fileno()))
    os.fsync = os.fdatasync = note
    os.sync = lambda: None
    os.setxattr = os.removexattr = lambda path, *_: os.chmod(path, os.stat(path).st_mode & 0o7777)
    sys.argv = argv
    exec(compile(code, '<write study>', 'exec'), {'__name__': '__main__'})

if name == 'bcachefs-ref':
    if args[0] == 'fusemount':
        img, mnt = (root / a.lstrip('/') for a in args[-2:])
        for p in mnt.iterdir():
            shutil.rmtree(p) if p.is_dir() else p.unlink()
        if tree(img).exists():
            shutil.copytree(tree(img), mnt, dirs_exist_ok=True)
        (case / 'mount.new').write_text(json.dumps(dict(
            mount=str(mnt), image=str(img), before=entries(mnt),
            step=(case / 'step').read_text().strip().removeprefix('write-study: '))))
        (case / 'mount.new').rename(state)
        time.sleep(float(os.environ['STUDY_LIMIT']))
    else:
        print('stand-in reference output')
elif name == 'mountpoint':
    sys.exit(mounted_at() != args[-1])
elif name in ('fusermount3', 'umount'):
    if mounted_at() is None:
        sys.exit(1)
    data = json.loads(state.read_text())
    mnt, kept = Path(data['mount']), tree(data['image'])
    durable = [json.loads(l) for l in ledger.read_text().splitlines()] if ledger.exists() else []
    changed = {p: s for p, s in entries(mnt).items() if data['before'].get(p) != s}
    with (case / 'detached').open('a') as f:
        f.write(json.dumps(dict(
            step=data['step'], changed=sorted(changed),
            unsynced=sorted(p for p, s in changed.items() if s not in durable))) + '\n')
    if kept.exists():
        shutil.rmtree(kept)
    shutil.copytree(mnt, kept)
    state.unlink()
elif name == 'cp':
    src, dst = map(Path, args[-2:])
    shutil.copyfile(src, dst)
    if tree(src).exists() and dst.is_relative_to(root):
        shutil.copytree(tree(src), tree(dst))
elif name == 'truncate':
    path, at = Path(args[-1]), mounted_at()
    if at is not None and path.is_relative_to(at):
        os.truncate(path, int(args[-2]))
    else:
        path.write_bytes(b'stand-in image\n')
elif name == 'seq':
    # The ends of a range of files are written like all between them.
    ends = args if args != ['1', '60'] else range(1, 61)
    print('\n'.join(map(str, ends)))
elif name == 'sync':
    if not {'-f', '--file-system'} & set(args):
        for a in args:
            if not a.startswith('-'):
                fsynced(os.stat(a))
elif name == 'sleep':
    time.sleep(.01)
elif name == 'stat':
    # GNU's stat -c, as the guest has it: BSD's stat has no -c.
    assert args[0] == '-c', args
    for path in args[2:]:
        st = os.stat(path)
        print(args[1].replace('%i', str(st.st_ino)).replace('%s', str(st.st_size)).replace('%n', path))
elif name == 'python3':
    if args[0] == '-c':
        run(args[1], ['-c'] + args[2:])
    elif args[0] == '-':
        run(sys.stdin.read(), args)
    else:
        run((Path(os.environ['STUDY_REPO']) / args[0].removeprefix('/repo/')).read_text(), args)
else:
    raise AssertionError(name)
'''


def study(sandbox, label, **extra):
    """Run the study over the stand-ins; the mounts it detached, in order."""
    case = sandbox / label
    for d in ('ref', 'out'):
        (case / d).mkdir(parents=True)
    env = dict(os.environ, BCACHEFS_REF_ROOT=str(case / 'ref'), BCACHEFS_STUDY_OUT=str(case / 'out'),
               BCACHEFS_STUDY_WATCHDOG=str(sandbox / 'watchdog.sh'), WATCHDOG_PID='not-owned',
               STUDY_CASE=str(case), STUDY_REPO=str(repo), STUDY_LIMIT=str(LIMIT),
               # The host's own setsid wins; support/ is for a host with none.
               PATH=os.pathsep.join((str(sandbox / 'bin'), os.environ['PATH'],
                                     str(repo / 'tests/scripts/support'))), **extra)
    with (case / 'log').open('w') as log:
        script = subprocess.Popen(['bash', str(repo / 'scripts/guest-write-study.sh')],
                                  stdin=subprocess.DEVNULL, stdout=log, stderr=log, env=env)
        try:
            status = script.wait(LIMIT)
        except subprocess.TimeoutExpired:
            script.send_signal(signal.SIGTERM)
            try:
                script.wait(60)
            except subprocess.TimeoutExpired:
                script.kill()
            status = f'none in {LIMIT}s'
    if status != 0:
        tail = '\n'.join((case / 'log').read_text(errors='replace').splitlines()[-20:])
        sys.exit(f'FAIL  {label}: the write study did not finish over the stand-ins '
                 f'(status {status}):\n{tail}')
    return [json.loads(l) for l in (case / 'detached').read_text().splitlines()]


fails = []
with tempfile.TemporaryDirectory(prefix='write-study-fsync.') as tmp:
    sandbox = Path(tmp)
    tools = sandbox / 'bin'
    tools.mkdir()
    (tools / 'stand-in').write_text('#!' + sys.executable + ' -IS\n' + stub)
    (tools / 'stand-in').chmod(0o755)
    for tool in ('bcachefs-ref', 'mountpoint', 'fusermount3', 'umount', 'cp', 'truncate',
                 'seq', 'sync', 'sleep', 'stat', 'python3'):
        (tools / tool).symlink_to('stand-in')
    (sandbox / 'watchdog.sh').write_text('step() { printf "%s\\n" "$1" >"$STUDY_CASE/step"; }\n')

    # The control ignores every fsync, so it must refuse each of those steps.
    # The two runs share nothing they write, so they run side by side.
    with ThreadPoolExecutor(2) as pool:
        script = pool.submit(study, sandbox, 'study')
        control = pool.submit(study, sandbox, 'control', STUDY_IGNORE_FSYNC='1')
    mounts, deaf = script.result(), control.result()

    for m in mounts:
        if m['unsynced']:
            fails.append(f"{m['step']}: the daemon is killed with no fsync of what was changed "
                         f"through the mount: {', '.join(m['unsynced'])}")
    unseen = WRITERS - {m['step'] for m in mounts if m['changed']}
    if unseen:
        fails.append(f"no change through the mount was seen for: {', '.join(sorted(unseen))}")

    missed = WRITERS - {m['step'] for m in deaf if m['unsynced']}
    if missed:
        fails.append(f"control: a missing fsync is not noticed in: {', '.join(sorted(missed))}")

for f in fails:
    print('FAIL  ' + f, file=sys.stderr)
sys.exit(bool(fails))
PY
echo "write-study-mount-writes-are-fsynced: all checks passed"
