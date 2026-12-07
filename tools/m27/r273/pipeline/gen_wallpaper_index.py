#!/usr/bin/env python3
"""Generate the user's wallpaper store Index.plist: a static Electric Blue picture through the image extension.

usage: gen_wallpaper_index.py OUT

Same content as fix273wn's Index.plist (decoded and checked against it): the image extension decodes `Configuration`
as WallpaperImageCore.ImageWallpaperConfiguration {placement: Int32 (4 = FillScreen), backgroundColor: {components,
colorSpace: bplist of CGColorSpaceCopyPropertyList}} when `Files` is non-empty. The VM can't render aerials (no GPU,
no network), so the default aerial must be replaced. No host data (paths, bookmarks) is involved.
"""
import datetime, plistlib, sys

PICTURE = 'file:///System/Library/Desktop%20Pictures/Solid%20Colors/Electric%20Blue.png'


def bpl(v):
    return plistlib.dumps(v, fmt=plistlib.FMT_BINARY)


def content():
    cfg = bpl({'placement': 4,
               'backgroundColor': {'components': [0.2549019607843137, 0.4117647058823529, 0.6666666666666666, 1.0],
                                   'colorSpace': bpl('kCGColorSpaceGenericRGB')}})
    opts = bpl({'values': {'placement': {'picker': {'_0': {'id': 'FillScreen'}}}}})
    when = datetime.datetime(2026, 12, 6, 22, 0, 0)
    return {'Linked': {'Content': {'Choices': [{'Configuration': cfg, 'Files': [{'relative': PICTURE}],
                                                'Provider': 'com.apple.wallpaper.extension.image'}],
                                   'EncodedOptionValues': opts, 'Shuffle': '$null'},
                       'LastSet': when, 'LastUse': when},
            'Type': 'linked'}


def main():
    out = sys.argv[1]
    d = {'AllSpacesAndDisplays': content(), 'Displays': {}, 'Spaces': {}, 'SystemDefault': content()}
    open(out, 'wb').write(bpl(d))
    print('wrote', out)


if __name__ == '__main__':
    main()
