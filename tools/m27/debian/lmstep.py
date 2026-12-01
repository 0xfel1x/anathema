import socket, struct, sys, time
class R:
    def __init__(s, port=1234):
        s.s = socket.create_connection(('127.0.0.1', port))
    def send(s, p):
        s.s.sendall(b'$' + p.encode() + b'#%02x' % (sum(p.encode()) & 0xff)); return s.recv()
    def recv(s):
        while True:
            ch = s.s.recv(1)
            if not ch: raise SystemExit('closed')
            if ch == b'$': break
        buf = b''
        while True:
            ch = s.s.recv(1)
            if ch == b'#': s.s.recv(2); break
            buf += ch
        s.s.sendall(b'+'); return buf.decode()
LOG, OUT = sys.argv[1], sys.argv[2]
while b'm27diag: up' not in open(LOG, 'rb').read(): time.sleep(2)
r = R()
print('stop', r.send('?')); sys.stdout.flush()
def regs():
    g = r.send('g'); return [struct.unpack('<Q', bytes.fromhex(g[k*16:k*16+16]))[0] for k in range(17)]
def mem(a, n):
    m = r.send('m%x,%x' % (a, n))
    return None if m.startswith('E') or not m else bytes.fromhex(m)
ENTRY, RET = 0xffffff8000880ca0, 0xffffff80007d6033
print('bp', r.send('Z1,%x,1' % ENTRY)); sys.stdout.flush()
seen = 0
while True:
    r.send('c'); seen += 1
    g = regs(); imgp = g[5]
    hit = None
    blob = mem(imgp, 0x300) or b''
    for k in range(0, len(blob), 8):
        p, = struct.unpack_from('<Q', blob, k)
        if p >> 40 != 0xffffff: continue
        s = mem(p, 0x100)
        if s and (b'loginwindow' in s or b'/lwH' in s):
            hit = (k, s.split(b'\0')[0][:120]); break
    if not hit:
        if seen % 50 == 0: print('execs seen', seen); sys.stdout.flush()
        continue
    print('target exec', hit, 'after', seen); sys.stdout.flush()
    r.send('z1,%x,1' % ENTRY)
    f = open(OUT, 'w'); n = 0
    while n < 400000:
        g = regs(); rip, rax = g[16], g[0]
        f.write('%x %x\n' % (rip, rax)); n += 1
        if rip == RET:
            print('returned eax', rax & 0xffffffff, 'steps', n); break
        r.send('s')
    f.close(); sys.stdout.flush()
    r.send('D'); break
