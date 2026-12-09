#!/usr/bin/env python3
"""Runs as root (from install_gpu_userspace.sh). Adds the staged GPU stage-2 files to the stick's Tahoe recovery
volume, or takes exactly those files away again.

usage: install_gpu.py install VOLUME STAGE MANIFEST
       install_gpu.py remove  VOLUME MANIFEST

install: every manifest entry is created that the volume does not have yet; nothing that exists is overwritten
(an existing file with other content stops the run). Everything created is root:wheel with the manifest's mode,
and every file is read back and checked against its sha256. The kernel only maps a dyld cache owned by root.
remove: files and links of the manifest are deleted only if they still match it, then its directories if empty.
"""
import hashlib, os, shutil, sys

VOLUME_BUILD = b'<string>25G342</string>'


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def rows(manifest):
    out = []
    for line in open(manifest):
        t, mode, size, ref, rel = line.rstrip('\n').split('\t')
        if rel.startswith('/') or '..' in rel.split('/') or not rel.startswith(('System/', 'usr/')):
            sys.exit(f'bad path in manifest: {rel}')
        out.append((t, int(mode, 8), int(size), ref, rel))
    return out


def check_volume(vol):
    sv = os.path.join(vol, 'System/Library/CoreServices/SystemVersion.plist')
    if not os.path.isfile(sv) or VOLUME_BUILD not in open(sv, 'rb').read():
        sys.exit(f'{vol} is not the Tahoe 25G342 recovery volume')
    if not os.path.isdir(os.path.join(vol, 'System/Installation')):
        sys.exit(f'{vol} has no System/Installation, not a recovery (BaseSystem) volume')


def install(vol, stage, manifest):
    rs = rows(manifest)
    made = 0
    for t, mode, size, ref, rel in rs:
        dst = os.path.join(vol, rel)
        if os.path.lexists(dst):
            if t == 'f' and (os.path.islink(dst) or os.path.getsize(dst) != size or sha(dst) != ref):
                sys.exit(f'{rel} already exists with other content, stopping')
            if t == 'l' and (not os.path.islink(dst) or os.readlink(dst) != ref):
                sys.exit(f'{rel} already exists and is not the expected link, stopping')
            continue
        if t == 'd':
            os.mkdir(dst)
        elif t == 'l':
            os.symlink(ref, dst)
        else:
            tmp = dst + '.anathema-tmp'
            shutil.copyfile(os.path.join(stage, rel), tmp)
            os.replace(tmp, dst)
            print(f'  {rel} ({size / 1e6:.1f} MB)' if size > 50_000_000 else f'  {rel}', flush=True)
        os.lchown(dst, 0, 0)
        if t != 'l':
            os.chmod(dst, mode)
        made += 1
    os.sync()
    bad = 0
    for t, mode, size, ref, rel in rs:
        dst = os.path.join(vol, rel)
        st = os.lstat(dst)
        if st.st_uid != 0 or st.st_gid != 0:
            print(f'NOT root:wheel: {rel}'); bad += 1
        if t == 'f' and sha(dst) != ref:
            print(f'CHECKSUM WRONG: {rel}'); bad += 1
    if bad:
        sys.exit(f'{bad} problem(s), see above')
    print(f'{made} entries added, all {len(rs)} checked (root:wheel, sha256)')


def remove(vol, manifest):
    rs = rows(manifest)
    gone = 0
    for t, mode, size, ref, rel in reversed(rs):
        dst = os.path.join(vol, rel)
        if not os.path.lexists(dst):
            continue
        if t == 'd':
            try:
                os.rmdir(dst); gone += 1
            except OSError:
                print(f'left (not empty): {rel}')
        elif t == 'l':
            if os.path.islink(dst) and os.readlink(dst) == ref:
                os.unlink(dst); gone += 1
        elif not os.path.islink(dst) and os.path.getsize(dst) == size and sha(dst) == ref:
            os.unlink(dst); gone += 1
        else:
            print(f'left (changed since install): {rel}')
    os.sync()
    print(f'{gone} entries removed')


def main():
    if os.geteuid() != 0:
        sys.exit('run as root')
    if len(sys.argv) == 5 and sys.argv[1] == 'install':
        check_volume(sys.argv[2]); install(sys.argv[2], sys.argv[3], sys.argv[4])
    elif len(sys.argv) == 4 and sys.argv[1] == 'remove':
        check_volume(sys.argv[2]); remove(sys.argv[2], sys.argv[3])
    else:
        sys.exit(__doc__)


if __name__ == '__main__':
    main()
