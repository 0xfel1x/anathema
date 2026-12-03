mod loader;
mod objc;
mod rt;
use anathema_xlat::run::Ctx;
use anathema_xlat::trans::Fetch;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};

extern "C" {
    fn mmap(addr: *mut u8, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut u8;
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, s: *const c_char) -> *mut c_void;
    fn dladdr(a: *const c_void, info: *mut DlInfo) -> c_int;
    fn sel_registerName(s: *const c_char) -> *mut c_void;
    fn exit(code: c_int) -> !;
}

#[repr(C)]
struct DlInfo {
    fname: *const c_char,
    fbase: *mut c_void,
    sname: *const c_char,
    saddr: *mut c_void,
}

const PROT_RW: c_int = 3;
const MAP_PRIVATE_ANON_FIXED: c_int = 0x0002 | 0x1000 | 0x0010;
const MAP_PRIVATE_ANON: c_int = 0x0002 | 0x1000;
const SLIDE: u64 = 0x6000_0000_0000;
const BRK_HOOK: u32 = 0xd400_0001;

core::arch::global_asm!(
    ".globl _anx_call",
    "_anx_call:",
    "push rbp",
    "mov rbp, rsp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "sub rsp, 8",
    "mov r12, rdi",
    "mov r13, rsi",
    "mov r14, rdx",
    "mov r15, r9",
    "mov rax, r8",
    "shl rax, 3",
    "add rax, 15",
    "and rax, -16",
    "sub rsp, rax",
    "xor rbx, rbx",
    "2:",
    "cmp rbx, r8",
    "jae 3f",
    "mov rax, [rcx + rbx*8]",
    "mov [rsp + rbx*8], rax",
    "inc rbx",
    "jmp 2b",
    "3:",
    "movsd xmm0, [r14 + 0]",
    "movsd xmm1, [r14 + 8]",
    "movsd xmm2, [r14 + 16]",
    "movsd xmm3, [r14 + 24]",
    "movsd xmm4, [r14 + 32]",
    "movsd xmm5, [r14 + 40]",
    "movsd xmm6, [r14 + 48]",
    "movsd xmm7, [r14 + 56]",
    "mov rdi, [r13 + 0]",
    "mov rsi, [r13 + 8]",
    "mov rdx, [r13 + 16]",
    "mov rcx, [r13 + 24]",
    "mov r8, [r13 + 32]",
    "mov r9, [r13 + 40]",
    "mov eax, 8",
    "call r12",
    "mov [r15 + 0], rax",
    "mov [r15 + 8], rdx",
    "movsd [r15 + 16], xmm0",
    "movsd [r15 + 24], xmm1",
    "lea rsp, [rbp - 40]",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
);

extern "C" {
    fn anx_call(f: u64, ia: *const u64, fa: *const u64, stk: *const u64, nstk: u64, out: *mut u64);
}

pub struct Image {
    text: Vec<(u64, u64)>,
    lo: u64,
    hi: u64,
    sects: Vec<objc::Sect>,
}

pub struct Guest {
    images: Vec<Image>,
}

impl Guest {
    pub fn in_code(&self, pc: u64) -> bool {
        self.images.iter().any(|im| im.text.iter().any(|&(a, b)| pc >= a && pc < b))
    }
    pub fn in_image(&self, pc: u64) -> bool {
        self.images.iter().any(|im| pc >= im.lo && pc < im.hi)
    }
}

impl Fetch for Guest {
    fn word(&self, pc: u64) -> Option<u32> {
        // Anything outside guest code is a native (x86) entry point, and x86 functions
        // are not 4-byte aligned. Hook those before the alignment check: returning None
        // for them made translate() emit an empty block whose exit pc is the same native
        // address, so run_until_stop spun on it forever (b90).
        if !self.in_code(pc) {
            return Some(BRK_HOOK);
        }
        if pc & 3 != 0 {
            return None;
        }
        Some(unsafe { *(pc as *const u32) })
    }
}

fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn rd_u64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn uleb(b: &[u8], p: &mut usize) -> u64 {
    let (mut r, mut s) = (0u64, 0);
    loop {
        let c = b[*p];
        *p += 1;
        r |= ((c & 0x7f) as u64) << s;
        s += 7;
        if c & 0x80 == 0 {
            return r;
        }
    }
}
fn sleb(b: &[u8], p: &mut usize) -> i64 {
    let (mut r, mut s) = (0i64, 0);
    let mut c;
    loop {
        c = b[*p];
        *p += 1;
        r |= ((c & 0x7f) as i64) << s;
        s += 7;
        if c & 0x80 == 0 {
            break;
        }
    }
    if s < 64 && (c & 0x40) != 0 {
        r |= -1i64 << s;
    }
    r
}

