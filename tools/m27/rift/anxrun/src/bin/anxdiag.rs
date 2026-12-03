use std::os::raw::{c_char, c_int, c_void};
extern "C" {
    fn mmap(addr: *mut u8, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut u8;
    fn mprotect(addr: *mut u8, len: usize, prot: c_int) -> c_int;
    fn sysctlbyname(name: *const c_char, oldp: *mut c_void, oldlen: *mut usize, newp: *const c_void, newlen: usize) -> c_int;
    fn mach_vm_remap(target: u32, addr: *mut u64, size: u64, mask: u64, flags: c_int, src: u32, srcaddr: u64, copy: c_int, cur: *mut c_int, max: *mut c_int, inh: c_int) -> c_int;
    static mach_task_self_: u32;
}
fn try_map(desc: &str, len: usize, prot: c_int, flags: c_int) -> *mut u8 {
    let p = unsafe { mmap(std::ptr::null_mut(), len, prot, flags, -1, 0) };
    if p as isize == -1 {
        println!("{desc}: FAIL {}", std::io::Error::last_os_error());
    } else {
        println!("{desc}: ok {:p}", p);
    }
    p
}
fn rd(name: &str) {
    let c = std::ffi::CString::new(name).unwrap();
    let mut v: i32 = -1;
    let mut l = 4usize;
    let r = unsafe { sysctlbyname(c.as_ptr(), &mut v as *mut i32 as *mut c_void, &mut l, std::ptr::null(), 0) };
    println!("sysctl {name} = {} (r {r})", v);
}
fn main() {
    for n in ["vm.cs_process_enforcement", "vm.cs_force_kill", "vm.cs_force_hard", "vm.cs_debug", "vm.cs_library_validation", "kern.cs_enforcement_disable"] {
        rd(n);
    }
    try_map("jit 1M rwx", 1 << 20, 7, 0x1002 | 0x800);
    try_map("jit 64M rwx", 1 << 26, 7, 0x1002 | 0x800);
    try_map("jit 1M rw", 1 << 20, 3, 0x1002 | 0x800);
    try_map("rwx 1M", 1 << 20, 7, 0x1002);
    let rw = try_map("rw 1M", 1 << 20, 3, 0x1002);
    if rw as isize != -1 {
        unsafe { *rw = 0xc3 };
        let r = unsafe { mprotect(rw, 1 << 20, 5) };
        println!("mprotect rw->rx: {} {}", r, if r != 0 { std::io::Error::last_os_error().to_string() } else { String::new() });
        if r == 0 {
            let f: extern "C" fn() = unsafe { std::mem::transmute(rw) };
            f();
            println!("executed ret from rx page ok");
        }
    }
    let task = unsafe { mach_task_self_ };
    let mut dst: u64 = 0;
    let (mut cur, mut max) = (0, 0);
    let src = try_map("rw 1M for remap", 1 << 20, 3, 0x1002);
    let r = unsafe { mach_vm_remap(task, &mut dst, 1 << 20, 0, 1, task, src as u64, 0, &mut cur, &mut max, 1) };
    println!("mach_vm_remap: kr {r} dst {:x} cur {cur} max {max}", dst);
    if r == 0 {
        let pr = unsafe { mprotect(dst as *mut u8, 1 << 20, 5) };
        println!("mprotect alias rx: {} {}", pr, if pr != 0 { std::io::Error::last_os_error().to_string() } else { String::new() });
        if pr == 0 {
            unsafe { *src = 0xc3 };
            let f: extern "C" fn() = unsafe { std::mem::transmute(dst) };
            f();
            println!("executed via rx alias ok");
        }
    }
}
