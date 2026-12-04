//! NSBundle support for guest code.
//!
//! The installer loads its UI from arm64e plug-ins (PlugIns/IA.bundle) with
//! -[NSBundle loadAndReturnError:]. Native Foundation would dlopen them, which fails on
//! an x86_64 host. These swizzles route bundles whose executable has no x86_64 slice
//! through anxrun's loader instead, and make +bundleForClass: answer with the guest
//! image's bundle so plug-in classes find their own nibs and strings.

use crate::{loader::Loader, objc, rt};
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};

type Id = *mut c_void;

extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn object_getClass(o: Id) -> Id;
    fn class_getInstanceMethod(cls: Id, sel: Id) -> Id;
    fn class_getClassMethod(cls: Id, sel: Id) -> Id;
    fn method_setImplementation(m: Id, imp: *const c_void) -> *const c_void;
    fn sel_registerName(s: *const c_char) -> Id;
    fn objc_msgSend();
}

pub static mut LOADER: Option<Loader> = None;
static mut LOADED: Option<HashSet<String>> = None;
static mut ORIG_LOAD_ERR: usize = 0;
static mut ORIG_LOAD: usize = 0;
static mut ORIG_IS_LOADED: usize = 0;
static mut ORIG_FOR_CLASS: usize = 0;
static mut ORIG_PRINCIPAL: usize = 0;

fn sel(s: &str) -> Id {
    let c = CString::new(s).unwrap();
    unsafe { sel_registerName(c.as_ptr()) }
}

unsafe fn msg0(o: Id, s: &str) -> Id {
    let f: extern "C" fn(Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const c_void);
    f(o, sel(s))
}

unsafe fn msg1(o: Id, s: &str, a: Id) -> Id {
    let f: extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const c_void);
    f(o, sel(s), a)
}

unsafe fn nsstring(s: &str) -> Id {
    let c = CString::new(s).unwrap();
    let f: extern "C" fn(Id, Id, *const c_char) -> Id = std::mem::transmute(objc_msgSend as *const c_void);
    f(objc_getClass(b"NSString\0".as_ptr() as _), sel("stringWithUTF8String:"), c.as_ptr())
}

unsafe fn to_string(s: Id) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let p = msg0(s, "UTF8String") as *const c_char;
    if p.is_null() {
        return None;
    }
    Some(CStr::from_ptr(p).to_string_lossy().into_owned())
}

fn loaded() -> &'static mut HashSet<String> {
    unsafe { (*std::ptr::addr_of_mut!(LOADED)).get_or_insert_with(HashSet::new) }
}

/// True when the Mach-O at `path` has no x86_64 code, so native dlopen cannot load it.
pub fn guest_only(path: &str) -> bool {
    let b = match std::fs::read(path) {
        Ok(b) if b.len() >= 8 => b,
        _ => return false,
    };
    const X86_64: u32 = 0x0100_0007;
    let be = u32::from_be_bytes(b[0..4].try_into().unwrap());
    if be == 0xcafe_babe {
        let n = u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize;
        return !(0..n).any(|k| {
            let o = 8 + k * 20;
            o + 4 <= b.len() && u32::from_be_bytes(b[o..o + 4].try_into().unwrap()) == X86_64
        });
    }
    let le = u32::from_le_bytes(b[0..4].try_into().unwrap());
    le == 0xfeed_facf && u32::from_le_bytes(b[4..8].try_into().unwrap()) != X86_64
}

/// Directory a bundle object should be made from for a guest image path.
pub fn bundle_root(image: &str) -> String {
    if let Some(i) = image.find(".framework/") {
        return image[..i + 10].to_string();
    }
    let p = std::path::Path::new(image);
    let dir = p.parent().unwrap_or(p);
    if dir.file_name().map(|n| n == "MacOS").unwrap_or(false) {
        if let Some(c) = dir.parent() {
            if c.file_name().map(|n| n == "Contents").unwrap_or(false) {
                if let Some(b) = c.parent() {
                    return b.to_string_lossy().into_owned();
                }
            }
        }
    }
    dir.to_string_lossy().into_owned()
}

/// Load a guest image while native code waits for it. The caller is native (Foundation),
/// so the guest lock is free; take it so no other thread runs guest code meanwhile.
fn load_guest(path: &str) {
    rt::lock();
    unsafe {
        let ld = (*std::ptr::addr_of_mut!(LOADER)).as_mut().expect("loader");
        let g = (*std::ptr::addr_of_mut!(rt::GUEST)).as_mut().expect("guest");
        ld.load(path, g);
    }
    rt::unlock();
}

unsafe fn try_guest_load(this: Id) -> Option<bool> {
    let path = to_string(msg0(this, "executablePath"))?;
    if !guest_only(&path) {
        return None;
    }
    if loaded().contains(&path) {
        return Some(true);
    }
    eprintln!("anxrun: NSBundle load -> guest {}", path);
    load_guest(&path);
    loaded().insert(path);
    Some(true)
}

extern "C" fn load_err(this: Id, cmd: Id, err: *mut Id) -> i8 {
    unsafe {
        if let Some(ok) = try_guest_load(this) {
            return ok as i8;
        }
        let f: extern "C" fn(Id, Id, *mut Id) -> i8 = std::mem::transmute(ORIG_LOAD_ERR);
        f(this, cmd, err)
    }
}

