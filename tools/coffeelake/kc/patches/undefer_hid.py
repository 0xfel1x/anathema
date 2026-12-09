#!/usr/bin/env python3
"""USB keyboards and mice without DriverKit, on an already linked xkc.bin (like summythq/anathema#47).

IOUSBHostHIDDevice, IOHIDEventDriver and their SafeBoot twins carry IOMatchDefer in their personalities: they wait for a DriverKit
hand-off. On the test machine's Tahoe recovery (dk=0x8001) that never bound anything; the recovery's
"connect a keyboard or mouse" assistant stayed up with a USB keyboard and mouse plugged in. Per #47, on a real
A520 board the Tahoe recovery's keyboard and mouse worked once these personalities had no IOMatchDefer.

IOUSBHostHIDDevice itself only matches boot keyboards ("Generic Keyboard"); mice and every other HID interface
(subclass 0, protocol 2) are matched by IOUSBHostHIDDeviceSafeBoot, so both twins are in the collection and
undeferred, as in #47 (a Razer mouse dongle showed up as a USB device but got no IOHIDInterface without them).

Inside the kexts IOUSBHostHIDDevice.kext, IOHIDEventDriver.kext and the two SafeBoot twins (found by their _PrelinkBundlePath, which
sorts after IOKitPersonalities in each kext's dict), every <key>IOMatchDefer</key> becomes
<key>XOMatchDefer</key>: same length, a key nothing reads, so those personalities match at once.

usage: undefer_hid.py IN.bin OUT.bin
"""
import re
import struct
import sys

KEXTS = (b"IOUSBHostHIDDevice.kext", b"IOHIDEventDriver.kext", b"IOUSBHostHIDDeviceSafeBoot.kext", b"IOHIDEventDriverSafeBoot.kext")
OLD, NEW = b"<key>IOMatchDefer</key>", b"<key>XOMatchDefer</key>"


def main():
    src, dst = sys.argv[1], sys.argv[2]
    d = bytearray(open(src, "rb").read())
    if d[:6] != b"ANAXKC":
        sys.exit("not an xkc.bin")
    _, _, plist_off, plist_len, _, _, _ = struct.unpack_from("<7Q", d, 8)
    p0 = 64 + plist_off
    plist = bytes(d[p0:p0 + plist_len])
    done = {k: 0 for k in KEXTS}
    for m in re.finditer(re.escape(OLD), plist):
        nxt = re.search(rb"<key>_PrelinkBundlePath</key>\s*<string>([^<]*)</string>", plist[m.end():])
        if not nxt:
            continue
        path = nxt.group(1)
        for k in KEXTS:
            if path.endswith(k):
                d[p0 + m.start():p0 + m.end()] = NEW
                done[k] += 1
    if not all(done.values()):
        sys.exit(f"not every kext had a deferred personality: {done}")
    open(dst, "wb").write(d)
    for k, n in done.items():
        print(f"{k.decode()}: {n} personality(ies) undeferred")


if __name__ == "__main__":
    main()
