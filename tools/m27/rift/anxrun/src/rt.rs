use crate::{native_call, Guest};
use anathema_xlat::run::{nzcv_to_flags, Ctx, Runner, Stop};
use anathema_xlat::trans::{Config, MemModel};
use std::os::raw::{c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};

pub const EXIT_PC: u64 = 0x0000_0dea_d000;
pub const REV_EXIT: u64 = 0x0000_0dea_e000;

pub static mut GUEST: Option<Guest> = None;
pub static mut RUNNER: Option<Runner> = None;
pub static mut EFLAGS_BASE: u64 = 0;
pub static OWNER: AtomicU64 = AtomicU64::new(0);

fn tid() -> u64 {
    thread_local!(static T: u8 = 0);
    T.with(|t| t as *const u8 as u64)
}

pub fn lock() {
    let me = tid();
    loop {
        if OWNER.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed).is_ok() {
            return;
        }
        std::thread::yield_now();
    }
}

pub fn unlock() {
    OWNER.store(0, Ordering::Release);
}

thread_local! {
    pub static GSP: std::cell::Cell<u64> = std::cell::Cell::new(0);
}

extern "C" {
    fn mmap(addr: *mut u8, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut u8;
    fn sigaction(sig: c_int, act: *const SigAction, old: *mut SigAction) -> c_int;
    fn sigaltstack(ss: *const StackT, old: *mut StackT) -> c_int;
    fn exit(code: c_int) -> !;
}

#[repr(C)]
struct SigAction {
    handler: usize,
    mask: u32,
    flags: c_int,
}

#[repr(C)]
struct StackT {
    sp: *mut u8,
    size: usize,
    flags: c_int,
}

pub fn guest() -> &'static Guest {
    unsafe { (*std::ptr::addr_of!(GUEST)).as_ref().unwrap() }
}

fn runner() -> &'static mut Runner {
    unsafe { (*std::ptr::addr_of_mut!(RUNNER)).as_mut().unwrap() }
}

pub fn init(cfg: Config) {
    unsafe {
        EFLAGS_BASE = cfg.eflags_base as u64;
        RUNNER = Some(Runner::new(cfg));
    }
    install_fault_handler();
}

pub fn new_ctx() -> Ctx {
    let mut c = Ctx::default();
    c.flags = nzcv_to_flags(0, unsafe { EFLAGS_BASE });
    c
}

pub fn thread_stack() -> u64 {
    GSP.with(|s| {
        if s.get() == 0 {
            let len = 4usize << 20;
            let p = unsafe { mmap(std::ptr::null_mut(), len, 3, 0x1002, -1, 0) } as u64;
            s.set((p + len as u64 - 256) & !15);
        }
        s.get()
    })
}

static mut PCT: u64 = 0;

/// ANX_RING: run one block at a time and remember the last guest block pcs (with x0, x1)
/// so a fatal fault can say where the guest was.
pub static mut RING: [(u64, u64, u64); 64] = [(0, 0, 0); 64];
pub static mut RING_N: usize = 0;

pub fn dump_ring() {
    unsafe {
        let n = RING_N;
        for k in n.saturating_sub(64)..n {
            let (pc, x0, x1) = RING[k % 64];
            eprintln!("anxrun: ring pc {:x} x0 {:x} x1 {:x}", pc, x0, x1);
        }
    }
}

