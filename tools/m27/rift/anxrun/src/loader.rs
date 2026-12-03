use crate::objc::{self, Sect};
use crate::{Guest, Image};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};

extern "C" {
    fn mmap(addr: *mut u8, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut u8;
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, s: *const c_char) -> *mut c_void;
    fn sel_registerName(s: *const c_char) -> *mut c_void;
}

pub struct Loaded {
    pub path: String,
    pub base: u64,
    pub exports: Vec<u8>,
    pub entry: u64,
}

pub struct Loader {
    pub next_base: u64,
    pub images: Vec<Loaded>,
    pub by_path: HashMap<String, usize>,
    pub exe_dir: String,
    pub app_root: String,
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

pub fn trie_lookup(t: &[u8], name: &str) -> Option<u64> {
    if t.is_empty() {
        return None;
    }
    let name = name.as_bytes();
    let mut node = 0usize;
    let mut i = 0usize;
    loop {
        let mut p = node;
        let tsize = uleb(t, &mut p) as usize;
        if i == name.len() {
            if tsize == 0 {
                return None;
            }
            let mut q = p;
            let flags = uleb(t, &mut q);
            if flags & 8 != 0 {
                return None;
            }
            return Some(uleb(t, &mut q));
        }
        p += tsize;
        let nchild = t[p];
        p += 1;
        let mut found = None;
        for _ in 0..nchild {
            let e = t[p..].iter().position(|&c| c == 0).unwrap();
            let edge = &t[p..p + e];
            p += e + 1;
            let child = uleb(t, &mut p) as usize;
            if name[i..].starts_with(edge) {
                found = Some((child, edge.len()));
                break;
            }
        }
        match found {
            Some((c, n)) => {
                node = c;
                i += n;
            }
            None => return None,
        }
    }
}

struct Seg {
    name: String,
    vmaddr: u64,
    vmsize: u64,
    fileoff: u64,
    filesize: u64,
    sects: Vec<(String, u64, u64)>,
}

fn arm64_slice(b: &[u8]) -> &[u8] {
    let magic = u32::from_be_bytes(b[0..4].try_into().unwrap());
    if magic == 0xcafebabe {
        let n = u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize;
        for k in 0..n {
            let o = 8 + k * 20;
            let ct = u32::from_be_bytes(b[o..o + 4].try_into().unwrap());
            if ct == 0x0100000c {
                let off = u32::from_be_bytes(b[o + 8..o + 12].try_into().unwrap()) as usize;
                let sz = u32::from_be_bytes(b[o + 12..o + 16].try_into().unwrap()) as usize;
                return &b[off..off + sz];
            }
        }
        panic!("no arm64 slice");
    }
    b
}

impl Loader {
    pub fn new(exe: &str) -> Loader {
        let exe_dir = std::path::Path::new(exe).parent().unwrap().to_string_lossy().into_owned();
        let app_root = match exe.find(".app/") {
            Some(i) => exe[..i + 4].to_string(),
            None => exe_dir.clone(),
        };
        Loader { next_base: 0x6001_0000_0000, images: vec![], by_path: HashMap::new(), exe_dir, app_root }
    }

    fn resolve_path(&self, p: &str, loader_dir: &str, rpaths: &[String]) -> Option<String> {
        let cand: Vec<String> = if let Some(r) = p.strip_prefix("@executable_path/") {
            vec![format!("{}/{}", self.exe_dir, r)]
        } else if let Some(r) = p.strip_prefix("@loader_path/") {
            vec![format!("{}/{}", loader_dir, r)]
        } else if let Some(r) = p.strip_prefix("@rpath/") {
            rpaths.iter().map(|rp| format!("{}/{}", rp, r)).collect()
        } else {
            vec![]
        };
        for c in cand {
            let c = c.replace("@executable_path", &self.exe_dir).replace("@loader_path", loader_dir);
            if std::path::Path::new(&c).exists() {
                return Some(std::fs::canonicalize(&c).map(|x| x.to_string_lossy().into_owned()).unwrap_or(c));
            }
        }
        None
    }

