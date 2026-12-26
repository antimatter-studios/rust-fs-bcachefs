#!/usr/bin/env bash
# Every file a fixture set writes through the reference's mount is fsynced
# before the daemon is killed (#933). A `sync` of the mount and a timed wait
# do not make a write durable on a busy disk: measured there, two of five
# images kept none of their files, and nine of nine kept all after an fsync.
#
# This runs the whole of scripts/guest-build-fixtures.sh over stand-ins for the
# reference tools and the mount, so it needs no VM. The sets' own writes really
# happen, in a directory that stands for the mount. When a mount is detached,
# each regular file created or changed since it was attached must have been
# fsynced (os.fsync, os.fdatasync or `sync FILE`) after its last change. A bare
# `sync`, `sync -f` and `sleep` count for nothing. This checks what the script
# asks for, not that the reference honours it.
#
# scripts/guest-age.py is not run here: it fsyncs its burst itself, and the
# build already fails when the replayed aged tree differs from the mounted one.
#
#   bash tests/scripts/fixture-mount-writes-are-fsynced.sh
set -uo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

python3 -B - "$repo" <<'PY' || exit 1
import json, os, signal, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

repo = Path(sys.argv[1])

# The sets that write through the mount. One missing from a run means the run
# saw less than it should, so it fails; a set added later is judged unlisted.
WRITERS = {
    'crc128-overwrite', 'poison', 'reconcile', 'ec-0', 'encrypted-compressed',
    'encrypted-wide-macs', 'encrypted-unclean', 'casefold-mount', 'probe',
}
# Only so that a stuck run ends: a whole run takes well under a minute idle.
LIMIT = 900

stub = r'''import json, os, shutil, signal, sys, time
from pathlib import Path
name, args = Path(sys.argv[0]).name, sys.argv[1:]
case = Path(os.environ['FIXTURE_CASE'])
root = Path(os.environ['BCACHEFS_REF_ROOT'])
state, ledger = case / 'mount.json', case / 'fsynced'

def stamp(st):
    return [st.st_dev, st.st_ino, st.st_mtime_ns, st.st_size]

def files(mnt):
    return {str(p.relative_to(mnt)): stamp(p.lstat())
            for p in sorted(mnt.rglob('*')) if p.is_file() and not p.is_symlink()}

def fsynced(st):
    if not os.environ.get('FIXTURE_IGNORE_FSYNC'):
        with ledger.open('a') as f:
            f.write(json.dumps(stamp(st)) + '\n')

def run(code, argv):
    # The set's own program, with its fsyncs noted and the host's disk spared.
    note = lambda f: fsynced(os.fstat(f if isinstance(f, int) else f.fileno()))
    os.fsync = os.fdatasync = note
    os.sync = lambda: None
    sys.argv = argv
    exec(compile(code, '<fixture set>', 'exec'), {'__name__': '__main__'})

def mounted_at():
    return json.loads(state.read_text())['mount'] if state.exists() else None

if name == 'bcachefs-ref':
    op = args[0] if args else ''
    if op == 'fusemount':
        img, mnt = args[-2].split(':')[0], root / args[-1].lstrip('/')
        # What an earlier mount of this image left is there again.
        kept = case / 'kept' / Path(img).name
        for p in mnt.iterdir():
            shutil.rmtree(p) if p.is_dir() else p.unlink()
        if kept.exists():
            shutil.copytree(kept, mnt, symlinks=True, dirs_exist_ok=True)
        attached = dict(mount=str(mnt), image=Path(img).stem, kept=str(kept),
                        pid=os.getpid(), before=files(mnt))
        (case / 'mount.new').write_text(json.dumps(attached))
        (case / 'mount.new').rename(state)
        time.sleep(float(os.environ['FIXTURE_LIMIT']))
    elif op == 'show-super':
        replayed = case / ('replayed-' + Path(args[-1]).name)
        unclean = args[-1].endswith(('/aged.img', '/encrypted-unclean.img')) \
            and not replayed.exists()
        print('Clean: ', 0 if unclean else 1)
        print('Bucket size: 32k')
    elif op == 'fsck' and '-y' in args \
            and args[-1].endswith(('/aged.img', '/encrypted-unclean.img')):
        (case / ('replayed-' + Path(args[-1]).name)).touch()
    elif op == 'list_journal' and '-d' in args and args[-1].endswith('/encrypted-unclean.img'):
        print('btree_keys: btree=inodes')
    elif op == 'list' and args[-1].endswith('/crc128-overwrite.img') and 'extents' in args:
        print('  crc128: c_size 1024 size 1024 offset 16 nonce 0 csum crc32c 0:0  compress none')
    elif op == 'list' and len(args) > 2 and args[2].startswith('reconcile_work'):
        print('u64s 5 type set 4096:128:U32_MAX len 0 ver 0')
    else:
        print('stand-in reference output')
elif name == 'mountpoint':
    sys.exit(mounted_at() != args[-1])
elif name == 'findmnt':
    if mounted_at() is None:
        sys.exit(1)
    print(1000)
elif name in ('fusermount3', 'umount'):
    if mounted_at() is None:
        sys.exit(1)
    data = json.loads(state.read_text())
    mnt, kept = Path(data['mount']), Path(data['kept'])
    try:
        os.kill(data['pid'], signal.SIGTERM)
    except ProcessLookupError:
        pass
    durable = [json.loads(l) for l in ledger.read_text().splitlines()] if ledger.exists() else []
    written = {p: s for p, s in files(mnt).items() if data['before'].get(p) != s}
    with (case / 'detached').open('a') as f:
        f.write(json.dumps(dict(
            image=data['image'], written=sorted(written),
            unsynced=sorted(p for p, s in written.items() if s not in durable))) + '\n')
    if kept.exists():
        shutil.rmtree(kept)
    shutil.copytree(mnt, kept, symlinks=True)
    state.unlink()
elif name == 'cp':
    shutil.copyfile(args[-2], args[-1])
elif name == 'truncate':
    for a in args[2:]:
        Path(a).write_bytes(b'stand-in image\n')
elif name == 'timeout':
    if args[0].startswith('--kill-after='):
        args = args[1:]
    os.execvp(args[1], args[1:])
elif name == 'sync':
    if not {'-f', '--file-system'} & set(args):
        for a in args:
            if not a.startswith('-'):
                fsynced(os.stat(a))
elif name == 'sleep':
    time.sleep(.01)
elif name == 'python3':
    at = mounted_at()
    through = at is not None and len(args) > 1 and (args[1] + '/').startswith(at + '/')
    if args[0] == '-c':
        run(args[1], ['-c'] + args[2:])
    elif args[0] == '-':
        code = sys.stdin.read()
        if 'entries = []' in code:
            Path(args[2]).write_text(json.dumps(dict(entries=[])))
        elif through:
            run(code, args)
    elif args[0].endswith('/fixture-tree.py'):
        Path(args[1]).mkdir(parents=True)
    elif through and not args[0].endswith('/guest-age.py'):
        run((Path(os.environ['FIXTURE_REPO']) / args[0].removeprefix('/repo/')).read_text(), args)
else:
    raise AssertionError(name)
'''


