#!/usr/bin/env python3
"""Builds stage/ + manifest.tsv: everything GPU stage 2 adds to the stick's Tahoe recovery volume.

Sources: the full-OS x86_64h dyld shared cache from the rebuilt system cryptex (it holds the Intel Metal/GL driver
code, GPUSupport and MTLCompiler; the recovery's own x86_64 cache has none of them), and the on-disk parts of the
Intel GPU bundles and GPU frameworks from the 25G342 payload. Only entries the recovery does not already have are
staged, so nothing of the recovery is ever overwritten.

manifest.tsv: type \t mode(octal) \t size \t sha256 or link target \t path (relative to the volume root)
usage: make_stage.py PAYLOAD_ROOT CRYPTEX_ROOT RECOVERY_ROOT STAGE
"""
import hashlib, os, shutil, stat, sys

payload, cryptex, recovery, stage = sys.argv[1:5]
PREFIXES = [
    'System/Library/Extensions/AppleIntelKBLGraphicsMTLDriver.bundle',
    'System/Library/Extensions/AppleIntelKBLGraphicsGLDriver.bundle',
    'System/Library/Extensions/AppleIntelKBLGraphicsVADriver.bundle',
    'System/Library/Extensions/AppleIntelKBLGraphicsVAME.bundle',
    'System/Library/Extensions/AppleIntelCFLGraphicsVAME.bundle',
    'System/Library/Extensions/AppleIntelGraphicsShared.bundle',
    'System/Library/Frameworks/Metal.framework',
    'System/Library/Frameworks/OpenGL.framework',
    'System/Library/Frameworks/MetalPerformanceShaders.framework',
    'System/Library/Frameworks/CoreDisplay.framework',
    'System/Library/Frameworks/IOSurface.framework',
    'System/Library/PrivateFrameworks/GPUSupport.framework',
    'System/Library/PrivateFrameworks/GPUCompiler.framework',
    'System/Library/PrivateFrameworks/MTLCompiler.framework',
    'System/Library/PrivateFrameworks/IOAccelerator.framework',
    'System/Library/PrivateFrameworks/IOGPU.framework',
    'System/Library/PrivateFrameworks/AppleGVA.framework',
    'System/Library/PrivateFrameworks/AppleGVACore.framework',
    'System/Library/PrivateFrameworks/IOSurfaceAccelerator.framework',
]
CACHE_DIR = 'System/Library/dyld'


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def walk(base, rel):
    top = os.path.join(base, rel)
    if not os.path.lexists(top):
        return
    yield rel
    if os.path.isdir(top) and not os.path.islink(top):
        for d, dirs, files in os.walk(top):
            dirs.sort()
            for n in sorted(dirs) + sorted(files):
                p = os.path.join(d, n)
                yield os.path.relpath(p, base)
                # os.walk does not descend into symlinked dirs (followlinks=False), which is what we want


entries = []
for pre in PREFIXES:
    for rel in walk(payload, pre):
        entries.append((payload, rel))
for n in sorted(os.listdir(os.path.join(cryptex, CACHE_DIR))):
    if n.startswith('dyld_shared_cache_x86_64h'):
        entries.append((cryptex, os.path.join(CACHE_DIR, n)))

if os.path.exists(stage):
    shutil.rmtree(stage)
os.makedirs(stage)
rows, total, skipped = [], 0, 0
for base, rel in entries:
    if os.path.lexists(os.path.join(recovery, rel)):
        skipped += 1
        continue
    src, dst = os.path.join(base, rel), os.path.join(stage, rel)
    st = os.lstat(src)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    mode = stat.S_IMODE(st.st_mode)
    if stat.S_ISLNK(st.st_mode):
        t = os.readlink(src)
        os.symlink(t, dst)
        rows.append(('l', '%o' % 0o755, 0, t, rel))
    elif stat.S_ISDIR(st.st_mode):
        os.makedirs(dst, exist_ok=True)
        rows.append(('d', '%o' % mode, 0, '-', rel))
    elif stat.S_ISREG(st.st_mode):
        shutil.copyfile(src, dst)
        # aa extract left every payload file 0644; Mach-O executables and libraries must be 0755
        if mode == 0o644 and open(dst, 'rb').read(4) in (b'\xcf\xfa\xed\xfe', b'\xca\xfe\xba\xbe'):
            mode = 0o755
        os.chmod(dst, mode)
        total += st.st_size
        rows.append(('f', '%o' % mode, st.st_size, sha(dst), rel))
    else:
        sys.exit(f'unexpected file type: {rel}')
with open(os.path.join(os.path.dirname(os.path.abspath(stage)), 'manifest.tsv'), 'w') as m:
    for r in rows:
        m.write('\t'.join(map(str, r)) + '\n')
print(f'{len(rows)} new entries ({sum(r[0] == "f" for r in rows)} files, {total / 1e9:.2f} GB), {skipped} already in the recovery')