struct Seg {
    name: String,
    vmaddr: u64,
    vmsize: u64,
    fileoff: u64,
    filesize: u64,
    sects: Vec<(String, u64, u64)>,
}

fn is_native_code(a: u64) -> bool {
    let mut info = DlInfo { fname: std::ptr::null(), fbase: std::ptr::null_mut(), sname: std::ptr::null(), saddr: std::ptr::null_mut() };
    if unsafe { dladdr(a as *const c_void, &mut info) } == 0 || info.fbase.is_null() {
        return false;
    }
    let base = info.fbase as u64;
    unsafe {
        let ncmds = *((base + 16) as *const u32);
        let mut lc = base + 32;
        let mut slide = 0u64;
        let mut text = (0u64, 0u64);
        for _ in 0..ncmds {
            let cmd = *(lc as *const u32);
            let sz = *((lc + 4) as *const u32) as u64;
            if cmd == 0x19 {
                let name = CStr::from_ptr((lc + 8) as *const c_char).to_string_lossy().into_owned();
                let vm = *((lc + 24) as *const u64);
                let vs = *((lc + 32) as *const u64);
                if name == "__TEXT" {
                    slide = base - vm;
                    text = (vm, vs);
                }
            }
            lc += sz;
        }
        let (vm, vs) = text;
        a >= vm + slide && a < vm + slide + vs
    }
}

