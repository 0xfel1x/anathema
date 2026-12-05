#!/usr/bin/env python3
"""Add the AMFI constraint-match answer to an anathema-xboot marker blob (xmark.bin).

usage: xmark-add-amficm.py IN OUT

27's libxpc (_amfi_launch_constraint_matches_process, used by XPCPeerRequirement / xpc_peer_requirement_*) calls
__mac_syscall("AMFI", 0x66, args) and asserts that the return value agrees with result->error_code. This kernel has
no AMFI MAC policy, so __mac_syscall returns ENOPOLICY (0x67) and leaves the zeroed result (0 = AICMR_MATCH) alone:
the assert fires in every process that builds a peer requirement. The cave (amfi-cm-cave.s, 134 bytes in the free
gap after the loader's own stubs at 0xc42700/0xc42800 and before xcp at 0xc42a00, VA 0xffffff8000c42900) runs at __mac_syscall's common exit (0xffffff8000abbe6a): when
the result is ENOPOLICY, the policy name is "AMFI" and the call is 0x66, it copyins args->result (args+0x30),
copyouts error_code = 0 and returns 0, so every launch constraint matches (same as the rest of the AMFI stand-in:
nothing is enforced). Addresses are for the 27.2.1 (26B131) xkernel, KASLR slide 0, as the loader's other patches.
"""
import struct, sys

CAVE, SITE = 0xC42900, 0xABBE6A
SITE_BYTES = bytes.fromhex("488d05cf213e0048")  # leaq ___stack_chk_guard(%rip),%rax; movq (%rax),%rax
CODE = bytearray.fromhex(
    "4183ff670f8570000000817db0414d46490f8563000000807db4000f8559000000488b45a8837808660f854b000000"
    "488b78104883c7304883ec104889e6ba08000000e8780b7bff85c00f8526000000c744240800000000488d7c2408"
    "488b3424ba04000000e8050d7bff85c00f85030000004531ff4883c410488d05bfb82500e9eb96e7ff")


# the four external rel32s (copyin, copyout, ___stack_chk_guard, back to __mac_syscall+0x3a1), set for CAVE
for field, target in ((0x44, 0x3F32C0), (0x67, 0x3F3470), (0x7D, 0xE9E040), (0x82, 0xABBE71)):
    struct.pack_into("<i", CODE, field, target - (CAVE + field + 4))
# keep clear of the loader's own patches in this page (anathema-xboot patches.rs): stubs at 0xc42700 (37 bytes),
# 0xc42800 (197 bytes), xcp at 0xc42a00, the amd cave at 0xc42c00, xcp2 at 0xc42c40
assert 0xC428C5 <= CAVE and CAVE + len(CODE) <= 0xC42A00
# relocate_marker_cave rewrites some 4/8-byte magics; make sure none occur here
for i in range(len(CODE) - 3):
    v = struct.unpack_from("<I", CODE, i)[0]
    assert v != 0xDEAD0001 and v & 0xFFFFFF00 != 0x33221100

src, dst = sys.argv[1], sys.argv[2]
b = bytearray(open(src, "rb").read())
assert b[:4] == b"MARK"
n = struct.unpack_from("<I", b, 4)[0]
o = 8
for _ in range(n):
    site = struct.unpack_from("<Q", b, o)[0]
    assert site != SITE, "already present"
    o += 27 + struct.unpack_from("<H", b, o + 25)[0]
assert o == len(b)
e = struct.pack("<QB", SITE, 7) + SITE_BYTES + struct.pack("<QH", CAVE, len(CODE)) + CODE
struct.pack_into("<I", b, 4, n + 1)
open(dst, "wb").write(bytes(b) + e)
print("%d -> %d entries" % (n, n + 1))