pub fn run_guest(ctx: &mut Ctx, stop_at: u64) {
    let pctrace = std::env::var_os("ANX_PCTRACE").is_some();
    let ring = std::env::var_os("ANX_RING").is_some();
    loop {
        if ring {
            unsafe {
                RING[RING_N % 64] = (ctx.pc, ctx.x[0], ctx.x[1]);
                RING_N += 1;
            }
        }
        let pc = ctx.pc;
        if pc == stop_at {
            return;
        }
        if pc == EXIT_PC {
            eprintln!("anxrun: guest exited {}", ctx.x[0] as i32);
            unsafe { exit(ctx.x[0] as i32) };
        }
        if !guest().in_code(pc) && pc != REV_EXIT {
            let ret = ctx.x[30];
            let sp = ctx.x[31];
            let old = GSP.with(|s| s.get());
            GSP.with(|s| s.set((sp - 512) & !15));
            native_call(pc, ctx);
            GSP.with(|s| s.set(old));
            ctx.pc = ret;
            continue;
        }
        let budget = if pctrace && unsafe { PCT } < 3000 {
            unsafe { PCT += 1 };
            eprintln!("anxrun: pc {:x} sp {:x} x0 {:x} x1 {:x} lr {:x}", ctx.pc, ctx.x[31], ctx.x[0], ctx.x[1], ctx.x[30]);
            1
        } else if ring {
            1
        } else {
            1 << 30
        };
        match runner().run_until_stop(ctx, guest(), budget) {
            Stop::Interp(pc) => {
                if pc == stop_at {
                    return;
                }
                if pc == EXIT_PC {
                    eprintln!("anxrun: guest exited {}", ctx.x[0] as i32);
                    unsafe { exit(ctx.x[0] as i32) };
                }
                if !guest().in_code(pc) {
                    let ret = ctx.x[30];
                    let sp = ctx.x[31];
                    let old = GSP.with(|s| s.get());
                    GSP.with(|s| s.set((sp - 512) & !15));
                    native_call(pc, ctx);
                    GSP.with(|s| s.set(old));
                    ctx.pc = ret;
                    continue;
                }
                let w = unsafe { *(pc as *const u32) };
                if crate::interp::step(ctx, w) {
                    continue;
                }
                eprintln!("anxrun: guest insn needs interp at {:x}: {:08x}", pc, w);
                unsafe { exit(70) };
            }
            Stop::Refused(e) => {
                let pc = ctx.pc;
                if !guest().in_code(pc) && pc != stop_at && pc != EXIT_PC && pc != REV_EXIT {
                    let ret = ctx.x[30];
                    let sp = ctx.x[31];
                    let old = GSP.with(|s| s.get());
                    GSP.with(|s| s.set((sp - 512) & !15));
                    native_call(pc, ctx);
                    GSP.with(|s| s.set(old));
                    ctx.pc = ret;
                    continue;
                }
                if pc == stop_at {
                    return;
                }
                if pc == EXIT_PC {
                    eprintln!("anxrun: guest exited {}", ctx.x[0] as i32);
                    unsafe { exit(ctx.x[0] as i32) };
                }
                if guest().in_code(pc) && pc & 3 == 0 {
                    let w = unsafe { *(pc as *const u32) };
                    if crate::interp::step(ctx, w) {
                        continue;
                    }
                }
                eprintln!("anxrun: refused at {:x}: {}", pc, e);
                unsafe { exit(71) };
            }
            Stop::Budget => {}
        }
    }
}

core::arch::global_asm!(
    ".globl _anx_reverse",
    "_anx_reverse:",
    "push rbp",
    "mov rbp, rsp",
    "sub rsp, 144",
    "mov [rsp + 0], rdi",
    "mov [rsp + 8], rsi",
    "mov [rsp + 16], rdx",
    "mov [rsp + 24], rcx",
    "mov [rsp + 32], r8",
    "mov [rsp + 40], r9",
    "movsd [rsp + 48], xmm0",
    "movsd [rsp + 56], xmm1",
    "movsd [rsp + 64], xmm2",
    "movsd [rsp + 72], xmm3",
    "movsd [rsp + 80], xmm4",
    "movsd [rsp + 88], xmm5",
    "movsd [rsp + 96], xmm6",
    "movsd [rsp + 104], xmm7",
    "mov rdi, rsp",
    "mov rsi, r11",
    "lea rdx, [rbp + 16]",
    "call _anx_reverse_rs",
    "mov rax, [rsp + 0]",
    "mov rdx, [rsp + 8]",
    "movsd xmm0, [rsp + 48]",
    "movsd xmm1, [rsp + 56]",
    "leave",
    "ret",
);