fn load(path: &str, g: &mut Guest) -> (u64, u64) {
    let b = std::fs::read(path).expect("read macho");
    let magic = rd_u32(&b, 0);
    assert!(magic == 0xfeedfacf, "need thin arm64 mach-o, magic {:x}", magic);
    let ncmds = rd_u32(&b, 16) as usize;
    let mut off = 32;
    let mut segs: Vec<Seg> = vec![];
    let mut dylibs: Vec<String> = vec![];
    let mut entryoff = 0u64;
    let mut dyld_info = None;
    for _ in 0..ncmds {
        let cmd = rd_u32(&b, off);
        let sz = rd_u32(&b, off + 4) as usize;
        match cmd {
            0x19 => {
                let name = String::from_utf8_lossy(&b[off + 8..off + 24]).trim_end_matches('\0').to_string();
                let nsect = rd_u32(&b, off + 64) as usize;
                let mut sects = vec![];
                for s in 0..nsect {
                    let so = off + 72 + s * 80;
                    let sn = String::from_utf8_lossy(&b[so..so + 16]).trim_end_matches('\0').to_string();
                    sects.push((sn, rd_u64(&b, so + 32), rd_u64(&b, so + 40)));
                }
                segs.push(Seg { name, vmaddr: rd_u64(&b, off + 24), vmsize: rd_u64(&b, off + 32), fileoff: rd_u64(&b, off + 40), filesize: rd_u64(&b, off + 48), sects });
            }
            0xc | 0x80000018 | 0x8000001f | 0xd => {
                let no = rd_u32(&b, off + 8) as usize;
                let s = &b[off + no..off + sz];
                let e = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                dylibs.push(String::from_utf8_lossy(&s[..e]).to_string());
            }
            0x80000028 => entryoff = rd_u64(&b, off + 8),
            0x80000022 | 0x22 => {
                dyld_info = Some((
                    (rd_u32(&b, off + 8) as usize, rd_u32(&b, off + 12) as usize),
                    (rd_u32(&b, off + 16) as usize, rd_u32(&b, off + 20) as usize),
                    (rd_u32(&b, off + 24) as usize, rd_u32(&b, off + 28) as usize),
                    (rd_u32(&b, off + 32) as usize, rd_u32(&b, off + 36) as usize),
                ));
            }
            _ => {}
        }
        off += sz;
    }
    let mut text = vec![];
    for s in &segs {
        if s.vmsize == 0 || s.name == "__PAGEZERO" {
            continue;
        }
        let at = s.vmaddr + SLIDE;
        let p = unsafe { mmap(at as *mut u8, s.vmsize as usize, PROT_RW, MAP_PRIVATE_ANON_FIXED, -1, 0) };
        assert!(p as u64 == at, "map {} at {:x} failed", s.name, at);
        let n = s.filesize.min(s.vmsize) as usize;
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr().add(s.fileoff as usize), p, n) };
        for (sn, a, sz) in &s.sects {
            if sn == "__text" || sn == "__stubs" || sn == "__objc_stubs" || sn == "__stub_helper" || sn == "__auth_stubs" {
                text.push((a + SLIDE, a + SLIDE + sz));
            }
        }
        eprintln!("anxrun: mapped {} {:x}+{:x}", s.name, at, s.vmsize);
    }
    let handles: Vec<*mut c_void> = dylibs
        .iter()
        .map(|d| {
            let c = CString::new(d.as_str()).unwrap();
            let h = unsafe { dlopen(c.as_ptr(), 9) };
            if h.is_null() {
                eprintln!("anxrun: dlopen failed {}", d);
            }
            h
        })
        .collect();
    let seg_addr = |i: usize| segs[i].vmaddr + SLIDE;
    if let Some((rebase, bind, weak, lazy)) = dyld_info {
        let r = &b[rebase.0..rebase.0 + rebase.1];
        let (mut p, mut seg, mut so) = (0usize, 0usize, 0u64);
        let mut n = 0;
        while p < r.len() {
            let c = r[p];
            p += 1;
            let (op, imm) = (c & 0xf0, (c & 0x0f) as u64);
            match op {
                0x00 => break,
                0x10 => {}
                0x20 => {
                    seg = imm as usize;
                    so = uleb(r, &mut p);
                }
                0x30 => so += uleb(r, &mut p),
                0x40 => so += imm * 8,
                0x50 => {
                    for _ in 0..imm {
                        unsafe { *((seg_addr(seg) + so) as *mut u64) += SLIDE };
                        so += 8;
                        n += 1;
                    }
                }
                0x60 => {
                    let k = uleb(r, &mut p);
                    for _ in 0..k {
                        unsafe { *((seg_addr(seg) + so) as *mut u64) += SLIDE };
                        so += 8;
                        n += 1;
                    }
                }
                0x70 => {
                    unsafe { *((seg_addr(seg) + so) as *mut u64) += SLIDE };
                    so += 8 + uleb(r, &mut p);
                    n += 1;
                }
                0x80 => {
                    let k = uleb(r, &mut p);
                    let skip = uleb(r, &mut p);
                    for _ in 0..k {
                        unsafe { *((seg_addr(seg) + so) as *mut u64) += SLIDE };
                        so += 8 + skip;
                        n += 1;
                    }
                }
                _ => panic!("rebase op {:x}", op),
            }
        }
        eprintln!("anxrun: {} rebases", n);
        for (tbl, lazyt) in [(bind, false), (weak, false), (lazy, true)] {
            if tbl.1 == 0 {
                continue;
            }
            let r = &b[tbl.0..tbl.0 + tbl.1];
            let (mut p, mut seg, mut so, mut ord, mut add) = (0usize, 0usize, 0u64, 0i64, 0i64);
            let mut sym = String::new();
            let mut nb = 0;
            let mut bindit = |seg: usize, so: u64, ord: i64, sym: &str, add: i64| {
                let h = if ord > 0 { handles.get(ord as usize - 1).copied().unwrap_or(std::ptr::null_mut()) } else { std::ptr::null_mut() };
                let s = sym.strip_prefix('_').unwrap_or(sym);
                let c = CString::new(s).unwrap();
                let mut a = if h.is_null() { unsafe { dlsym(-2isize as *mut c_void, c.as_ptr()) } } else { unsafe { dlsym(h, c.as_ptr()) } };
                if a.is_null() {
                    a = unsafe { dlsym(-2isize as *mut c_void, c.as_ptr()) };
                }
                if a.is_null() {
                    eprintln!("anxrun: unresolved {}", sym);
                }
                unsafe { *((seg_addr(seg) + so) as *mut u64) = (a as i64 + add) as u64 };
            };
            while p < r.len() {
                let c = r[p];
                p += 1;
                let (op, imm) = (c & 0xf0, (c & 0x0f) as u64);
                match op {
                    0x00 => {
                        if !lazyt {
                            break;
                        }
                    }
                    0x10 => ord = imm as i64,
                    0x20 => ord = uleb(r, &mut p) as i64,
                    0x30 => ord = if imm == 0 { 0 } else { (imm as i64) | -16 },
                    0x40 => {
                        let e = r[p..].iter().position(|&x| x == 0).unwrap();
                        sym = String::from_utf8_lossy(&r[p..p + e]).to_string();
                        p += e + 1;
                    }
                    0x50 => {}
                    0x60 => add = sleb(r, &mut p),
                    0x70 => {
                        seg = imm as usize;
                        so = uleb(r, &mut p);
                    }
                    0x80 => so = so.wrapping_add(uleb(r, &mut p)),
                    0x90 => {
                        bindit(seg, so, ord, &sym, add);
                        so += 8;
                        nb += 1;
                    }
                    0xa0 => {
                        bindit(seg, so, ord, &sym, add);
                        so = so.wrapping_add(8 + uleb(r, &mut p));
                        nb += 1;
                    }
                    0xb0 => {
                        bindit(seg, so, ord, &sym, add);
                        so += 8 + imm * 8;
                        nb += 1;
                    }
                    0xc0 => {
                        let k = uleb(r, &mut p);
                        let skip = uleb(r, &mut p);
                        for _ in 0..k {
                            bindit(seg, so, ord, &sym, add);
                            so += 8 + skip;
                            nb += 1;
                        }
                    }
                    _ => panic!("bind op {:x}", op),
                }
            }
            eprintln!("anxrun: {} binds (lazy {})", nb, lazyt);
        }
    }
    let mut nsel = 0;
    for s in &segs {
        for (sn, a, sz) in &s.sects {
            if sn == "__objc_selrefs" {
                for k in 0..(*sz / 8) {
                    let slot = (a + SLIDE + k * 8) as *mut u64;
                    unsafe {
                        let name = *slot as *const c_char;
                        *slot = sel_registerName(name) as u64;
                    }
                    nsel += 1;
                }
            }
        }
    }
    eprintln!("anxrun: {} selrefs uniqued", nsel);
    let text_base = segs.iter().find(|s| s.name == "__TEXT").map(|s| s.vmaddr + SLIDE).unwrap();
    let lo = segs.iter().filter(|s| s.name != "__PAGEZERO" && s.vmsize > 0).map(|s| s.vmaddr + SLIDE).min().unwrap();
    let hi = segs.iter().filter(|s| s.name != "__PAGEZERO").map(|s| s.vmaddr + s.vmsize + SLIDE).max().unwrap();
    let sects: Vec<objc::Sect> = segs.iter().flat_map(|s| s.sects.iter().map(|(n, a, z)| objc::Sect { name: n.clone(), addr: a + SLIDE, size: *z })).collect();
    let reg = unsafe { objc::register(&sects, lo, hi) };
    eprintln!("anxrun: objc {} classes mapped", reg.map.len() / 2);
    g.images.push(Image { text, lo, hi, sects });
    (text_base, text_base + entryoff)
}

