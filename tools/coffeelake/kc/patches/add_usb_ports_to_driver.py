#!/usr/bin/env python3
"""Puts the test machine's (HP ProDesk 400 G5 Mini) USB port table straight into the AppleIntelCNLUSBXHCI personality of a linked xkc.bin.

IOKit copies a matching personality's keys into the driver object it creates, so the xHCI driver then has
"ports" and "port-count" from the moment it starts. AppleUSBXHCIPCI's createPort reads "ports" from itself and,
when it is there, takes each port from it instead of from ACPI. A separate AppleUSBHostMergeProperties
personality (add_usb_portmap.py) only merges the table after the driver has registered, which can be too late:
on the test machine every port was still "not created" with it.

Same table as add_usb_portmap.py: HS01..HS14 (port numbers 1..14), port-count 22. The personality also matches
the 9ded and 06ed controllers of other machines; this is a test collection for one stick.

usage: add_usb_ports_to_driver.py IN.bin OUT.bin
"""
import base64
import struct
import sys

HS_PORTS = range(1, 15)
PORT_COUNT = 22
PLIST_LIMIT = 0x7E000  # the loader's sandbox stand-in table starts at plist_off + 0x7e000


def le32(v):
    return base64.b64encode(struct.pack("<I", v)).decode()


def table():
    ports = "".join(
        f"<key>HS{n:02d}</key><dict><key>UsbConnector</key><integer size=\"64\">3</integer>"
        f"<key>usb-port-number</key><data>{le32(n)}</data></dict>"
        for n in HS_PORTS
    )
    return (f"<key>port-count</key><data>{le32(PORT_COUNT)}</data><key>ports</key><dict>{ports}</dict>").encode()


def main():
    src, dst = sys.argv[1], sys.argv[2]
    d = bytearray(open(src, "rb").read())
    if d[:6] != b"ANAXKC":
        sys.exit("not an xkc.bin")
    _, _, plist_off, plist_len, _, _, _ = struct.unpack_from("<7Q", d, 8)
    p0 = 64 + plist_off
    plist = bytes(d[p0:p0 + plist_len])
    key = b"<key>AppleIntelCNLUSBXHCI</key>"
    if plist.count(key) != 1:
        sys.exit("AppleIntelCNLUSBXHCI personality not found exactly once")
    at = plist.index(key) + len(key)
    dict_open = plist.index(b"<dict>", at) + len(b"<dict>")
    if plist[at:dict_open].strip() != b"<dict>":
        sys.exit("unexpected XML after the personality key")
    body_end = plist.index(b"</dict>", dict_open)
    if b"<key>ports</key>" in plist[dict_open:body_end]:
        sys.exit("ports already present")
    ins = table()
    new_plist = plist[:dict_open] + ins + plist[dict_open:]
    if len(new_plist) > PLIST_LIMIT:
        sys.exit("plist would run into the sandbox table")
    if any(d[p0 + plist_len:p0 + len(new_plist)]):
        sys.exit("the space after the plist is not empty")
    d[p0:p0 + len(new_plist)] = new_plist
    struct.pack_into("<Q", d, 32, len(new_plist))
    open(dst, "wb").write(d)
    print(f"inserted {len(ins)} bytes, plist_len {plist_len:#x} -> {len(new_plist):#x}")


if __name__ == "__main__":
    main()
