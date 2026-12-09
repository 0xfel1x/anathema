#!/usr/bin/env python3
"""Sets Disabled = true in launchd plists of the mounted recovery volume, rewriting each file in place (same inode,
so it keeps its owner and mode). A plist that already has it is left alone.
usage: disable_daemons.py VOLUME NAME.plist...   (names under System/Library/LaunchDaemons)
"""
import plistlib, sys

vol = sys.argv[1]
for name in sys.argv[2:]:
    p = f'{vol}/System/Library/LaunchDaemons/{name}'
    with open(p, 'r+b') as f:
        raw = f.read()
        pl = plistlib.loads(raw)
        if pl.get('Disabled') is True:
            print(f'{name}: already disabled')
            continue
        pl['Disabled'] = True
        f.seek(0)
        f.write(plistlib.dumps(pl, fmt=plistlib.FMT_BINARY if raw.startswith(b'bplist') else plistlib.FMT_XML))
        f.truncate()
    print(f'{name}: disabled')
