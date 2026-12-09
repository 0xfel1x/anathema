#!/usr/bin/env python3
"""Adds a USB port map for the test machine's (HP ProDesk 400 G5 Mini) chipset xHCI (ACPI name XHC, 8086:a36d) to a linked xkc.bin.

Without a map, AppleUSBXHCIPCI rejects every port of this controller ("port N not created", "powering off unused
port N"), then powers the controller off, so no USB device ever shows up and the kernel waits for its root device.

The map is one more AppleUSBHostMergeProperties personality, in the same form as Apple's own maps in
com.apple.driver.usb.AppleUSBHostPlatformProperties (iMacPro1,1-XHC1 and others): IONameMatch XHC, provider
AppleUSBXHCIPCI, and IOProviderMergeProperties with port-count and ports. It lists the USB 2 ports HS01..HS14
(port numbers 1..14), which stays under the driver's 15 port limit. USB 3 devices then run at USB 2 speed.

The personality is inserted into the prelink info plist, which grows into the zero padding after it, and the
plist length in the 64-byte xkc header is updated. Nothing else in the file moves.

usage: add_usb_portmap.py IN.bin OUT.bin
"""
import struct
import sys

NAME = "HPProDesk-XHC"
HS_PORTS = range(1, 15)
PORT_COUNT = 22  # ports 1..16 are USB 2 (HS01..HS14, USR01, USR02), 17..22 USB 3 (SS01..SS06)
# the loader puts the sandbox stand-in table at plist_off + 0x7e000; the plist must end before it
PLIST_LIMIT = 0x7E000


def b64le32(v):
    import base64
    return base64.b64encode(struct.pack("<I", v)).decode()


def personality():
    ports = "".join(
        f"<key>HS{n:02d}</key><dict><key>UsbConnector</key><integer size=\"64\">3</integer>"
        f"<key>usb-port-number</key><data>{b64le32(n)}</data></dict>"
        for n in HS_PORTS
    )
    return (
        f"<key>{NAME}</key><dict>"
        "<key>CFBundleIdentifier</key><string>com.apple.driver.AppleUSBHostMergeProperties</string>"
        "<key>IOClass</key><string>AppleUSBHostMergeProperties</string>"
        "<key>IONameMatch</key><string>XHC</string>"
        "<key>IOProviderClass</key><string>AppleUSBXHCIPCI</string>"
        "<key>IOProviderMergeProperties</key><dict>"
        f"<key>port-count</key><data>{b64le32(PORT_COUNT)}</data>"
        f"<key>ports</key><dict>{ports}</dict>"
        "</dict></dict>"
    ).encode()


def main():
    src, dst = sys.argv[1], sys.argv[2]
    d = bytearray(open(src, "rb").read())
    if d[:6] != b"ANAXKC":
        sys.exit("not an xkc.bin")
    base, kext_bytes, plist_off, plist_len, _, _, blob_len = struct.unpack_from("<7Q", d, 8)
    p0 = 64 + plist_off
    plist = bytes(d[p0:p0 + plist_len])
    if NAME.encode() in plist:
        sys.exit("map already present")
    anchor = b"<key>iMacPro1,1-XHC1</key>"
    if plist.count(anchor) != 1:
        sys.exit("anchor personality not found exactly once")
    ins = personality()
    new_plist = plist.replace(anchor, ins + anchor)
    if len(new_plist) > PLIST_LIMIT:
        sys.exit("plist would run into the sandbox table")
    pad = d[p0 + plist_len:p0 + len(new_plist)]
    if any(pad):
        sys.exit("the space after the plist is not empty")
    d[p0:p0 + len(new_plist)] = new_plist
    struct.pack_into("<Q", d, 32, len(new_plist))
    open(dst, "wb").write(d)
    print(f"inserted {len(ins)} bytes, plist_len {plist_len:#x} -> {len(new_plist):#x}")


if __name__ == "__main__":
    main()
