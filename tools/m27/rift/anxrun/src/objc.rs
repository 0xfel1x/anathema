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
    fn objc_allocateProtocol(name: *const c_char) -> *mut c_void;
    fn objc_registerProtocol(p: *mut c_void);
    fn protocol_addProtocol(p: *mut c_void, add: *mut c_void);
    fn protocol_addMethodDescription(p: *mut c_void, sel: *mut c_void, types: *const c_char, req: bool, inst: bool);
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

/// Guest class/metaclass address -> runtime class, shared by every loaded image so a
/// class in one guest image can subclass, or be referenced from, another
/// (IA.bundle's classes subclass libBaseIA's).
pub struct Reg {
    pub map: HashMap<u64, u64>,
    /// Runtime class -> path of the guest image that defined it (for +bundleForClass:).
    pub owner: HashMap<u64, String>,
    /// Guest protocol_t address -> runtime Protocol.
    pub protos: HashMap<u64, u64>,
    /// Guest IMP -> its Objective-C type encoding (for typed reverse calls).
    pub imp_types: HashMap<u64, Vec<u8>>,
    /// Runtime classes in registration order.
    pub order: Vec<u64>,
    ranges: Vec<(u64, u64)>,
    path: String,
}

impl Reg {
    fn guest(&self, a: u64) -> bool {
        self.ranges.iter().any(|&(lo, hi)| a >= lo && a < hi)
    }
}

static mut REG: Option<Reg> = None;

pub fn reg() -> &'static mut Reg {
    unsafe {
        let r = &mut *std::ptr::addr_of_mut!(REG);
        r.get_or_insert_with(|| Reg { map: HashMap::new(), owner: HashMap::new(), protos: HashMap::new(), imp_types: HashMap::new(), order: vec![], ranges: vec![], path: String::new() })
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
        if !types.is_null() {
            reg().imp_types.insert(imp, CStr::from_ptr(types).to_bytes().to_vec());
        }
        if replace {
            class_replaceMethod(cls, sel, imp as *mut c_void, types);
        } else {
            class_addMethod(cls, sel, imp as *mut c_void, types);
        }
        n += 1;
    }
    n
}

/// Selector name and type string of each entry of a guest method list (either layout).
unsafe fn method_entries(list: u64) -> Vec<(*mut c_void, *const c_char)> {
    let mut v = vec![];
    if list == 0 {
        return v;
    }
    let ef = rd32(list);
    let count = rd32(list + 4) as u64;
    let small = ef & 0x8000_0000 != 0;
    let direct = ef & 0x4000_0000 != 0;
    let entsize = (ef & 0xfffc) as u64;
    for i in 0..count {
        let e = list + 8 + i * entsize;
        if small {
            let na = (e as i64 + rdi32(e) as i64) as u64;
            let sel = if direct { sel_registerName(na as *const c_char) } else { rd(na) as *mut c_void };
            v.push((sel, (e as i64 + 4 + rdi32(e + 4) as i64) as u64 as *const c_char));
        } else {
            v.push((sel_registerName(rd(e) as *const c_char), rd(e + 8) as *const c_char));
        }
    }
    v
}

