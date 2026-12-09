#!/usr/bin/env python3
"""Rebuilds the x86_64 system cryptex image from the Tahoe installer's RIDIFF10 patch with Apple's own
RawImagePatch (libParallelCompression). Option struct, read from the function: 0x10 input path, 0x18 output
path, 0x20 patch path, 0x28 flags, 0x2c threads, 0x30 verbosity. A single-variant patch is a full replacement,
so no input image is needed.

usage: ridiff_apply.py ZIP MEMBER PATCH_OUT IMAGE_OUT
"""
import ctypes, shutil, sys, zipfile

zpath, member, patch, out = sys.argv[1:5]
with zipfile.ZipFile(zpath) as z, z.open(member) as src, open(patch, 'wb') as dst:
    shutil.copyfileobj(src, dst, 16 << 20)
print('patch copied', flush=True)

class Opts(ctypes.Structure):
    _fields_ = [('s0', ctypes.c_void_p), ('s1', ctypes.c_void_p), ('inp', ctypes.c_char_p), ('out', ctypes.c_char_p),
                ('patch', ctypes.c_char_p), ('flags', ctypes.c_uint32), ('threads', ctypes.c_int32),
                ('verbose', ctypes.c_int32), ('pad', ctypes.c_uint8 * 200)]

lib = ctypes.CDLL('/usr/lib/libParallelCompression.dylib')
lib.RawImagePatch.argtypes = [ctypes.POINTER(Opts)]
lib.RawImagePatch.restype = ctypes.c_long
o = Opts()
o.out, o.patch, o.verbose = out.encode(), patch.encode(), 2
rc = lib.RawImagePatch(ctypes.byref(o))
print('RawImagePatch ->', rc, flush=True)
sys.exit(0 if rc >= 0 else 1)
