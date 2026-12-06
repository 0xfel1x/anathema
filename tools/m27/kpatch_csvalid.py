#!/usr/bin/env python3
"""Let csops hand out the code signing identity / team id of processes not marked CS_SIGNED (27.3, 26C5056a kernel).

In csops_internal (static, between _csops and _csops_audittoken) CS_OPS_IDENTITY/TEAMID return ENOENT unless the
process has a cs blob AND csflags has CS_SIGNED (0x20000000). Without AMFI nothing sets CS_SIGNED (processes only
get CS_VALID, csops status = 0x1), so every SecTaskCopySigningIdentifier() fails: containermanagerd answers
NOT_CODESIGNED, the user tccd gets no base directory and _os_crash()es. The `andl $0x20000000,%edx; je ENOENT`
after the blob NULL check becomes `andl; nop6` (the blob check stays). The loader already does the same for
the entitlements op ("csops: let programs read their own entitlements").
(b273v tried the four CS_VALID gates instead: no effect, CS_VALID is set.)

usage: kpatch_csvalid.py IN_KERNEL OUT_KERNEL
"""
import struct, sys

SITES = [0xffffff80007fdd16]
NOP6 = bytes.fromhex('660f1f440000')


def fileoff(d, va):
    ncmds = struct.unpack_from('<I', d, 16)[0]
    off = 32
    for _ in range(ncmds):
        cmd, sz = struct.unpack_from('<II', d, off)
        if cmd == 0x19:
            vm, vs, fo, fs = struct.unpack_from('<4Q', d, off + 24)
            if vm <= va < vm + fs:
                return fo + va - vm
        off += sz
    raise ValueError(hex(va))


d = bytearray(open(sys.argv[1], 'rb').read())
for va in SITES:
    o = fileoff(d, va)
    assert d[o - 6:o] == bytes.fromhex('81e200000020'), (hex(va), d[o - 6:o].hex())
    if d[o:o + 2] == b'\x0f\x84':
        new = NOP6
    elif d[o] == 0x74:
        new = b'\x66\x90'
    else:
        raise SystemExit(f'{va:#x}: not a je: {d[o:o + 6].hex()}')
    print(f'{va:#x} file {o:#x}: {d[o:o + len(new)].hex()} -> {new.hex()}')
    d[o:o + len(new)] = new
open(sys.argv[2], 'wb').write(d)
