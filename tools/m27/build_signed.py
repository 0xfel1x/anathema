#!/usr/bin/env python3
"""Overlay tar of the Tahoe stand-ins whose imports were patched weak, re-signed ad hoc (entitlements kept):
the patched bytes no longer match Apple's page hashes and the kernel kills the process on page-in."""
import os, io, stat, subprocess, sys, tarfile, tempfile
import machox

W = os.path.dirname(os.path.abspath(__file__))
SRCS = [os.path.join(W, 'tahoe_x86'), os.path.join(W, 'tahoe_x86b')]
TPL = 'System/Library/Templates/Data/'
exports = set(l.rstrip('\n') for l in open(os.path.join(W, 'exports_all.txt')))


def owner_of(rel):
    for p in ('/' + rel, '/System/Library/Templates/Data/' + rel):
        try:
            return os.lstat(p)
        except OSError:
            pass
    return None


def identity(thin, tmp):
    """(identifier, path of an entitlements plist or None) from a thin slice's original signature"""
    p = os.path.join(tmp, 'orig')
    open(p, 'wb').write(thin)
    d = subprocess.run(['codesign', '-d', '-v', p], capture_output=True, text=True).stderr
    ident = next((l.split('=', 1)[1] for l in d.splitlines() if l.startswith('Identifier=')), None)
    x = subprocess.run(['codesign', '-d', '--entitlements', '-', '--xml', p], capture_output=True).stdout
    ents = None
    if x.strip().startswith(b'<?xml') or x.strip().startswith(b'<plist'):
        ents = os.path.join(tmp, 'ents.plist')
        open(ents, 'wb').write(x)
    return ident, ents


def main():
    tf = tarfile.open(fileobj=sys.stdout.buffer, mode='w|', format=tarfile.PAX_FORMAT)
    n = bad = 0
    tmp = tempfile.mkdtemp()
    for src in SRCS:
        for dirpath, _d, files in os.walk(src):
            for fn in files:
                a = os.path.join(dirpath, fn)
                st0 = os.lstat(a)
                if not stat.S_ISREG(st0.st_mode):
                    continue
                os.chmod(a, st0.st_mode | 0o400)
                data = open(a, 'rb').read()
                os.chmod(a, st0.st_mode)
                if not machox.kind(data[:8]):
                    continue
                t = machox.x86_slice(data)
                if t is None:
                    continue
                missing = {s for s, weak in machox.imports(t).items() if not weak and s not in exports}
                if not missing:
                    continue
                rel = os.path.relpath(a, src)
                dst = rel[len(TPL):] if rel.startswith(TPL) else rel
                # read the identifier and entitlements from Apple's signature before weakening: once the
                # bytes change the signature no longer validates and codesign cannot preserve them
                ident, ents = identity(t, tmp)
                t, _c = machox.weaken(t, missing)
                p = os.path.join(tmp, 'bin')
                open(p, 'wb').write(t)
                cmd = ['codesign', '-f', '-s', '-', '-i', ident or os.path.basename(dst)]
                if ents:
                    cmd += ['--entitlements', ents]
                r = subprocess.run(cmd + [p], capture_output=True, text=True)
                if r.returncode != 0:
                    bad += 1
                    sys.stderr.write(f'sign failed {dst}: {r.stderr.strip()[:120]}\n')
                    continue
                signed = open(p, 'rb').read()
                st = owner_of(dst) or st0
                ti = tarfile.TarInfo(dst)
                ti.mode, ti.uid, ti.gid, ti.mtime = stat.S_IMODE(st.st_mode), st.st_uid, st.st_gid, int(st.st_mtime)
                if owner_of(dst) is None:
                    ti.uid = ti.gid = 0
                ti.size = len(signed)
                tf.addfile(ti, io.BytesIO(signed))
                n += 1
    tf.close()
    sys.stderr.write(f'signed {n}, failed {bad}\n')


if __name__ == '__main__':
    main()
