mod spoof;
mod autoclick;
mod abi;
mod bundle;
mod interp;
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

/// How the variadic part of a call is laid out. arm64 Apple passes every variadic
/// argument in 8-byte stack slots; x86_64 continues them in the free argument
/// registers (ints in GPRs, doubles in XMMs) and then the stack, so the bridge has to
/// know how many there are and which are floating point.
#[derive(Clone, Copy)]
enum Va {
    /// printf-style C string format at this argument index.
    CFmt(usize),
    /// NSString/CFString format at this argument index.
    ObjFmt(usize),
    /// nil-terminated list of ids (the nil is passed too).
    Nil,
    /// this many extra integer arguments (open's mode, fcntl's arg).
    Ints(usize),
}

/// (name, number of fixed arguments, layout of the rest)
const VARIADIC: &[(&str, usize, Va)] = &[
    ("printf", 1, Va::CFmt(0)), ("fprintf", 2, Va::CFmt(1)), ("sprintf", 2, Va::CFmt(1)),
    ("snprintf", 3, Va::CFmt(2)), ("asprintf", 2, Va::CFmt(1)), ("dprintf", 2, Va::CFmt(1)),
    ("__sprintf_chk", 4, Va::CFmt(3)), ("__snprintf_chk", 5, Va::CFmt(4)),
    ("syslog", 2, Va::CFmt(1)), ("err", 2, Va::CFmt(1)), ("errx", 2, Va::CFmt(1)),
    ("warn", 1, Va::CFmt(0)), ("warnx", 1, Va::CFmt(0)),
    ("open", 2, Va::Ints(1)), ("openat", 3, Va::Ints(1)), ("fcntl", 2, Va::Ints(1)), ("ioctl", 2, Va::Ints(1)),
    ("NSLog", 1, Va::ObjFmt(0)), ("CFStringCreateWithFormat", 3, Va::ObjFmt(2)),
    ("CFStringAppendFormat", 3, Va::ObjFmt(2)),
    ("NSRunAlertPanel", 5, Va::ObjFmt(1)), ("NSRunCriticalAlertPanel", 5, Va::ObjFmt(1)),
    ("NSRunInformationalAlertPanel", 5, Va::ObjFmt(1)),
];

/// Functions taking a va_list, and the argument index of it.
const VALIST: &[(&str, usize)] = &[
    ("vprintf", 1), ("vfprintf", 2), ("vsprintf", 2), ("vsnprintf", 3), ("vasprintf", 2), ("vdprintf", 2),
    ("__vsnprintf_chk", 5), ("__vsprintf_chk", 4), ("vsyslog", 2), ("verr", 2), ("verrx", 2), ("vwarn", 1),
    ("vwarnx", 1), ("NSLogv", 1), ("CFStringCreateWithFormatAndArguments", 3), ("CFStringAppendFormatAndArguments", 3),
];

/// x86_64 SysV va_list. With gp_offset 48 and fp_offset 176 every register is marked
/// used, so va_arg reads each argument from overflow_arg_area in 8-byte steps, which is
/// exactly an arm64 Apple va_list (a pointer to 8-byte slots).
#[repr(C)]
struct X86VaList {
    gp_offset: u32,
    fp_offset: u32,
    overflow_arg_area: u64,
    reg_save_area: u64,
}

/// Index of the va_list argument of a message, for selectors whose last part is
/// "arguments" (initWithFormat:arguments:, initWithFormat:locale:arguments:, raise:format:arguments:).
fn msg_valist(sel: u64) -> Option<usize> {
    if sel == 0 {
        return None;
    }
    let s = unsafe { CStr::from_ptr(sel_getName(sel as *mut c_void)) }.to_str().ok()?;
    let parts: Vec<&str> = s.trim_end_matches(':').split(':').collect();
    if s.ends_with(':') && *parts.last()? == "arguments" {
        Some(2 + parts.len() - 1)
    } else {
        None
    }
}

extern "C" {
    fn sel_getName(s: *mut c_void) -> *const c_char;
    fn objc_msgSend();
}

