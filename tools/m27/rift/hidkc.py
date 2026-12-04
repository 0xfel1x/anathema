import struct, sys

img = sys.argv[1]

kc = open('/tmp/xa/xkc.bin', 'rb').read()
i = kc.find(b'<key>HID Game Controller Pointing Driver</key>')
j = kc.find(b'</dict>\n\t\t\t\t<key>IOHIDBTCETimeSyncService', i)
blk = kc[i:j]
new = blk
new = new.replace(b'<integer size="64">5</integer>', b'<integer size="64">6</integer>', 1)
new = new.replace(b'<integer size="64">4</integer>', b'<integer size="64">2</integer>', 1)
new = new.replace(b'<key>HIDDefaultBehavior</key>', b'<key>XIDDefaultBehavior</key>', 1)
new = new.replace(b'<key>IOMatchDefer</key>', b'<key>XOMatchDefer</key>', 1)
assert len(new) == len(blk)
print(new.decode())
out = kc[:i] + new + kc[j:]
assert len(out) == len(kc)
open('/tmp/xa/xkc_hid.bin', 'wb').write(out)
print('written', len(out))