extern "C" {
    fn anx_reverse();
}

#[no_mangle]
pub extern "C" fn anx_reverse_rs(frame: *mut u64, target: u64, stk: *const u64) {
    lock();
    let mut ctx = new_ctx();
    unsafe {
        for k in 0..6 {
            ctx.x[k] = *frame.add(k);
        }
        ctx.x[6] = *stk;
        ctx.x[7] = *stk.add(1);
        for k in 0..8 {
            ctx.q[k][..8].copy_from_slice(&(*frame.add(6 + k)).to_le_bytes());
        }
    }
    let sp = thread_stack();
    ctx.x[31] = sp;
    ctx.x[30] = REV_EXIT;
    ctx.pc = target;
    let types = crate::objc::reg().imp_types.get(&target).cloned();
    let sig = types.as_deref().and_then(crate::abi::parse_sig).filter(|(r, a)| crate::abi::needs_marshal(r, a));
    if let Some((ret, args)) = sig {
        typed_reverse(frame, stk, &mut ctx, &ret, &args);
        unlock();
        return;
    }
    if std::env::var_os("ANX_TRACE").is_some() {
        eprintln!("anxrun: reverse call {:x}({:x}, {:x})", target, ctx.x[0], ctx.x[1]);
    }
    run_guest(&mut ctx, REV_EXIT);
    unsafe {
        *frame = ctx.x[0];
        *frame.add(1) = ctx.x[1];
        *frame.add(6) = u64::from_le_bytes(ctx.q[0][..8].try_into().unwrap());
        *frame.add(7) = u64::from_le_bytes(ctx.q[1][..8].try_into().unwrap());
    }
    unlock();
}

/// Native caller -> guest method with a struct somewhere in its signature.
fn typed_reverse(frame: *mut u64, stk: *const u64, ctx: &mut Ctx, ret: &crate::abi::Ty, args: &[crate::abi::Ty]) {
    use crate::abi;
    let mut xin = abi::X86In { gpr: [0; 6], sse: [0; 8], stack: stk as u64, gi: 0, si: 0, off: 0 };
    unsafe {
        for k in 0..6 {
            xin.gpr[k] = *frame.add(k);
        }
        for k in 0..8 {
            xin.sse[k] = *frame.add(6 + k);
        }
    }
    let mem_ret = abi::x86_ret_memory(ret);
    let hidden = if mem_ret {
        xin.gi = 1;
        xin.gpr[0]
    } else {
        0
    };
    let vals: Vec<Vec<u8>> = args.iter().map(|t| xin.read(t)).collect();
    let mut ao = abi::ArmOut::new();
    for (t, v) in args.iter().zip(&vals) {
        ao.put(t, v);
    }
    let sp = ao.finish(ctx, ctx.x[31]);
    ctx.x[31] = sp & !15;
    let mut tmp = vec![0u8; ret.size() + 16];
    if abi::arm_ret_indirect(ret) {
        ctx.x[8] = if mem_ret { hidden } else { tmp.as_mut_ptr() as u64 };
    }
    if std::env::var_os("ANX_TRACE").is_some() {
        eprintln!("anxrun: typed reverse {:x} ret {:?} args {}", ctx.pc, ret, args.len());
    }
    run_guest(ctx, REV_EXIT);
    // x8 is scratch for the callee: an indirect result is already in place at the
    // pointer passed in, and must not be read back through ctx.x[8].
    let b = if abi::arm_ret_indirect(ret) { vec![] } else { abi::arm_get_ret(ctx, ret) };
    unsafe {
        if mem_ret {
            if !abi::arm_ret_indirect(ret) {
                std::ptr::copy_nonoverlapping(b.as_ptr(), hidden as *mut u8, b.len());
            }
            *frame = hidden;
        } else {
            let r = abi::x86_set_ret(ret, &b);
            *frame = r[0];
            *frame.add(1) = r[1];
            *frame.add(6) = r[2];
            *frame.add(7) = r[3];
        }
    }
}