/// Variadic layout of an Objective-C message from its selector: a part named ...Format:
/// (stringWithFormat:, raise:format:, initWithFormat:locale:) takes a format and its
/// arguments; a last part ending in Objects or ObjectsAndKeys takes a nil-terminated
/// list. Selectors ending in arguments: take a va_list and are not variadic.
fn msg_variadic(sel: u64) -> Option<(usize, Va)> {
    if sel == 0 {
        return None;
    }
    let s = unsafe { CStr::from_ptr(sel_getName(sel as *mut c_void)) }.to_str().ok()?;
    if !s.ends_with(':') {
        return None;
    }
    let parts: Vec<&str> = s.trim_end_matches(':').split(':').collect();
    let last = *parts.last()?;
    let nfixed = 2 + parts.len();
    if last == "arguments" {
        return None;
    }
    if let Some(i) = parts.iter().position(|p| p.ends_with("Format") || *p == "format") {
        return Some((nfixed, Va::ObjFmt(2 + i)));
    }
    if last.ends_with("Objects") || last.ends_with("ObjectsAndKeys") {
        return Some((nfixed, Va::Nil));
    }
    None
}

/// UTF-8 bytes of an NSString / CFString object.
fn objstr(o: u64) -> Vec<u8> {
    if o == 0 {
        return vec![];
    }
    let f: extern "C" fn(u64, *mut c_void) -> *const c_char = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    let c = CString::new("UTF8String").unwrap();
    let p = f(o, unsafe { sel_registerName(c.as_ptr()) });
    if p.is_null() {
        return vec![];
    }
    unsafe { CStr::from_ptr(p) }.to_bytes().to_vec()
}

