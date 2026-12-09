#!/usr/bin/env python3
"""Turns off the three IOKit personalities that wait without a timeout for an Apple SMC once ACPI has an
embedded controller (PNP0C09): AppleUSBHostResourcesTypeC, AppleUSBHostResourcesTypeCBPC and
AppleBusPowerController (see summythq/anathema#31, which drops them when the collection is linked).

This edits an already linked xkc.bin in place instead: in each of those personality dicts the provider class
IOResources becomes XXResources, a class that does not exist, so the personality never matches. Same length,
so every offset in the collection stays where it is. The plain AppleUSBHostResources personality is left alone
and matches instead.

usage: disable_smc_personalities.py IN.bin OUT.bin
"""
import re
import sys

NAMES = (b"AppleUSBHostResourcesTypeC", b"AppleUSBHostResourcesTypeCBPC", b"AppleBusPowerController")
OLD = b"<key>IOProviderClass</key>"
VAL_OLD = b"<string>IOResources</string>"
VAL_NEW = b"<string>XXResources</string>"


def main():
    src, dst = sys.argv[1], sys.argv[2]
    data = bytearray(open(src, "rb").read())
    done = []
    for name in NAMES:
        for m in re.finditer(rb"<key>" + re.escape(name) + rb"</key>\s*<dict>", data):
            end = data.find(b"</dict>", m.end())
            body = data[m.end():end]
            # the personality's own IOClass must be the name, so a dict that only mentions it is not touched
            if b"<string>" + name + b"</string>" not in body:
                continue
            k = body.find(OLD)
            if k < 0:
                sys.exit(f"{name.decode()} at {m.start()}: no IOProviderClass")
            v = body.find(VAL_OLD, k)
            nxt = body.find(b"<key>", k + len(OLD))
            if v < 0 or (nxt >= 0 and v > nxt):
                sys.exit(f"{name.decode()} at {m.start()}: provider class is not IOResources")
            at = m.end() + v
            data[at:at + len(VAL_OLD)] = VAL_NEW
            done.append((name.decode(), at))
    if not done:
        sys.exit("nothing patched")
    open(dst, "wb").write(data)
    for name, at in done:
        print(f"{name}: IOResources -> XXResources at offset {at}")


if __name__ == "__main__":
    main()