thread_local! {
    static LASTC: std::cell::RefCell<std::collections::VecDeque<(String, [u64; 4])>> = std::cell::RefCell::new(std::collections::VecDeque::new());
}

pub fn note_call(name: &str, ctx: &Ctx) {
    if name.starts_with("objc_re") || name.starts_with("objc_autorelease") {
        return;
    }
    LASTC.with(|l| {
        let mut l = l.borrow_mut();
        if l.len() >= 8 {
            l.pop_front();
        }
        l.push_back((name.to_string(), [ctx.x[0], ctx.x[1], ctx.x[2], ctx.x[3]]));
    });
}

fn sym_of(a: u64) -> String {
    #[repr(C)]
    struct Dl {
        fname: *const std::os::raw::c_char,
        fbase: *mut c_void,
        sname: *const std::os::raw::c_char,
        saddr: *mut c_void,
    }
    extern "C" {
        fn dladdr(a: *const c_void, i: *mut Dl) -> c_int;
    }
    unsafe {
        let mut i = Dl { fname: std::ptr::null(), fbase: std::ptr::null_mut(), sname: std::ptr::null(), saddr: std::ptr::null_mut() };
        if dladdr(a as *const c_void, &mut i) == 0 {
            return String::from("?");
        }
        let f = if i.fname.is_null() { String::new() } else { std::ffi::CStr::from_ptr(i.fname).to_string_lossy().rsplit('/').next().unwrap_or("").to_string() };
        let s = if i.sname.is_null() { String::from("?") } else { std::ffi::CStr::from_ptr(i.sname).to_string_lossy().into_owned() };
        format!("{}`{}+{:#x}", f, s, a.wrapping_sub(i.saddr as u64))
    }
}

extern "C" fn on_fault(_sig: c_int, _info: *mut c_void, uc: *mut c_void) {
    unsafe {
        let mc = *((uc as *mut u8).add(48) as *const *mut u64);
        let ss = (mc as *mut u8).add(16) as *mut u64;
        let rip = *ss.add(16);
        if guest().in_code(rip) || guest().in_image(rip) {
            *ss.add(11) = rip;
            *ss.add(16) = anx_reverse as usize as u64;
            return;
        }
        eprintln!("anxrun: fatal fault rip {:x} addr {:x}", rip, *(mc as *const u64).add(1));
        eprintln!("anxrun: fault at {}", sym_of(rip));
        let mut bp = *ss.add(6);
        for _ in 0..14 {
            if bp < 0x1000 || bp & 7 != 0 {
                break;
            }
            let ret = *((bp + 8) as *const u64);
            eprintln!("anxrun:   from {:x} {}", ret, sym_of(ret));
            bp = *(bp as *const u64);
        }
        LASTC.with(|l| {
            for (n, a) in l.borrow().iter() {
                eprintln!("anxrun: recent call {} x0 {:x} x1 {:x} x2 {:x} x3 {:x}", n, a[0], a[1], a[2], a[3]);
            }
        });
        dump_ring();
        exit(139);
    }
}

fn install_fault_handler() {
    unsafe {
        let len = 256 << 10;
        let st = StackT { sp: mmap(std::ptr::null_mut(), len, 3, 0x1002, -1, 0), size: len, flags: 0 };
        sigaltstack(&st, std::ptr::null_mut());
        let act = SigAction { handler: on_fault as usize, mask: 0, flags: 0x40 | 0x1 };
        sigaction(11, &act, std::ptr::null_mut());
        sigaction(10, &act, std::ptr::null_mut());
    }
}