fn fmt_kinds(s: &[u8]) -> Vec<bool> {
    let mut out = vec![];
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

const RECT: &str = "{CGRect={CGPoint=dd}{CGSize=dd}}";
const PT: &str = "{CGPoint=dd}";
const SZ: &str = "{CGSize=dd}";

/// C functions that pass or return CG/NS geometry by value (no runtime type info exists
/// for C functions, so their signatures are listed). Encodings use R/P/S for CGRect,
/// CGPoint and CGSize.
const CSIGS: &[(&str, &str)] = &[
    ("NSRectFill", "vR"), ("NSFrameRect", "vR"), ("NSEraseRect", "vR"), ("NSRectClip", "vR"),
    ("NSRectFillUsingOperation", "vRQ"), ("NSFrameRectWithWidth", "vRd"),
    ("NSInsetRect", "RRdd"), ("NSOffsetRect", "RRdd"), ("NSIntegralRect", "RR"), ("NSIntegralRectWithOptions", "RRQ"),
    ("NSUnionRect", "RRR"), ("NSIntersectionRect", "RRR"), ("NSContainsRect", "CRR"), ("NSIntersectsRect", "CRR"),
    ("NSEqualRects", "CRR"), ("NSIsEmptyRect", "CR"), ("NSPointInRect", "CPR"), ("NSMouseInRect", "CPRC"),
    ("NSEqualPoints", "CPP"), ("NSEqualSizes", "CSS"), ("NSDivideRect", "vR^R^RdQ"),
    ("NSStringFromRect", "@R"), ("NSStringFromPoint", "@P"), ("NSStringFromSize", "@S"),
    ("NSRectFromString", "R@"), ("NSPointFromString", "P@"), ("NSSizeFromString", "S@"),
    ("NSDrawWindowBackground", "vR"), ("NSDrawButton", "vRR"), ("NSDrawGrayBezel", "vRR"),
    ("CGRectInset", "RRdd"), ("CGRectOffset", "RRdd"), ("CGRectIntegral", "RR"), ("CGRectStandardize", "RR"),
    ("CGRectUnion", "RRR"), ("CGRectIntersection", "RRR"), ("CGRectContainsRect", "CRR"),
    ("CGRectIntersectsRect", "CRR"), ("CGRectContainsPoint", "CRP"), ("CGRectEqualToRect", "CRR"),
    ("CGRectIsEmpty", "CR"), ("CGRectIsNull", "CR"), ("CGRectIsInfinite", "CR"), ("CGRectDivide", "vR^R^RdI"),
    ("CGRectGetMinX", "dR"), ("CGRectGetMidX", "dR"), ("CGRectGetMaxX", "dR"), ("CGRectGetMinY", "dR"),
    ("CGRectGetMidY", "dR"), ("CGRectGetMaxY", "dR"), ("CGRectGetWidth", "dR"), ("CGRectGetHeight", "dR"),
    ("CGRectApplyAffineTransform", "RR{CGAffineTransform=dddddd}"), ("CGRectCreateDictionaryRepresentation", "^vR"),
    ("CGPointEqualToPoint", "CPP"), ("CGSizeEqualToSize", "CSS"),
    ("CGContextFillRect", "v^vR"), ("CGContextStrokeRect", "v^vR"), ("CGContextClearRect", "v^vR"),
    ("CGContextClipToRect", "v^vR"), ("CGContextAddRect", "v^vR"), ("CGContextAddEllipseInRect", "v^vR"),
    ("CGContextFillEllipseInRect", "v^vR"), ("CGContextStrokeRectWithWidth", "v^vRd"),
    ("CGContextDrawImage", "v^vR^v"), ("CGContextGetClipBoundingBox", "R^v"), ("CGContextBeginTransparencyLayerWithRect", "v^vR^v"),
    ("CGPathAddRect", "v^v^vR"), ("CGPathAddEllipseInRect", "v^v^vR"), ("CGPathCreateWithRect", "^vR^v"),
    ("CGPathCreateWithEllipseInRect", "^vR^v"), ("CGPathCreateWithRoundedRect", "^vRdd^v"),
    ("CGPathAddRoundedRect", "v^v^vRdd"), ("CGPathGetBoundingBox", "R^v"), ("CGPathGetPathBoundingBox", "R^v"),
    ("CGPathContainsPoint", "C^v^vPC"), ("CGImageCreateWithImageInRect", "^v^vR"),
    ("CGDisplayBounds", "RI"), ("CGRectMakeWithDictionaryRepresentation", "C^v^R"),
    // audit_token_t (K, 32 bytes) by value: a pointer in a register on arm64, a copy on the
    // stack on x86_64. osinstallersetupd checks its XPC clients with these.
    ("audit_token_to_au32", "vK^I^I^I^I^I^i^i^v"), ("audit_token_to_auid", "IK"), ("audit_token_to_euid", "IK"),
    ("audit_token_to_egid", "IK"), ("audit_token_to_ruid", "IK"), ("audit_token_to_rgid", "IK"),
    ("audit_token_to_pid", "iK"), ("audit_token_to_asid", "iK"), ("audit_token_to_pidversion", "iK"),
    ("SecTaskCreateWithAuditToken", "^v^vK"),
    // libquarantine responsibility calls in osinstallersetupd (argument use read from its arm64 code).
    ("responsibility_get_responsible_audit_token_for_audit_token", "iK^K^v^v"),
    ("responsibility_set_audittoken_responsible_for_caller", "iK"),
];

fn csig(name: &str) -> Option<(abi::Ty, Vec<abi::Ty>)> {
    let s = CSIGS.iter().find(|(n, _)| *n == name)?.1;
    let enc = s.replace('R', RECT).replace('P', PT).replace('S', SZ).replace('K', "{audit_token_t=[8I]}");
    abi::parse_sig(enc.as_bytes())
}

/// Typed guest -> native call. Returns false when the signature needs nothing special
/// (the caller then uses the generic register copy).
fn typed_call(f: u64, name: &str, ctx: &mut Ctx) -> bool {
    let is_super = name == "objc_msgSendSuper2";
    let sig = if name == "objc_msgSend" || is_super {
        let (recv, cls) = if is_super {
            let sup = ctx.x[0];
            if sup == 0 {
                return false;
            }
            unsafe { (*(sup as *const u64), Some(*((sup + 8) as *const u64))) }
        } else {
            (ctx.x[0], None)
        };
        if recv == 0 && !is_super {
            // Message to nil: zero every return register an arm64 caller might read.
            ctx.x[0] = 0;
            ctx.x[1] = 0;
            for k in 0..4 {
                ctx.q[k] = [0; 16];
            }
            return true;
        }
        match abi::method_types(recv, ctx.x[1], cls) {
            Some(e) => match abi::parse_sig(&e) {
                Some(s) => s,
                None => return false,
            },
            None => return false,
        }
    } else {
        match csig(name) {
            Some(s) => s,
            None => return false,
        }
    };
    let (ret, args) = sig;
    if !abi::needs_marshal(&ret, &args) {
        return false;
    }
    let vals: Vec<Vec<u8>> = {
        let mut ain = abi::ArmIn { ctx, ngrn: 0, nsrn: 0, stack: ctx.x[31], off: 0 };
        args.iter().map(|t| ain.read(t)).collect()
    };
    let mem_ret = abi::x86_ret_memory(&ret);
    let mut tmp = vec![0u8; ret.size() + 16];
    let hidden = if !mem_ret {
        0
    } else if abi::arm_ret_indirect(&ret) {
        ctx.x[8]
    } else {
        tmp.as_mut_ptr() as u64
    };
    let mut out = abi::X86Out::new();
    if mem_ret {
        out.gpr.push(hidden);
    }
    for (t, v) in args.iter().zip(&vals) {
        out.put(t, v);
    }
    let func = if mem_ret && (name == "objc_msgSend" || is_super) {
        let n = if is_super { "objc_msgSendSuper2_stret\0" } else { "objc_msgSend_stret\0" };
        unsafe { dlsym(-2isize as *mut c_void, n.as_ptr() as *const c_char) as u64 }
    } else {
        f
    };
    let mut ia = [0u64; 6];
    ia[..out.gpr.len()].copy_from_slice(&out.gpr);
    let mut fa = [0u64; 8];
    fa[..out.sse.len()].copy_from_slice(&out.sse);
    if std::env::var_os("ANX_TRACE").is_some() {
        eprintln!("anxrun: typed call {} {:x} ret {:?} args {} mem_ret {}", name, func, ret, args.len(), mem_ret);
    }
    let mut r = [0u64; 4];
    rt::unlock();
    unsafe { anx_call(func, ia.as_ptr(), fa.as_ptr(), out.stack.as_ptr(), out.stack.len() as u64, r.as_mut_ptr()) };
    rt::lock();
    if mem_ret {
        if !abi::arm_ret_indirect(&ret) {
            let b = unsafe { std::slice::from_raw_parts(hidden as *const u8, ret.size()) }.to_vec();
            abi::arm_set_ret(ctx, &ret, &b);
        }
    } else {
        let b = abi::x86_get_ret(&ret, r[0], r[1], r[2], r[3]);
        abi::arm_set_ret(ctx, &ret, &b);
    }
    true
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
    rt::note_call(&name, ctx);
    if name.trim_start_matches('_') == "chkstk_darwin" {
        return;
    }
    for k in 0..8 {
        fa[k] = u64::from_le_bytes(ctx.q[k][..8].try_into().unwrap());
    }
    if name == "SMJobSubmit" {
        ctx.x[1] = bundle::rewrite_job(ctx.x[1] as *mut c_void) as u64;
    }
    // ANX_DENY=f1,f2: refuse these native calls (return 0). For test runs on a real Mac,
    // where the installer would otherwise submit its launchd helper (SMJobSubmit).
    if let Ok(deny) = std::env::var("ANX_DENY") {
        let bn = name.split('$').next().unwrap_or("");
        if !bn.is_empty() && deny.split(',').any(|d| d == bn) {
            eprintln!("anxrun: denied {}", bn);
            ctx.x[0] = 0;
            return;
        }
    }
    // ANX_FAKE=f1,f2: skip these native calls but report success (return 1), so a test run
    // can follow the path after e.g. SMJobSubmit without touching launchd.
    if let Ok(fake) = std::env::var("ANX_FAKE") {
        let bn = name.split('$').next().unwrap_or("");
        if !bn.is_empty() && fake.split(',').any(|d| d == bn) {
            eprintln!("anxrun: faked {}", bn);
            ctx.x[0] = 1;
            return;
        }
    }
    if (name == "__stack_chk_fail" || name == "abort") && std::env::var_os("ANX_RING").is_some() {
        rt::dump_ring();
    }
    {
        let bn = name.split('$').next().unwrap_or("");
        if msg_variadic(if bn.starts_with("objc_msgSend") { ctx.x[1] } else { 0 }).is_none() && typed_call(f, bn, ctx) {
            return;
        }
    }
    let base_name = name.split('$').next().unwrap_or("").to_string();
    let spec = VARIADIC.iter().find(|(n, _, _)| *n == base_name).map(|&(_, n, v)| (n, v)).or_else(|| {
        if base_name == "objc_msgSend" || base_name == "objc_msgSendSuper2" {
            msg_variadic(ctx.x[1])
        } else {
            None
        }
    });
    if let Some((nfixed, va)) = spec {
        let slot = |k: usize| unsafe { *((sp + 8 * k as u64) as *const u64) };
        // true = floating point, one entry per variadic argument
        let kinds: Vec<bool> = match va {
            Va::CFmt(i) => {
                let p = ctx.x[i] as *const c_char;
                if p.is_null() { vec![] } else { fmt_kinds(unsafe { CStr::from_ptr(p) }.to_bytes()) }
            }
            Va::ObjFmt(i) => fmt_kinds(&objstr(ctx.x[i])),
            Va::Ints(n) => vec![false; n],
            Va::Nil => {
                let mut n = 0;
                while slot(n) != 0 && n < 4096 {
                    n += 1;
                }
                vec![false; n + 1]
            }
        };
        let mut gpr = [0u64; 6];
        for k in 0..nfixed.min(6) {
            gpr[k] = ctx.x[k];
        }
        for k in 6..nfixed.min(8) {
            stk.push(ctx.x[k]);
        }
        let mut gi = nfixed.min(6);
        let mut fi = 0;
        for (k, &isf) in kinds.iter().enumerate() {
            let v = slot(k);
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
    let valist = VALIST.iter().find(|(n, _)| *n == base_name).map(|&(_, i)| i).or_else(|| {
        if base_name == "objc_msgSend" || base_name == "objc_msgSendSuper2" {
            msg_valist(ctx.x[1])
        } else {
            None
        }
    });
    let _va_keep;
    if let Some(i) = valist {
        let va = Box::new(X86VaList { gp_offset: 48, fp_offset: 176, overflow_arg_area: ctx.x[i], reg_save_area: 0 });
        let p = &*va as *const X86VaList as u64;
        if i < 6 {
            ia[i] = p;
        } else if i - 6 < stk.len() {
            stk[i - 6] = p;
        }
        _va_keep = Some(va);
    } else {
        _va_keep = None;
    }
    let mut out = [0u64; 4];
    if std::env::var_os("ANX_TRACE").is_some() {
        let sel = if name.starts_with("objc_msgSend") && ia[1] > 0x1000 {
            format!(" [{}]", unsafe { CStr::from_ptr(sel_getName(ia[1] as *mut c_void)) }.to_string_lossy())
        } else {
            String::new()
        };
        eprintln!("anxrun: call {}{} {:x}({:x}, {:x}, {:x})", name, sel, f, ia[0], ia[1], ia[2]);
    }
    rt::unlock();
    // ANX_TRACE: show the errors and alert texts the app reports (the screen may be hard to
    // read in the VM). Done unlocked: -description may call back into guest code.
    if std::env::var_os("ANX_TRACE").is_some() && name.starts_with("objc_msgSend") && ia[1] > 0x1000 && ia[2] > 0x1000 {
        let s = unsafe { CStr::from_ptr(sel_getName(ia[1] as *mut c_void)) }.to_string_lossy().into_owned();
        const NOTE: &[&str] = &["alertWithError:", "presentError:", "handleError:", "setLastError:", "setMessageText:", "setInformativeText:"];
        if NOTE.contains(&s.as_str()) {
            eprintln!("anxrun: note {} {}", s, unsafe { objc::describe(ia[2]) });
        }
    }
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
    spoof::install();
    autoclick::arm();
    let mut g = Guest { images: vec![] };
    let exe = std::fs::canonicalize(&args[1]).unwrap().to_string_lossy().into_owned();
    // CoreFoundation takes the main bundle from CFProcessPath when it is set, so a guest
    // app's executable (not anxrun's) decides +[NSBundle mainBundle]. Set it before
    // anything can initialize CF.
    if std::env::var_os("ANX_TRACE").is_some() {
        // LOG_PERROR: guest syslog() output is copied to stderr.
        extern "C" {
            fn openlog(ident: *const c_char, opt: c_int, fac: c_int);
        }
        unsafe { openlog(std::ptr::null(), 0x20, 8) };
    }
    if std::env::var_os("CFProcessPath").is_none() {
        std::env::set_var("CFProcessPath", &exe);
    }
    let mut ld = loader::Loader::new(&exe);
    let idx = ld.load(&exe, &mut g);
    // Foundation is bound now; check the main bundle before any guest code runs.
    bundle::ensure_main_bundle(&exe, &args);
    let entry = ld.images[idx].entry;
    let stack_len = 8usize << 20;
    let stack = unsafe { mmap(std::ptr::null_mut(), stack_len, PROT_RW, MAP_PRIVATE_ANON, -1, 0) } as u64;
    let mut sp = stack + stack_len as u64 - 4096;
    let cargs: Vec<CString> = args[1..].iter().map(|a| CString::new(a.as_str()).unwrap()).collect();
    let mut argv: Vec<u64> = cargs.iter().map(|c| c.as_ptr() as u64).collect();
    argv.push(0);
    let envp = [0u64];
    let apple = [0u64];
    sp &= !15;
    let mut cfg = anathema_xlat::trans::Config::new(anathema_xlat::trans::MemModel::Identity);
    // Apple's arm64 code is built with the machine outliner: an OUTLINED_FUNCTION can do
    // the `cmp` of a stack-canary check and `ret`, with the caller's `b.ne` after the bl.
    // Keep NZCV across calls and returns.
    cfg.indirect_flags_dead = false;
    unsafe { rt::GUEST = Some(g) };
    bundle::install(ld, &exe);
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
