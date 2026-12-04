d = bytearray(open('/home/stela/m27kc/try4p.bin', 'rb').read())
assert d[0x8b2b2f] == 0x00
d[0x8b2b2f] = 0x3c
i = d.find(b'<key>HID Game Controller Pointing Driver</key>')
j = d.find(b'</dict>\n\t\t\t\t<key>IOHIDBTCETimeSyncService', i)
blk = bytes(d[i:j])
new = blk.replace(b'<integer size="64">5</integer>', b'<integer size="64">6</integer>', 1)
new = new.replace(b'<integer size="64">4</integer>', b'<integer size="64">2</integer>', 1)
new = new.replace(b'<key>HIDDefaultBehavior</key>', b'<key>XIDDefaultBehavior</key>', 1)
new = new.replace(b'<key>IOMatchDefer</key>', b'<key>XOMatchDefer</key>', 1)
assert len(new) == len(blk) and new != blk
d[i:j] = new
open('/tmp/xa/xkc_rn.bin', 'wb').write(d)
k = bytearray(open('/tmp/xa/xkernel', 'rb').read())
off = 0x628f10
print('kernel bytes at 0x628f10:', k[off:off + 8].hex())
assert k[off:off + 4] == bytes.fromhex('554889e5')
k[off:off + 3] = bytes.fromhex('31c0c3')
open('/tmp/xa/xkernel_rn', 'wb').write(k)
print('ok')