def build(sandbox, label, **extra):
    """Run the script over the stand-ins; the mounts it detached, in order."""
    case = sandbox / label
    for d in ('ref', 'out', 'kept'):
        (case / d).mkdir(parents=True)
    env = dict(os.environ, BCACHEFS_REF_ROOT=str(case / 'ref'), BCACHEFS_FIXTURE_OUT=str(case / 'out'),
               BCACHEFS_FIXTURE_WATCHDOG=str(sandbox / 'watchdog.sh'),
               BCACHEFS_FIXTURE_STUDY=str(sandbox / 'study.sh'), WATCHDOG_PID='not-owned',
               FIXTURE_CASE=str(case), FIXTURE_REPO=str(repo), FIXTURE_LIMIT=str(LIMIT),
               PATH=os.pathsep.join((str(sandbox / 'bin'), os.environ['PATH'],
                                     str(repo / 'tests/scripts/support'))), **extra)
    with (case / 'log').open('w') as log:
        script = subprocess.Popen(['bash', str(repo / 'scripts/guest-build-fixtures.sh')],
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
        sys.exit(f'FAIL  {label}: the fixture script did not finish over the stand-ins '
                 f'(status {status}):\n{tail}')
    return [json.loads(l) for l in (case / 'detached').read_text().splitlines()]


fails = []
with tempfile.TemporaryDirectory(prefix='fixture-fsync.') as tmp:
    sandbox = Path(tmp)
    tools = sandbox / 'bin'
    tools.mkdir()
    (tools / 'stand-in').write_text('#!' + sys.executable + ' -IS\n' + stub)
    (tools / 'stand-in').chmod(0o755)
    for tool in ('bcachefs-ref', 'mountpoint', 'findmnt', 'fusermount3', 'umount', 'cp',
                 'python3', 'truncate', 'timeout', 'sleep', 'sync'):
        (tools / tool).symlink_to('stand-in')
    (sandbox / 'watchdog.sh').write_text('step() { :; }\n')
    (sandbox / 'study.sh').write_text(':\n')

    # The control ignores every fsync, so it must refuse each of those sets.
    # The two builds share nothing they write, so they run side by side.
    with ThreadPoolExecutor(2) as pool:
        script = pool.submit(build, sandbox, 'script')
        control = pool.submit(build, sandbox, 'control', FIXTURE_IGNORE_FSYNC='1')
    mounts, deaf = script.result(), control.result()

    for m in mounts:
        if m['unsynced']:
            fails.append(f"{m['image']}: the daemon is killed with no fsync of what was written "
                         f"through the mount: {', '.join(m['unsynced'])}")
    unseen = WRITERS - {m['image'] for m in mounts if m['written']}
    if unseen:
        fails.append(f"no write through the mount was seen for: {', '.join(sorted(unseen))}")

    missed = WRITERS - {m['image'] for m in deaf if m['unsynced']}
    if missed:
        fails.append(f"control: a missing fsync is not noticed in: {', '.join(sorted(missed))}")

for f in fails:
    print('FAIL  ' + f, file=sys.stderr)
sys.exit(bool(fails))
PY
echo "fixture-mount-writes-are-fsynced: all checks passed"
