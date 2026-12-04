use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_void};

extern "C" {
    fn dlsym(h: *mut c_void, s: *const c_char) -> *mut c_void;
    fn dlopen(p: *const c_char, m: c_int) -> *mut c_void;
    fn mach_vm_protect(t: u32, a: u64, s: u64, max: c_int, p: c_int) -> c_int;
    static mach_task_self_: u32;
    fn syscall(n: c_int, ...) -> c_int;
    fn getprogname() -> *const c_char;
    fn CFStringGetCString(s: *const c_void, buf: *mut c_char, len: isize, enc: u32) -> bool;
    fn CFStringCreateWithCString(a: *const c_void, s: *const c_char, enc: u32) -> *const c_void;
    fn CFRelease(c: *const c_void);
}

const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
const SYS_SYSCTLBYNAME: c_int = 274;
const IBOOT: &[u8] = b"IODeviceTree:/chosen/iBoot";

static mut TARGET: [u8; 64] = [0; 64];
static mut TLEN: usize = 0;
static mut FROM_PATH_MIG: usize = 0;

fn note(s: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/anx_spoof.log") {
        let p = unsafe { CStr::from_ptr(getprogname()) }.to_string_lossy().into_owned();
        let _ = writeln!(f, "{} {} {}", std::process::id(), p, s);
    }
}

unsafe fn patch(name: &[u8], to: usize) -> bool {
    let f = dlsym(RTLD_DEFAULT, name.as_ptr() as *const c_char) as usize;
    if f == 0 {
        note(&format!("no symbol {}", String::from_utf8_lossy(&name[..name.len() - 1])));
        return false;
    }
    let mut code = [0u8; 12];
    code[0] = 0x48;
    code[1] = 0xb8;
    code[2..10].copy_from_slice(&(to as u64).to_le_bytes());
    code[10] = 0xff;
    code[11] = 0xe0;
    let r = mach_vm_protect(mach_task_self_, f as u64, 12, 0, 1 | 2 | 0x10);
    if r != 0 {
        note(&format!("protect failed {} for {}", r, String::from_utf8_lossy(&name[..name.len() - 1])));
        return false;
    }
    std::ptr::copy_nonoverlapping(code.as_ptr(), f as *mut u8, 12);
    mach_vm_protect(mach_task_self_, f as u64, 12, 0, 1 | 4);
    true
}

pub fn install() {
    let t = match std::fs::read_to_string("/tmp/anx_spoof_target") {
        Ok(s) => s.trim().to_string(),
        Err(_) => return,
    };
    if t.is_empty() || t.len() >= 63 {
        return;
    }
    unsafe {
        dlopen(b"/System/Library/Frameworks/IOKit.framework/IOKit\0".as_ptr() as *const c_char, 1);
        dlopen(b"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation\0".as_ptr() as *const c_char, 1);
        TARGET[..t.len()].copy_from_slice(t.as_bytes());
        TLEN = t.len();
        FROM_PATH_MIG = dlsym(RTLD_DEFAULT, b"IORegistryEntryCopyFromPath\0".as_ptr() as *const c_char) as usize;
        let a = patch(b"sysctlbyname\0", hk_sysctlbyname as usize);
        let b = if FROM_PATH_MIG != 0 {
            patch(b"IORegistryEntryFromPath\0", hk_from_path as usize)
        } else {
            false
        };
        let c = false;
        note(&format!("installed sysctl={} fromPath={} copyFromPath={} mig={:#x}", a, b, c, FROM_PATH_MIG));
    }
}

unsafe extern "C" fn hk_sysctlbyname(n: *const c_char, o: *mut c_void, ol: *mut usize, nw: *mut c_void, nl: usize) -> c_int {
    if !n.is_null() {
        let name = CStr::from_ptr(n).to_bytes();
        if name == b"hw.target" {
            note("sysctl hw.target spoofed");
            let need = TLEN + 1;
            if !ol.is_null() {
                if !o.is_null() {
                    let k = need.min(*ol);
                    for i in 0..k {
                        *(o as *mut u8).add(i) = if i < TLEN { TARGET[i] } else { 0 };
                    }
                }
                *ol = need;
            }
            return 0;
        }
        if name.starts_with(b"hw.") || name.starts_with(b"kern.hv") || name.starts_with(b"machdep.cpu.f") {
            note(&format!("sysctl {}", String::from_utf8_lossy(name)));
        }
        return syscall(SYS_SYSCTLBYNAME, n, name.len(), o, ol, nw, nl);
    }
    syscall(SYS_SYSCTLBYNAME, n, 0usize, o, ol, nw, nl)
}

unsafe fn from_path(port: u32, p: &[u8]) -> u32 {
    let mut buf = [0u8; 512];
    let p = if p == IBOOT { &b"IODeviceTree:/chosen"[..] } else { p };
    let k = p.len().min(511);
    buf[..k].copy_from_slice(&p[..k]);
    let cf = CFStringCreateWithCString(std::ptr::null(), buf.as_ptr() as *const c_char, 0x0800_0100);
    if cf.is_null() {
        return 0;
    }
    let f: unsafe extern "C" fn(u32, *const c_void) -> u32 = std::mem::transmute(FROM_PATH_MIG);
    let e = f(port, cf);
    CFRelease(cf);
    e
}

unsafe extern "C" fn hk_from_path(port: u32, path: *const c_char) -> u32 {
    if path.is_null() {
        return 0;
    }
    let p = CStr::from_ptr(path).to_bytes();
    if p.starts_with(b"IODeviceTree:/chosen") || p.starts_with(b"IODeviceTree:/efi") || p == b"IOService:/" {
        note(&format!("fromPath {}", String::from_utf8_lossy(p)));
    }
    from_path(port, p)
}
