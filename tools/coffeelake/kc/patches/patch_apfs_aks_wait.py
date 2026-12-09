#!/usr/bin/env python3
"""summythq/anathema#38 on an already linked xkc.bin: apfs must not wait for AppleKeyStore.

apfs' AKS_service(const char *) asks the platform expert for "AKSFileVaultServices" / "AKSFileSystemKeyServices"
with waitForFunction = true. AppleKeyStore, which publishes them, is not in the collection, so the wait never ends.
On the test machine the internal NVMe holds a macOS install, and recovery's mount of it would hang there.

AKS_service is found as the one function that every lea of "AKSFileVaultServices" / "AKSFileSystemKeyServices"
in apfs is passed to; at AKS_service+0xbd the expected `mov edx, 1` (ba 01 00 00 00) becomes `mov edx, 0`, the
same byte #38 changes. Relaxation: encrypted volumes cannot be opened and stay locked; nothing is unlocked.

usage: patch_apfs_aks_wait.py IN.bin OUT.bin
"""
import collections
import struct
import sys


def main():
    src, dst = sys.argv[1], sys.argv[2]
    d = bytearray(open(src, "rb").read())
    if d[:6] != b"ANAXKC":
        sys.exit("not an xkc.bin")
    end = 64 + struct.unpack_from("<Q", d, 16)[0]  # kext bytes

    def cstrs(needle):
        out, i = [], d.find(needle)
        while i >= 0:
            if d[i - 1] == 0:
                out.append(i)
            i = d.find(needle, i + 1)
        return out

    strs = set(cstrs(b"AKSFileVaultServices\x00") + cstrs(b"AKSFileSystemKeyServices\x00"))
    targets = collections.Counter()
    for p in range(64, end - 7):
        if d[p] in (0x48, 0x4C) and d[p + 1] == 0x8D and (d[p + 2] & 0xC7) == 5:
            if p + 7 + struct.unpack_from("<i", d, p + 3)[0] in strs:
                for q in range(p + 7, p + 40):
                    if d[q] == 0xE8:
                        targets[q + 5 + struct.unpack_from("<i", d, q + 1)[0]] += 1
                        break
    fn, uses = targets.most_common(1)[0]
    if uses < 10 or d[fn:fn + 4] != b"\x55\x48\x89\xe5":
        sys.exit(f"AKS_service not found reliably ({uses} uses at {fn:#x})")
    site = fn + 0xBD
    if d[site:site + 5] != b"\xba\x01\x00\x00\x00":
        sys.exit(f"unexpected bytes at AKS_service+0xbd: {d[site:site + 5].hex()}")
    d[site + 1] = 0
    open(dst, "wb").write(d)
    print(f"AKS_service at file offset {fn:#x} ({uses} callers): mov edx, 1 -> mov edx, 0 at {site:#x}")


if __name__ == "__main__":
    main()