extern "C" fn load(this: Id, cmd: Id) -> i8 {
    unsafe {
        if let Some(ok) = try_guest_load(this) {
            return ok as i8;
        }
        let f: extern "C" fn(Id, Id) -> i8 = std::mem::transmute(ORIG_LOAD);
        f(this, cmd)
    }
}

extern "C" fn is_loaded(this: Id, cmd: Id) -> i8 {
    unsafe {
        if let Some(p) = to_string(msg0(this, "executablePath")) {
            if loaded().contains(&p) {
                return 1;
            }
        }
        let f: extern "C" fn(Id, Id) -> i8 = std::mem::transmute(ORIG_IS_LOADED);
        f(this, cmd)
    }
}

extern "C" fn bundle_for_class(this: Id, cmd: Id, cls: Id) -> Id {
    unsafe {
        if let Some(path) = objc::reg().owner.get(&(cls as u64)).cloned() {
            let root = bundle_root(&path);
            let b = msg1(objc_getClass(b"NSBundle\0".as_ptr() as _), "bundleWithPath:", nsstring(&root));
            if !b.is_null() {
                return b;
            }
        }
        let f: extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(ORIG_FOR_CLASS);
        f(this, cmd, cls)
    }
}

/// Foundation answers nil for bundles it did not load itself, so look the class up by
/// the Info.plist's NSPrincipalClass, falling back to the first class the image defined.
extern "C" fn principal_class(this: Id, cmd: Id) -> Id {
    unsafe {
        if let Some(path) = to_string(msg0(this, "executablePath")) {
            if loaded().contains(&path) && guest_only(&path) {
                let key = nsstring("NSPrincipalClass");
                if let Some(name) = to_string(msg1(this, "objectForInfoDictionaryKey:", key)) {
                    let c = CString::new(name).unwrap();
                    let cls = objc_getClass(c.as_ptr());
                    if !cls.is_null() {
                        return cls;
                    }
                }
                let r = objc::reg();
                if let Some(&c) = r.order.iter().find(|c| r.owner.get(c).map(|p| p == &path).unwrap_or(false)) {
                    return c as Id;
                }
            }
        }
        let f: extern "C" fn(Id, Id) -> Id = std::mem::transmute(ORIG_PRINCIPAL);
        f(this, cmd)
    }
}

pub fn install(ld: Loader, main_exe: &str) {
    unsafe {
        let set = loaded();
        set.insert(main_exe.to_string());
        LOADER = Some(ld);
        let cls = objc_getClass(b"NSBundle\0".as_ptr() as _);
        let swz = |m: Id, imp: *const c_void| -> usize {
            assert!(!m.is_null());
            method_setImplementation(m, imp) as usize
        };
        ORIG_LOAD_ERR = swz(class_getInstanceMethod(cls, sel("loadAndReturnError:")), load_err as *const c_void);
        ORIG_LOAD = swz(class_getInstanceMethod(cls, sel("load")), load as *const c_void);
        ORIG_IS_LOADED = swz(class_getInstanceMethod(cls, sel("isLoaded")), is_loaded as *const c_void);
        ORIG_PRINCIPAL = swz(class_getInstanceMethod(cls, sel("principalClass")), principal_class as *const c_void);
        ORIG_FOR_CLASS = swz(class_getClassMethod(cls, sel("bundleForClass:")), bundle_for_class as *const c_void);
        let _ = object_getClass;
    }
}

/// SMJobSubmit job dictionary: when the job's program is arm64-only, return a copy that
/// runs it under this anxrun (Program = anxrun, ProgramArguments = [anxrun, original...]),
/// so launchd can start the installer's helper (osinstallersetupd) on x86.
pub fn rewrite_job(dict: Id) -> Id {
    unsafe {
        if dict.is_null() {
            return dict;
        }
        let args = msg1(dict, "objectForKey:", nsstring("ProgramArguments"));
        let prog = to_string(msg1(dict, "objectForKey:", nsstring("Program")));
        let first = if args.is_null() { None } else { to_string(msg0(args, "firstObject")) };
        let exe = match prog.or(first) {
            Some(p) => p,
            None => return dict,
        };
        if !guest_only(&exe) {
            return dict;
        }
        let me = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let m = msg0(dict, "mutableCopy");
        let na = msg0(objc_getClass(b"NSMutableArray\0".as_ptr() as _), "array");
        msg1(na, "addObject:", nsstring(&me));
        if args.is_null() {
            msg1(na, "addObject:", nsstring(&exe));
        } else {
            let n = msg0(args, "count") as usize;
            for k in 0..n {
                let f: extern "C" fn(Id, Id, usize) -> Id = std::mem::transmute(objc_msgSend as *const c_void);
                let a = f(args, sel("objectAtIndex:"), k);
                // ProgramArguments[0] is argv[0]; anxrun wants the real path there.
                msg1(na, "addObject:", if k == 0 { nsstring(&exe) } else { a });
            }
        }
        let f: extern "C" fn(Id, Id, Id, Id) = std::mem::transmute(objc_msgSend as *const c_void);
        f(m, sel("setObject:forKey:"), na, nsstring("ProgramArguments"));
        f(m, sel("setObject:forKey:"), nsstring(&me), nsstring("Program"));
        eprintln!("anxrun: SMJobSubmit {} -> under {}", exe, me);
        m
    }
}
