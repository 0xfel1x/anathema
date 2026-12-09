#!/usr/bin/env python3
"""Stage 2b: what the Metal compiler and WindowServer's colour handling still missed in the recovery.

- MetalPerformancePrimitives.framework (on-disk parts; MTLCompilerService logged "Failed to find ... bundle")
- colorsyncd + colorsync.displayservices with their LaunchDaemons and sandbox profiles (WindowServer:
  "invalid connection: com.apple.colorsync.displayservices", "display profile info list is NULL")
- /System/Library/ColorSync and ColorSync.framework parts the recovery lacks
Only paths the recovery does not have are staged; Mach-O files get 0755 (aa extract leaves everything 0644).

usage: make_stage2.py PAYLOAD_ROOT RECOVERY_IMAGE ANATHEMA_MEDIA STAGE MANIFEST
PAYLOAD_ROOT may hold more of the payload: only the paths above and their parent folders are read.
"""
import functools, hashlib, os, re, shutil, stat, subprocess, sys

payload, image, media, stage, manifest = sys.argv[1:6]
WANT = re.compile(r'^(System/Library/Frameworks/MetalPerformancePrimitives\.framework|usr/libexec/colorsync'
                  r'|System/Library/Sandbox/Profiles/(colorsyncd|com\.apple\.colorsync)|System/Library/ColorSync/'
                  r'|System/Library/Frameworks/ColorSync\.framework/)')


@functools.lru_cache(None)
def listing(d):
    r = subprocess.run([media, 'fsls', image, d], capture_output=True, text=True)
    return {l.split()[-1] for l in r.stdout.splitlines() if l.strip()} if r.returncode == 0 else set()


def in_recovery(rel):
    p = '/' + rel
    return os.path.basename(p) in listing(os.path.dirname(p))


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


walked = []
for d, dirs, files in os.walk(payload):
    dirs.sort()
    for n in sorted(dirs) + sorted(files):
        walked.append(os.path.relpath(os.path.join(d, n), payload))
hits = [r for r in walked if WANT.match(r)]
parents = {'/'.join(r.split('/')[:i]) for r in hits for i in range(1, r.count('/') + 1)}
entries = [(payload, r) for r in walked if WANT.match(r) or r in parents]
for n in ('com.apple.colorsyncd.plist', 'com.apple.colorsync.displayservices.plist'):
    entries.append((payload, 'System/Library/LaunchDaemons/' + n))

if os.path.exists(stage):
    shutil.rmtree(stage)
os.makedirs(stage)
rows, skipped = [], 0
MACHO = (b'\xcf\xfa\xed\xfe', b'\xca\xfe\xba\xbe')
for base, rel in entries:
    if in_recovery(rel):
        skipped += 1
        continue
    src, dst = os.path.join(base, rel), os.path.join(stage, rel)
    st = os.lstat(src)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if stat.S_ISLNK(st.st_mode):
        os.symlink(os.readlink(src), dst); rows.append(('l', '755', 0, os.readlink(src), rel))
    elif stat.S_ISDIR(st.st_mode):
        os.makedirs(dst, exist_ok=True); rows.append(('d', '755', 0, '-', rel))
    else:
        shutil.copyfile(src, dst)
        mode = 0o755 if open(dst, 'rb').read(4) in MACHO else 0o644
        os.chmod(dst, mode)
        rows.append(('f', '%o' % mode, st.st_size, sha(dst), rel))
with open(manifest, 'w') as m:
    for r in rows:
        m.write('\t'.join(map(str, r)) + '\n')
print(f'{len(rows)} new entries, {skipped} already in the recovery')
for r in rows:
    if r[0] == 'f' and (r[1] == '755' or 'LaunchDaemons' in r[4] or r[4].endswith('.sb')):
        print('  ', r[1], r[4])
