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
        let mut cls = objc_getClass(b"NSBundle\0".as_ptr() as _);
        if cls.is_null() {
            // A guest without Foundation (a plain C tool) can still dlopen code that uses
            // NSBundle later; load Foundation so the swizzles are in place.
            extern "C" {
                fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            }
            dlopen(b"/System/Library/Frameworks/Foundation.framework/Foundation\0".as_ptr() as _, 1);
            cls = objc_getClass(b"NSBundle\0".as_ptr() as _);
        }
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

/// The app bundle a guest executable lives in (`X.app/Contents/MacOS/exe` -> `X.app`).
fn app_root(exe: &str) -> Option<String> {
    let root = bundle_root(exe);
    let p = std::path::Path::new(&root);
    if p.join("Contents/Info.plist").exists() && exe.starts_with(&format!("{}/Contents/MacOS/", root)) {
        Some(root)
    } else {
        None
    }
}

/// Make +[NSBundle mainBundle] the guest app. CoreFoundation honours CFProcessPath only
/// when the process is not restricted and CF has not cached its process path yet; on the
/// m27 VM (anxrun started by a root LaunchDaemon) it was ignored, the main bundle was
/// anxrun's own directory, NSApplicationMain found no NSMainNibFile and idled in its event
/// loop with no delegate. CF also derives the main bundle from the executable's own path,
/// so when the guest is an app and CF picked something else, re-exec anxrun from a link
/// (or copy) of itself inside the app's Contents/MacOS. ANX_NO_REEXEC=1 turns this off.
pub fn ensure_main_bundle(exe: &str, args: &[String]) {
    let root = match app_root(exe) {
        Some(r) => r,
        None => return,
    };
    let main = unsafe {
        let cls = objc_getClass(b"NSBundle\0".as_ptr() as _);
        if cls.is_null() {
            return;
        }
        let b = msg0(cls, "mainBundle");
        if b.is_null() { None } else { to_string(msg0(b, "bundlePath")) }
    };
    let main = main.unwrap_or_else(|| "(none)".into());
    let canon = |s: &str| std::fs::canonicalize(s).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| s.to_string());
    if canon(&main) == canon(&root) {
        eprintln!("anxrun: main bundle {}", main);
        return;
    }
    eprintln!("anxrun: main bundle is {} (CFProcessPath ignored), want {}", main, root);
    if std::env::var_os("ANX_NO_REEXEC").is_some() {
        return;
    }
    let me = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let host = std::path::Path::new(&root).join("Contents/MacOS/.anxrun");
    let same = |a: &std::path::Path, b: &std::path::Path| match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => {
            use std::os::unix::fs::MetadataExt;
            (x.dev(), x.ino()) == (y.dev(), y.ino()) || (x.len() == y.len() && std::fs::read(a).ok() == std::fs::read(b).ok())
        }
        _ => false,
    };
    if !same(&me, &host) {
        let _ = std::fs::remove_file(&host);
        if std::fs::hard_link(&me, &host).is_err() && std::fs::copy(&me, &host).is_err() {
            eprintln!("anxrun: cannot place a copy of anxrun in {}; carrying on", host.display());
            return;
        }
    }
    eprintln!("anxrun: re-exec from {}", host.display());
    std::env::set_var("ANX_NO_REEXEC", "1");
    std::env::remove_var("CFProcessPath");
    let cargs: Vec<CString> = std::iter::once(host.to_string_lossy().into_owned())
        .chain(args[1..].iter().cloned())
        .map(|a| CString::new(a).unwrap())
        .collect();
    let mut argv: Vec<*const c_char> = cargs.iter().map(|c| c.as_ptr()).collect();
    argv.push(std::ptr::null());
    extern "C" {
        fn execv(path: *const c_char, argv: *const *const c_char) -> i32;
    }
    unsafe { execv(cargs[0].as_ptr(), argv.as_ptr()) };
    eprintln!("anxrun: re-exec failed: {}", std::io::Error::last_os_error());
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
        let trace = std::env::var_os("ANX_TRACE").is_some();
        let ins = std::env::var("DYLD_INSERT_LIBRARIES").ok();
        {
            let label = to_string(msg1(dict, "objectForKey:", nsstring("Label"))).unwrap_or_else(|| "job".into());
            let old = msg1(dict, "objectForKey:", nsstring("EnvironmentVariables"));
            let env = if old.is_null() {
                msg0(objc_getClass(b"NSMutableDictionary\0".as_ptr() as _), "dictionary")
            } else {
                msg0(old, "mutableCopy")
            };
            if let Some(i) = ins {
                f(env, sel("setObject:forKey:"), nsstring(&i), nsstring("DYLD_INSERT_LIBRARIES"));
            }
            if trace {
                f(env, sel("setObject:forKey:"), nsstring("1"), nsstring("ANX_TRACE"));
            }
            f(m, sel("setObject:forKey:"), nsstring(&format!("/tmp/anxrun-{}.log", label)), nsstring("StandardErrorPath"));
            f(m, sel("setObject:forKey:"), env, nsstring("EnvironmentVariables"));
        }
        eprintln!("anxrun: SMJobSubmit {} -> under {}", exe, me);
        m
    }
}
