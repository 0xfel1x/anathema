#!/usr/bin/env python3
"""Teaches the recovery's launchd which XPC services the newly added GPU frameworks carry.

launchd keeps a framework -> XPC service table in /System/Library/xpc/launchd.plist (SystemLibraryTreeState,
"_serviceBundles"). A framework listed there with no services gets none, even if they are on disk: the recovery
lists Metal with none (it ships no MTLCompilerService), so after GPU stage 2 WindowServer's lookups of
com.apple.MTLCompilerService failed with "No such process" and WindowServer kept restarting (black screen, mouse
alive). For every framework binary in the full OS's table whose service bundles all exist on the recovery volume
(after install_gpu.py), the recovery's entry is set to the full OS's entry, Apple's own data. Nothing else changes.

usage: patch_launchd_cache.py RECOVERY_PLIST FULLOS_PLIST VOLUME_ROOT_OR_MANIFEST OUT_PLIST
VOLUME_ROOT_OR_MANIFEST: the mounted recovery volume, or manifest.tsv plus the recovery's own tree (see below).
"""
import os, plistlib, sys

rec_p, full_p, vol, out = sys.argv[1:5]
rec = plistlib.load(open(rec_p, 'rb'))
full = plistlib.load(open(full_p, 'rb'))
rt, ft = rec['SystemLibraryTreeState'], full['SystemLibraryTreeState']

if vol.endswith('.tsv'):   # on the Mac: what the volume holds after install_gpu.py = recovery image + manifest
    import functools, subprocess
    staged = {'/' + l.split('\t')[4].rstrip('\n') for l in open(vol)}
    MEDIA, IMAGE = os.environ['ANATHEMA_MEDIA'], os.environ['RECOVERY_IMAGE']

    @functools.lru_cache(None)
    def listing(d):
        r = subprocess.run([MEDIA, 'fsls', IMAGE, d], capture_output=True, text=True)
        return {l.split()[-1] for l in r.stdout.splitlines() if l.strip()} if r.returncode == 0 else set()
    exists = lambda p: p in staged or os.path.basename(p) in listing(os.path.dirname(p))
else:
    exists = lambda p: os.path.lexists(os.path.join(vol, p.lstrip('/')))

GPU = ('/Metal.framework/', '/OpenGL.framework/', '/MetalPerformanceShaders.framework/', '/CoreDisplay.framework/',
       '/IOSurface.framework/', '/GPUSupport.framework/', '/GPUCompiler.framework/', '/MTLCompiler.framework/',
       '/IOAccelerator.framework/', '/IOGPU.framework/', '/AppleGVA.framework/', '/AppleGVACore.framework/',
       '/IOSurfaceAccelerator.framework/')
changed = 0
for fw, entry in sorted(ft.items()):
    if not any(g in fw for g in GPU):
        continue
    bundles = entry.get('_serviceBundles', [])
    if rt.get(fw) == entry:
        continue
    missing = [b['_executablePath'] for b in bundles if not exists(b['_executablePath'])]
    if missing:
        print(f'skip {fw}: service not on the volume: {missing}')
        continue
    if fw not in rt and not bundles:
        continue   # uncached and service-less: nothing to teach
    print(f'{fw}: {len(rt.get(fw, {}).get("_serviceBundles", [])) if fw in rt else "new"} -> '
          f'{[b["_infoPlist"]["CFBundleIdentifier"] for b in bundles]}')
    rt[fw] = entry
    changed += 1
if not changed:
    sys.exit('nothing to change')
with open(out, 'wb') as f:
    plistlib.dump(rec, f, fmt=plistlib.FMT_BINARY, sort_keys=False)
print(f'{changed} framework entries updated -> {out}')
