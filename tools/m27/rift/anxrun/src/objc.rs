use std::collections::HashMap;
use std::ffi::CStr;
use std::os::raw::{c_char, c_void};

extern "C" {
    fn objc_allocateClassPair(sup: *mut c_void, name: *const c_char, extra: usize) -> *mut c_void;
    fn objc_registerClassPair(cls: *mut c_void);
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn object_getClass(o: *mut c_void) -> *mut c_void;
    fn class_addMethod(cls: *mut c_void, sel: *mut c_void, imp: *mut c_void, types: *const c_char) -> bool;
    fn class_replaceMethod(cls: *mut c_void, sel: *mut c_void, imp: *mut c_void, types: *const c_char) -> *mut c_void;
    fn class_addIvar(cls: *mut c_void, name: *const c_char, size: usize, align: u8, types: *const c_char) -> bool;
    fn class_getInstanceVariable(cls: *mut c_void, name: *const c_char) -> *mut c_void;
    fn ivar_getOffset(v: *mut c_void) -> isize;
    fn class_addProtocol(cls: *mut c_void, p: *mut c_void) -> bool;
    fn objc_getProtocol(name: *const c_char) -> *mut c_void;
    fn sel_registerName(s: *const c_char) -> *mut c_void;
    fn sel_getName(s: *mut c_void) -> *const c_char;
}

pub struct Sect {
    pub name: String,
    pub addr: u64,
    pub size: u64,
}

unsafe fn rd(a: u64) -> u64 {
    *(a as *const u64)
}
unsafe fn rd32(a: u64) -> u32 {
    *(a as *const u32)
}
unsafe fn rdi32(a: u64) -> i32 {
    *(a as *const i32)
}

pub struct Reg {
    pub map: HashMap<u64, u64>,
    lo: u64,
    hi: u64,
}

impl Reg {
    fn guest(&self, a: u64) -> bool {
        a >= self.lo && a < self.hi
    }
}

unsafe fn add_methods(cls: *mut c_void, list: u64, replace: bool) -> usize {
    if list == 0 {
        return 0;
    }
    let ef = rd32(list);
    let count = rd32(list + 4) as u64;
    let small = ef & 0x8000_0000 != 0;
    let direct = ef & 0x4000_0000 != 0;
    let entsize = (ef & 0xfffc) as u64;
    let mut n = 0;
    for i in 0..count {
        let e = list + 8 + i * entsize;
        let (sel, types, imp) = if small {
            let na = (e as i64 + rdi32(e) as i64) as u64;
            let sel = if direct { sel_registerName(na as *const c_char) } else { rd(na) as *mut c_void };
            let ty = (e as i64 + 4 + rdi32(e + 4) as i64) as u64;
            let im = (e as i64 + 8 + rdi32(e + 8) as i64) as u64;
            (sel, ty as *const c_char, im)
        } else {
            (sel_registerName(rd(e) as *const c_char), rd(e + 8) as *const c_char, rd(e + 16))
        };
        if replace {
            class_replaceMethod(cls, sel, imp as *mut c_void, types);
        } else {
            class_addMethod(cls, sel, imp as *mut c_void, types);
        }
        n += 1;
    }
    n
}

unsafe fn register_class(r: &mut Reg, cls: u64) -> u64 {
    if let Some(&n) = r.map.get(&cls) {
        return n;
    }
    let meta = rd(cls);
    let sup = rd(cls + 8);
    let nsup = if sup != 0 && r.guest(sup) { register_class(r, sup) } else { sup };
    let ro = rd(cls + 32) & !7;
    let name = rd(ro + 24) as *const c_char;
    let existing = objc_getClass(name);
    if !existing.is_null() {
        eprintln!("anxrun: objc class {} already exists, reusing", CStr::from_ptr(name).to_string_lossy());
        r.map.insert(cls, existing as u64);
        r.map.insert(meta, object_getClass(existing) as u64);
        return existing as u64;
    }
    let nc = objc_allocateClassPair(nsup as *mut c_void, name, 0);
    assert!(!nc.is_null(), "allocateClassPair {}", CStr::from_ptr(name).to_string_lossy());
    let ivars = rd(ro + 48);
    let mut ivl = vec![];
    if ivars != 0 {
        let es = rd32(ivars) as u64;
        let cnt = rd32(ivars + 4) as u64;
        for i in 0..cnt {
            let e = ivars + 8 + i * es;
            let (offp, iname, ity, al, sz) = (rd(e), rd(e + 8) as *const c_char, rd(e + 16) as *const c_char, rd32(e + 24), rd32(e + 28));
            if iname.is_null() {
                continue;
            }
            class_addIvar(nc, iname, sz as usize, al as u8, ity);
            ivl.push((offp, iname));
        }
    }
    let nm = add_methods(nc, rd(ro + 32), false);
    let mro = rd(meta + 32) & !7;
    let ncm = add_methods(object_getClass(nc), rd(mro + 32), false);
    let protos = rd(ro + 40);
    if protos != 0 {
        let cnt = rd(protos);
        for i in 0..cnt {
            let p = rd(protos + 8 + i * 8);
            let pname = rd(p + 8) as *const c_char;
            let np = objc_getProtocol(pname);
            if !np.is_null() {
                class_addProtocol(nc, np);
            }
        }
    }
    objc_registerClassPair(nc);
    for (offp, iname) in ivl {
        let v = class_getInstanceVariable(nc, iname);
        if !v.is_null() && offp != 0 {
            *(offp as *mut i32) = ivar_getOffset(v) as i32;
        }
    }
    eprintln!("anxrun: objc registered {} ({} methods, {} class methods)", CStr::from_ptr(name).to_string_lossy(), nm, ncm);
    r.map.insert(cls, nc as u64);
    r.map.insert(meta, object_getClass(nc) as u64);
    nc as u64
}

pub unsafe fn register(sects: &[Sect], lo: u64, hi: u64) -> Reg {
    let mut r = Reg { map: HashMap::new(), lo, hi };
    for s in sects.iter().filter(|s| s.name == "__objc_classlist") {
        for k in 0..s.size / 8 {
            register_class(&mut r, rd(s.addr + k * 8));
        }
    }
    for s in sects.iter().filter(|s| s.name == "__objc_catlist") {
        for k in 0..s.size / 8 {
            let cat = rd(s.addr + k * 8);
            let mut cls = rd(cat + 8);
            if let Some(&n) = r.map.get(&cls) {
                cls = n;
            }
            if cls == 0 {
                continue;
            }
            let a = add_methods(cls as *mut c_void, rd(cat + 16), true);
            let b = add_methods(object_getClass(cls as *mut c_void), rd(cat + 24), true);
            eprintln!("anxrun: objc category {} on {:x}: {}+{} methods", CStr::from_ptr(rd(cat) as *const c_char).to_string_lossy(), cls, a, b);
        }
    }
    for s in sects.iter().filter(|s| s.name == "__objc_classrefs" || s.name == "__objc_superrefs") {
        for k in 0..s.size / 8 {
            let slot = (s.addr + k * 8) as *mut u64;
            if let Some(&n) = r.map.get(&*slot) {
                *slot = n;
            }
        }
    }
    let _ = sel_getName;
    r
}