/// Make a guest protocol_t known to the runtime (or find the runtime's own of that
/// name), so conformsToProtocol: and @protocol() comparisons see one object.
unsafe fn register_protocol(r: &mut Reg, p: u64) -> u64 {
    if let Some(&n) = r.protos.get(&p) {
        return n;
    }
    let name = rd(p + 8) as *const c_char;
    let existing = objc_getProtocol(name);
    if !existing.is_null() {
        r.protos.insert(p, existing as u64);
        return existing as u64;
    }
    let np = objc_allocateProtocol(name);
    if np.is_null() {
        return 0;
    }
    r.protos.insert(p, np as u64);
    let inh = rd(p + 16);
    if inh != 0 {
        for i in 0..rd(inh) {
            let ip = rd(inh + 8 + i * 8);
            let n = if r.guest(ip) { register_protocol(r, ip) } else { ip };
            if n != 0 {
                protocol_addProtocol(np, n as *mut c_void);
            }
        }
    }
    // Extended method types (with class names and block signatures, which NSXPCInterface
    // requires via _protocol_getMethodTypeEncoding) run parallel to the four method lists.
    // libobjc reads them only from the protocol's extendedMethodTypes slot, so add the
    // methods with their plain types in the guest's order and point the runtime protocol's
    // slot (offset 72; objc_allocateProtocol sizes the struct to include it) at a copy of
    // the guest's array.
    let ext = if rd32(p + 64) >= 80 { rd(p + 72) } else { 0 };
    let mut ext_types: Vec<*const c_char> = vec![];
    for (off, req, inst) in [(24u64, true, true), (32, true, false), (40, false, true), (48, false, false)] {
        for (sel, ty) in method_entries(rd(p + off)) {
            let et = if ext != 0 { rd(ext + ext_types.len() as u64 * 8) as *const c_char } else { std::ptr::null() };
            protocol_addMethodDescription(np, sel, ty, req, inst);
            ext_types.push(if et.is_null() { ty } else { et });
        }
    }
    let npu = np as u64;
    if ext != 0 && rd32(npu + 64) >= 80 && rd(npu + 72) == 0 {
        *(npu as *mut u64).add(9) = Box::leak(ext_types.into_boxed_slice()).as_ptr() as u64;
    }
    objc_registerProtocol(np);
    if std::env::var_os("ANX_TRACE").is_some() {
        extern "C" {
            fn _protocol_getMethodTypeEncoding(p: *mut c_void, s: *mut c_void, req: i8, inst: i8) -> *const c_char;
            fn sel_getName(s: *mut c_void) -> *const c_char;
        }
        for (off, req, inst) in [(24u64, true, true), (32, true, false), (40, false, true), (48, false, false)] {
            for (sel, _) in method_entries(rd(p + off)) {
                // NSXPCInterface throws for a protocol method without an encoding here.
                if _protocol_getMethodTypeEncoding(np, sel, req as i8, inst as i8).is_null() {
                    eprintln!(
                        "anxrun: protocol {} {}: no extended type encoding",
                        CStr::from_ptr(name).to_string_lossy(),
                        CStr::from_ptr(sel_getName(sel)).to_string_lossy()
                    );
                }
            }
        }
    }
    np as u64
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
            let np = if r.guest(p) { register_protocol(r, p) as *mut c_void } else { p as *mut c_void };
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
    r.owner.insert(nc as u64, r.path.clone());
    r.order.push(nc as u64);
    r.map.insert(cls, nc as u64);
    r.map.insert(meta, object_getClass(nc) as u64);
    nc as u64
}

/// Register one image's classes and categories; returns how many classes it added.
pub unsafe fn register(sects: &[Sect], lo: u64, hi: u64, path: &str) -> usize {
    let r = reg();
    r.ranges.push((lo, hi));
    r.path = path.to_string();
    let before = r.map.len();
    let r = &mut *r;
    for s in sects.iter().filter(|s| s.name == "__objc_protolist") {
        for k in 0..s.size / 8 {
            register_protocol(r, rd(s.addr + k * 8));
        }
    }
    for s in sects.iter().filter(|s| s.name == "__objc_protorefs") {
        for k in 0..s.size / 8 {
            let slot = (s.addr + k * 8) as *mut u64;
            let n = if r.guest(*slot) { register_protocol(r, *slot) } else { *slot };
            if n != 0 {
                *slot = n;
            }
        }
    }
    for s in sects.iter().filter(|s| s.name == "__objc_classlist") {
        for k in 0..s.size / 8 {
            register_class(r, rd(s.addr + k * 8));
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
    (r.map.len() - before) / 2
}

/// `[o description]` as a Rust string, for trace output. `o` must be an object.
pub unsafe fn describe(o: u64) -> String {
    extern "C" {
        fn objc_msgSend();
        fn sel_registerName(s: *const c_char) -> *mut c_void;
    }
    let f: extern "C" fn(u64, *mut c_void) -> u64 = std::mem::transmute(objc_msgSend as *const c_void);
    let d = f(o, sel_registerName(b"description\0".as_ptr() as _));
    if d == 0 {
        return "(nil)".into();
    }
    let p = f(d, sel_registerName(b"UTF8String\0".as_ptr() as _)) as *const c_char;
    if p.is_null() { "(?)".into() } else { CStr::from_ptr(p).to_string_lossy().replace('\n', " ") }
}