    pub fn load(&mut self, path: &str, g: &mut Guest) -> usize {
        if let Some(&i) = self.by_path.get(path) {
            return i;
        }
        let file = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {}", path, e));
        let b = arm64_slice(&file).to_vec();
        assert!(rd_u32(&b, 0) == 0xfeedfacf, "not a 64-bit mach-o: {}", path);
        let ncmds = rd_u32(&b, 16) as usize;
        let loader_dir = std::path::Path::new(path).parent().unwrap().to_string_lossy().into_owned();
        let mut off = 32;
        let mut segs: Vec<Seg> = vec![];
        let mut dylibs: Vec<(String, bool)> = vec![];
        let mut rpaths: Vec<String> = vec![];
        let mut entryoff = 0u64;
        let mut dyld_info = None;
        let mut chained = None;
        let mut exports_trie = None;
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
                0xc | 0x80000018 | 0x8000001f | 0x23 => {
                    let no = rd_u32(&b, off + 8) as usize;
                    let s = &b[off + no..off + sz];
                    let e = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                    dylibs.push((String::from_utf8_lossy(&s[..e]).to_string(), cmd == 0x80000018));
                }
                0x8000001c => {
                    let no = rd_u32(&b, off + 8) as usize;
                    let s = &b[off + no..off + sz];
                    let e = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                    let rp = String::from_utf8_lossy(&s[..e]).to_string();
                    rpaths.push(rp.replace("@executable_path", &self.exe_dir).replace("@loader_path", &loader_dir));
                }
                0x80000028 => entryoff = rd_u64(&b, off + 8),
                0x80000022 | 0x22 => {
                    dyld_info = Some((
                        (rd_u32(&b, off + 8) as usize, rd_u32(&b, off + 12) as usize),
                        (rd_u32(&b, off + 16) as usize, rd_u32(&b, off + 20) as usize),
                        (rd_u32(&b, off + 24) as usize, rd_u32(&b, off + 28) as usize),
                        (rd_u32(&b, off + 32) as usize, rd_u32(&b, off + 36) as usize),
                        (rd_u32(&b, off + 40) as usize, rd_u32(&b, off + 44) as usize),
                    ));
                }
                0x80000034 => chained = Some((rd_u32(&b, off + 8) as usize, rd_u32(&b, off + 12) as usize)),
                0x80000033 => exports_trie = Some((rd_u32(&b, off + 8) as usize, rd_u32(&b, off + 12) as usize)),
                _ => {}
            }
            off += sz;
        }
        let text_vm = segs.iter().find(|s| s.name == "__TEXT").map(|s| s.vmaddr).unwrap();
        let span = segs.iter().filter(|s| s.name != "__PAGEZERO").map(|s| s.vmaddr + s.vmsize).max().unwrap() - text_vm;
        let base = self.next_base;
        self.next_base += (span + 0x10_0000 + 0xffff_ffff) & !0xffff_ffff;
        let slide = base.wrapping_sub(text_vm);
        let mut text = vec![];
        for s in &segs {
            if s.vmsize == 0 || s.name == "__PAGEZERO" {
                continue;
            }
            let at = s.vmaddr.wrapping_add(slide);
            let p = unsafe { mmap(at as *mut u8, s.vmsize as usize, 3, 0x0002 | 0x1000 | 0x0010, -1, 0) };
            assert!(p as u64 == at, "map {} at {:x} failed", s.name, at);
            let n = s.filesize.min(s.vmsize) as usize;
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr().add(s.fileoff as usize), p, n) };
            if s.name == "__TEXT" {
                text.push((at, at + s.vmsize));
            }
        }
        let exports = exports_trie
            .map(|(o, l)| b[o..o + l].to_vec())
            .or_else(|| dyld_info.map(|d| b[d.4 .0..d.4 .0 + d.4 .1].to_vec()))
            .unwrap_or_default();
        let idx = self.images.len();
        self.images.push(Loaded { path: path.to_string(), base, exports, entry: if entryoff != 0 { base + entryoff } else { 0 } });
        self.by_path.insert(path.to_string(), idx);
        eprintln!("anxrun: image {} at {:x} ({} segs)", path, base, segs.len());
        enum Dep {
            Guest(usize),
            Native(*mut c_void),
            Missing,
        }
        let mut deps: Vec<Dep> = vec![];
        for (d, weak) in &dylibs {
            if let Some(gp) = self.resolve_path(d, &loader_dir, &rpaths) {
                let gi = self.load(&gp, g);
                deps.push(Dep::Guest(gi));
                continue;
            }
            let c = CString::new(d.as_str()).unwrap();
            let h = unsafe { dlopen(c.as_ptr(), 9) };
            if h.is_null() {
                if !weak {
                    eprintln!("anxrun: dlopen failed {}", d);
                }
                deps.push(Dep::Missing);
            } else {
                deps.push(Dep::Native(h));
            }
        }
        let lookup = |me: &Loader, ord: i64, sym: &str| -> u64 {
            let s = sym.strip_prefix('_').unwrap_or(sym);
            let c = CString::new(s).unwrap();
            let native_any = || (unsafe { dlsym(-2isize as *mut c_void, c.as_ptr()) }) as u64;
            let a = if ord > 0 {
                match deps.get(ord as usize - 1) {
                    Some(Dep::Guest(gi)) => {
                        let im = &me.images[*gi];
                        trie_lookup(&im.exports, sym).map(|o| im.base + o).unwrap_or(0)
                    }
                    Some(Dep::Native(h)) => (unsafe { dlsym(*h, c.as_ptr()) }) as u64,
                    _ => 0,
                }
            } else if ord == 0 {
                trie_lookup(&me.images[idx].exports, sym).map(|o| me.images[idx].base + o).unwrap_or(0)
            } else {
                0
            };
            let a = if a == 0 {
                let mut f = 0;
                for im in &me.images {
                    if let Some(o) = trie_lookup(&im.exports, sym) {
                        f = im.base + o;
                        break;
                    }
                }
                if f == 0 { native_any() } else { f }
            } else {
                a
            };
            if a == 0 && sym != "dyld_stub_binder" {
                eprintln!("anxrun: unresolved {} (ord {})", sym, ord);
            }
            a
        };
        let seg_addr = |i: usize| segs[i].vmaddr.wrapping_add(slide);
        let (mut nreb, mut nbind) = (0, 0);
        if let Some((rebase, bind, weak, lazy, _)) = dyld_info {
            let r = &b[rebase.0..rebase.0 + rebase.1];
            let (mut p, mut seg, mut so) = (0usize, 0usize, 0u64);
            let mut reb = |seg: usize, so: u64| unsafe {
                let a = (seg_addr(seg) + so) as *mut u64;
                *a = (*a).wrapping_add(slide);
            };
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
                    0x30 => so = so.wrapping_add(uleb(r, &mut p)),
                    0x40 => so += imm * 8,
                    0x50 => {
                        for _ in 0..imm {
                            reb(seg, so);
                            so += 8;
                            nreb += 1;
                        }
                    }
                    0x60 => {
                        let k = uleb(r, &mut p);
                        for _ in 0..k {
                            reb(seg, so);
                            so += 8;
                            nreb += 1;
                        }
                    }
                    0x70 => {
                        reb(seg, so);
                        so += 8 + uleb(r, &mut p);
                        nreb += 1;
                    }
                    0x80 => {
                        let k = uleb(r, &mut p);
                        let skip = uleb(r, &mut p);
                        for _ in 0..k {
                            reb(seg, so);
                            so += 8 + skip;
                            nreb += 1;
                        }
                    }
                    _ => panic!("rebase op {:x}", op),
                }
            }
            for (tbl, lazyt) in [(bind, false), (weak, false), (lazy, true)] {
                if tbl.1 == 0 {
                    continue;
                }
                let r = &b[tbl.0..tbl.0 + tbl.1];
                let (mut p, mut seg, mut so, mut ord, mut add) = (0usize, 0usize, 0u64, 0i64, 0i64);
                let mut sym = String::new();
                let mut bindit = |seg: usize, so: u64, ord: i64, sym: &str, add: i64| {
                    let a = lookup(self, ord, sym);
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
                            nbind += 1;
                        }
                        0xa0 => {
                            bindit(seg, so, ord, &sym, add);
                            so = so.wrapping_add(8 + uleb(r, &mut p));
                            nbind += 1;
                        }
                        0xb0 => {
                            bindit(seg, so, ord, &sym, add);
                            so += 8 + imm * 8;
                            nbind += 1;
                        }
                        0xc0 => {
                            let k = uleb(r, &mut p);
                            let skip = uleb(r, &mut p);
                            for _ in 0..k {
                                bindit(seg, so, ord, &sym, add);
                                so += 8 + skip;
                                nbind += 1;
                            }
                        }
                        _ => panic!("bind op {:x}", op),
                    }
                }
            }
        }
        if let Some((co, _cl)) = chained {
            let h = &b[co..];
            let starts = rd_u32(h, 4) as usize;
            let imports_off = rd_u32(h, 8) as usize;
            let syms_off = rd_u32(h, 12) as usize;
            let nimports = rd_u32(h, 16) as usize;
            let ifmt = rd_u32(h, 20);
            let mut imports: Vec<(i64, String, i64)> = vec![];
            for k in 0..nimports {
                let (ord, name_off, addend) = match ifmt {
                    1 => {
                        let v = rd_u32(h, imports_off + k * 4);
                        ((v & 0xff) as u8 as i8 as i64, (v >> 9) as usize, 0)
                    }
                    2 => {
                        let v = rd_u32(h, imports_off + k * 8);
                        ((v & 0xff) as u8 as i8 as i64, (v >> 9) as usize, rd_u32(h, imports_off + k * 8 + 4) as i32 as i64)
                    }
                    _ => {
                        let v = rd_u64(h, imports_off + k * 16);
                        ((v & 0xffff) as u16 as i16 as i64, (v >> 32) as usize, rd_u64(h, imports_off + k * 16 + 8) as i64)
                    }
                };
                let s = &h[syms_off + name_off..];
                let e = s.iter().position(|&c| c == 0).unwrap();
                imports.push((ord, String::from_utf8_lossy(&s[..e]).to_string(), addend));
            }
            let resolved: Vec<u64> = imports.iter().map(|(o, s, a)| (lookup(self, *o, s) as i64 + a) as u64).collect();
            let segc = rd_u32(h, starts) as usize;
            for si in 0..segc {
                let so = rd_u32(h, starts + 4 + si * 4) as usize;
                if so == 0 {
                    continue;
                }
                let ss = starts + so;
                let page_size = u16::from_le_bytes(h[ss + 4..ss + 6].try_into().unwrap()) as u64;
                let pfmt = u16::from_le_bytes(h[ss + 6..ss + 8].try_into().unwrap());
                let seg_off = rd_u64(h, ss + 8);
                let pcount = u16::from_le_bytes(h[ss + 20..ss + 22].try_into().unwrap()) as u64;
                let stride: u64 = if pfmt == 2 || pfmt == 6 { 4 } else { 8 };
                for pg in 0..pcount {
                    let start = u16::from_le_bytes(h[ss + 22 + pg as usize * 2..ss + 24 + pg as usize * 2].try_into().unwrap());
                    if start == 0xffff {
                        continue;
                    }
                    let mut a = base + seg_off + pg * page_size + start as u64;
                    loop {
                        let v = unsafe { *(a as *const u64) };
                        let next;
                        let newv: u64;
                        match pfmt {
                            1 | 9 | 12 => {
                                let auth = v >> 63 != 0;
                                let bind = (v >> 62) & 1 != 0;
                                next = (v >> 51) & 0x7ff;
                                if bind {
                                    let ord = if pfmt == 12 { v & 0xff_ffff } else { v & 0xffff } as usize;
                                    let add = if auth { 0 } else { (((v >> 32) & 0x7ffff) << 45) as i64 >> 45 };
                                    newv = (resolved.get(ord).copied().unwrap_or(0) as i64 + add) as u64;
                                    nbind += 1;
                                } else if auth {
                                    newv = base + (v & 0xffff_ffff);
                                    nreb += 1;
                                } else {
                                    let target = v & 0x7ff_ffff_ffff;
                                    let high8 = (v >> 43) & 0xff;
                                    let t = if pfmt == 1 { target.wrapping_add(slide) } else { base + target };
                                    newv = t | (high8 << 56);
                                    nreb += 1;
                                }
                            }
                            2 | 6 => {
                                let bind = v >> 63 != 0;
                                next = (v >> 51) & 0xfff;
                                if bind {
                                    let ord = (v & 0xff_ffff) as usize;
                                    let add = ((v >> 24) & 0xff) as i64;
                                    newv = (resolved.get(ord).copied().unwrap_or(0) as i64 + add) as u64;
                                    nbind += 1;
                                } else {
                                    let target = v & 0xf_ffff_ffff;
                                    let high8 = (v >> 36) & 0xff;
                                    let t = if pfmt == 2 { target.wrapping_add(slide) } else { base + target };
                                    newv = t | (high8 << 56);
                                    nreb += 1;
                                }
                            }
                            _ => panic!("chained pointer format {}", pfmt),
                        }
                        unsafe { *(a as *mut u64) = newv };
                        if next == 0 {
                            break;
                        }
                        a += next * stride;
                    }
                }
            }
        }
        let sects: Vec<Sect> = segs.iter().flat_map(|s| s.sects.iter().map(|(n, a, z)| Sect { name: n.clone(), addr: a.wrapping_add(slide), size: *z })).collect();
        let mut nsel = 0;
        for s in sects.iter().filter(|s| s.name == "__objc_selrefs") {
            for k in 0..s.size / 8 {
                let slot = (s.addr + k * 8) as *mut u64;
                unsafe { *slot = sel_registerName(*slot as *const c_char) as u64 };
                nsel += 1;
            }
        }
        let lo = base;
        let hi = base + span;
        g.images.push(Image { text, lo, hi, sects: vec![] });
        let reg = unsafe { objc::register(&sects, lo, hi) };
        eprintln!("anxrun: {} rebases, {} binds, {} selrefs, {} objc classes in {}", nreb, nbind, nsel, reg.map.len() / 2, path.rsplit('/').next().unwrap_or(path));
        let _ = CStr::from_bytes_with_nul(b"\0");
        idx
    }
}