const VARIADIC: &[(&str, usize)] = &[
    ("printf", 1), ("fprintf", 2), ("sprintf", 2), ("snprintf", 3), ("asprintf", 2), ("dprintf", 2),
    ("syslog", 2), ("NSLog", 1), ("open", 2), ("openat", 3), ("fcntl", 2), ("ioctl", 2),
    ("CFStringCreateWithFormat", 3), ("err", 2), ("errx", 2), ("warn", 1), ("warnx", 1),
];

fn fmt_kinds(fmt: *const c_char) -> Vec<bool> {
    let mut out = vec![];
    if fmt.is_null() {
        return out;
    }
    let s = unsafe { CStr::from_ptr(fmt) }.to_bytes();
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'%' {
            i += 1;
            continue;
        }
        i += 1;
        if i < s.len() && s[i] == b'%' {
            i += 1;
            continue;
        }
        while i < s.len() {
            let c = s[i];
            i += 1;
            if c == b'*' {
                out.push(false);
                continue;
            }
            if b"fFeEgGaA".contains(&c) {
                out.push(true);
                break;
            }
            if b"diouxXcspn@CSDOU".contains(&c) {
                out.push(false);
                break;
            }
        }
    }
    out
}

pub fn native_call(f: u64, ctx: &mut Ctx) {
    let mut ia = [0u64; 8];
    let mut fa = [0u64; 8];
    let mut stk: Vec<u64> = vec![];
    let sp = ctx.x[31];
    let mut info = DlInfo { fname: std::ptr::null(), fbase: std::ptr::null_mut(), sname: std::ptr::null(), saddr: std::ptr::null_mut() };
    let name = if unsafe { dladdr(f as *const c_void, &mut info) } != 0 && !info.sname.is_null() && info.saddr as u64 == f {
        unsafe { CStr::from_ptr(info.sname) }.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    for k in 0..8 {
        fa[k] = u64::from_le_bytes(ctx.q[k][..8].try_into().unwrap());
    }
    let base_name = name.split('$').next().unwrap_or("").to_string();
    if let Some(&(_, nfixed)) = VARIADIC.iter().find(|(n, _)| *n == base_name) {
        let fmt = ctx.x[nfixed - 1] as *const c_char;
        let kinds = fmt_kinds(fmt);
        let mut gi = nfixed;
        let mut fi = 0;
        for k in 0..nfixed {
            ia[k] = ctx.x[k];
        }
        let mut gpr = [0u64; 6];
        gpr[..nfixed.min(6)].copy_from_slice(&ia[..nfixed.min(6)]);
        let nk = if kinds.is_empty() && (base_name == "open" || base_name == "openat" || base_name == "fcntl" || base_name == "ioctl") { 1 } else { kinds.len() };
        for k in 0..nk {
            let v = unsafe { *((sp + 8 * k as u64) as *const u64) };
            let isf = kinds.get(k).copied().unwrap_or(false);
            if isf && fi < 8 {
                fa[fi] = v;
                fi += 1;
            } else if !isf && gi < 6 {
                gpr[gi] = v;
                gi += 1;
            } else {
                stk.push(v);
            }
        }
        ia[..6].copy_from_slice(&gpr);
    } else {
        ia.copy_from_slice(&ctx.x[..8]);
        stk.push(ctx.x[6]);
        stk.push(ctx.x[7]);
        for k in 0..8 {
            stk.push(unsafe { *((sp + 8 * k) as *const u64) });
        }
    }
    let mut out = [0u64; 4];
    if std::env::var_os("ANX_TRACE").is_some() {
        eprintln!("anxrun: call {} {:x}({:x}, {:x}, {:x})", name, f, ia[0], ia[1], ia[2]);
    }
    rt::unlock();
    unsafe { anx_call(f, ia.as_ptr(), fa.as_ptr(), stk.as_ptr(), stk.len() as u64, out.as_mut_ptr()) };
    rt::lock();
    ctx.x[0] = out[0];
    ctx.x[1] = out[1];
    ctx.q[0][..8].copy_from_slice(&out[2].to_le_bytes());
    ctx.q[1][..8].copy_from_slice(&out[3].to_le_bytes());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: anxrun <arm64 mach-o> [args...]");
        unsafe { exit(2) };
    }
    let mut g = Guest { images: vec![] };
    let exe = std::fs::canonicalize(&args[1]).unwrap().to_string_lossy().into_owned();
    let mut ld = loader::Loader::new(&exe);
    let idx = ld.load(&exe, &mut g);
    let entry = ld.images[idx].entry;
    let _ = load;
    let stack_len = 8usize << 20;
    let stack = unsafe { mmap(std::ptr::null_mut(), stack_len, PROT_RW, MAP_PRIVATE_ANON, -1, 0) } as u64;
    let mut sp = stack + stack_len as u64 - 4096;
    let cargs: Vec<CString> = args[1..].iter().map(|a| CString::new(a.as_str()).unwrap()).collect();
    let mut argv: Vec<u64> = cargs.iter().map(|c| c.as_ptr() as u64).collect();
    argv.push(0);
    let envp = [0u64];
    let apple = [0u64];
    sp &= !15;
    let cfg = anathema_xlat::trans::Config::new(anathema_xlat::trans::MemModel::Identity);
    unsafe { rt::GUEST = Some(g) };
    rt::init(cfg);
    rt::lock();
    let mut ctx = rt::new_ctx();
    ctx.x[0] = (argv.len() - 1) as u64;
    ctx.x[1] = argv.as_ptr() as u64;
    ctx.x[2] = envp.as_ptr() as u64;
    ctx.x[3] = apple.as_ptr() as u64;
    ctx.x[30] = rt::EXIT_PC;
    ctx.x[31] = sp;
    ctx.pc = entry;
    eprintln!("anxrun: entry {:x}", entry);
    rt::run_guest(&mut ctx, u64::MAX);

}
