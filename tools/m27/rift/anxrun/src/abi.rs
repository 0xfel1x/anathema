//! Signature-driven argument marshalling between arm64 (Apple AAPCS64) and x86_64 (SysV).
//!
//! The generic bridge in main.rs copies x0..x7 to the x86 integer registers and v0..v7 to
//! xmm0..xmm7, which is right for integer, pointer and scalar FP arguments. Structs passed
//! or returned by value differ between the two ABIs:
//!   - arm64 returns structs over 16 bytes through memory at x8; x86_64 through a hidden
//!     first argument (rdi), with objc_msgSend_stret for messages.
//!   - arm64 passes homogeneous float aggregates (CGPoint, CGSize, CGRect, NSEdgeInsets)
//!     in consecutive v registers, CGRect included; x86_64 passes anything over 16 bytes
//!     in memory on the stack and returns it through the hidden pointer.
//!   - arm64 passes other structs over 16 bytes by reference; x86_64 copies them onto
//!     the stack.
//! When the signature is known (Objective-C type encodings from the runtime, or from the
//! guest's own method lists for calls into guest code) these functions do the full mapping.

use anathema_xlat::run::Ctx;
use std::ffi::CStr;
use std::os::raw::{c_char, c_void};

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Void,
    /// integer or pointer: size in bytes, signed
    Int(usize, bool),
    F32,
    F64,
    /// fields in order
    Struct(Vec<Ty>),
    Array(Box<Ty>, usize),
    /// union or anything else known only by size and alignment (passed as integers)
    Blob(usize, usize),
}

impl Ty {
    pub fn size(&self) -> usize {
        match self {
            Ty::Void => 0,
            Ty::Int(n, _) => *n,
            Ty::F32 => 4,
            Ty::F64 => 8,
            Ty::Array(t, n) => t.size() * n,
            Ty::Blob(n, _) => *n,
            Ty::Struct(f) => {
                let mut off = 0;
                for t in f {
                    off = align(off, t.align()) + t.size();
                }
                align(off, self.align())
            }
        }
    }
    pub fn align(&self) -> usize {
        match self {
            Ty::Void => 1,
            Ty::Int(n, _) => *n,
            Ty::F32 => 4,
            Ty::F64 => 8,
            Ty::Array(t, _) => t.align(),
            Ty::Blob(_, a) => *a,
            Ty::Struct(f) => f.iter().map(|t| t.align()).max().unwrap_or(1),
        }
    }
    fn is_agg(&self) -> bool {
        matches!(self, Ty::Struct(_) | Ty::Array(..) | Ty::Blob(..))
    }
}

fn align(x: usize, a: usize) -> usize {
    (x + a - 1) & !(a - 1)
}

/// Scalar leaves of a type with their byte offsets.
fn leaves(t: &Ty, base: usize, out: &mut Vec<(usize, Ty)>) {
    match t {
        Ty::Struct(f) => {
            let mut off = 0;
            for x in f {
                off = align(off, x.align());
                leaves(x, base + off, out);
                off += x.size();
            }
        }
        Ty::Array(e, n) => {
            for k in 0..*n {
                leaves(e, base + k * e.size(), out);
            }
        }
        Ty::Blob(n, _) => {
            for k in 0..(n + 7) / 8 {
                out.push((base + k * 8, Ty::Int(8.min(n - k * 8), false)));
            }
        }
        Ty::Void => {}
        _ => out.push((base, t.clone())),
    }
}

/// Homogeneous floating-point aggregate: (element is f64, count 1..=4).
fn hfa(t: &Ty) -> Option<(bool, usize)> {
    if !t.is_agg() {
        return None;
    }
    let mut l = vec![];
    leaves(t, 0, &mut l);
    if l.is_empty() || l.len() > 4 {
        return None;
    }
    let first = l[0].1.clone();
    if !(first == Ty::F32 || first == Ty::F64) || l.iter().any(|(_, x)| *x != first) {
        return None;
    }
    let esz = if first == Ty::F64 { 8 } else { 4 };
    if t.size() != esz * l.len() {
        return None;
    }
    Some((first == Ty::F64, l.len()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cls {
    Int,
    Sse,
}

/// x86_64 SysV classification of an aggregate: per-eightbyte classes, or None = MEMORY.
fn classify(t: &Ty) -> Option<Vec<Cls>> {
    let size = t.size();
    if size > 16 || size == 0 {
        return None;
    }
    let mut l = vec![];
    leaves(t, 0, &mut l);
    let n = (size + 7) / 8;
    let mut c = vec![None; n];
    for (off, x) in &l {
        if off % x.align() != 0 {
            return None;
        }
        let k = off / 8;
        let this = if matches!(x, Ty::F32 | Ty::F64) { Cls::Sse } else { Cls::Int };
        c[k] = Some(match (c[k], this) {
            (Some(Cls::Int), _) | (_, Cls::Int) => Cls::Int,
            _ => Cls::Sse,
        });
    }
    Some(c.into_iter().map(|x| x.unwrap_or(Cls::Sse)).collect())
}

// ---------------------------------------------------------------- type encodings

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn peek(&self) -> u8 {
        *self.s.get(self.i).unwrap_or(&0)
    }
    fn skip_digits(&mut self) {
        while self.peek() == b'-' || self.peek().is_ascii_digit() {
            self.i += 1;
        }
    }
    fn num(&mut self) -> usize {
        let mut n = 0;
        while self.peek().is_ascii_digit() {
            n = n * 10 + (self.peek() - b'0') as usize;
            self.i += 1;
        }
        n
    }
    fn ty(&mut self) -> Option<Ty> {
        while b"rnNoORVA+j".contains(&self.peek()) && self.peek() != 0 {
            self.i += 1;
        }
        let c = self.peek();
        self.i += 1;
        Some(match c {
            b'v' => Ty::Void,
            b'c' => Ty::Int(1, true),
            b'C' | b'B' => Ty::Int(1, false),
            b's' => Ty::Int(2, true),
            b'S' => Ty::Int(2, false),
            b'i' | b'l' => Ty::Int(4, true),
            b'I' | b'L' => Ty::Int(4, false),
            b'q' => Ty::Int(8, true),
            b'Q' => Ty::Int(8, false),
            b'f' => Ty::F32,
            b'd' | b'D' => Ty::F64,
            b'*' | b'#' | b':' | b'%' => Ty::Int(8, false),
            b'?' => Ty::Int(8, false),
            b'@' => {
                if self.peek() == b'?' {
                    self.i += 1;
                } else if self.peek() == b'"' {
                    self.i += 1;
                    while self.peek() != b'"' && self.peek() != 0 {
                        self.i += 1;
                    }
                    self.i += 1;
                }
                Ty::Int(8, false)
            }
            b'^' => {
                self.ty()?;
                Ty::Int(8, false)
            }
            b'b' => {
                let n = self.num();
                Ty::Int(((n + 7) / 8).next_power_of_two().max(1), false)
            }
            b'[' => {
                let n = self.num();
                let e = self.ty()?;
                if self.peek() != b']' {
                    return None;
                }
                self.i += 1;
                Ty::Array(Box::new(e), n)
            }
            b'{' | b'(' => {
                let close = if c == b'{' { b'}' } else { b')' };
                while self.peek() != b'=' && self.peek() != close {
                    if self.peek() == 0 {
                        return None;
                    }
                    self.i += 1;
                }
                if self.peek() == close {
                    // opaque: no field list, cannot be passed by value here
                    return None;
                }
                self.i += 1;
                let mut f = vec![];
                while self.peek() != close {
                    if self.peek() == 0 {
                        return None;
                    }
                    if self.peek() == b'"' {
                        self.i += 1;
                        while self.peek() != b'"' && self.peek() != 0 {
                            self.i += 1;
                        }
                        self.i += 1;
                        continue;
                    }
                    f.push(self.ty()?);
                }
                self.i += 1;
                if c == b'{' {
                    Ty::Struct(f)
                } else {
                    let sz = f.iter().map(|t| t.size()).max().unwrap_or(0);
                    let al = f.iter().map(|t| t.align()).max().unwrap_or(1);
                    Ty::Blob(align(sz, al), al)
                }
            }
            _ => return None,
        })
    }
}

/// Parse a method or function type encoding into (return type, argument types).
pub fn parse_sig(enc: &[u8]) -> Option<(Ty, Vec<Ty>)> {
    let mut p = P { s: enc, i: 0 };
    let ret = p.ty()?;
    p.skip_digits();
    let mut args = vec![];
    while p.peek() != 0 {
        args.push(p.ty()?);
        p.skip_digits();
    }
    Some((ret, args))
}

/// True if a signature has anything the generic register copy gets wrong.
pub fn needs_marshal(ret: &Ty, args: &[Ty]) -> bool {
    ret.is_agg() || args.iter().any(|a| a.is_agg()) || args.len() > 8
}

// ---------------------------------------------------------------- arm64 side

fn q_get(ctx: &Ctx, r: usize, n: usize) -> Vec<u8> {
    ctx.q[r][..n].to_vec()
}
fn q_set(ctx: &mut Ctx, r: usize, b: &[u8]) {
    ctx.q[r] = [0; 16];
    ctx.q[r][..b.len()].copy_from_slice(b);
}

unsafe fn mem(a: u64, n: usize) -> Vec<u8> {
    std::slice::from_raw_parts(a as *const u8, n).to_vec()
}

/// Reads arguments the way an arm64 callee sees them.
pub struct ArmIn<'a> {
    pub ctx: &'a Ctx,
    pub ngrn: usize,
    pub nsrn: usize,
    pub stack: u64,
    pub off: usize,
}

impl<'a> ArmIn<'a> {
    fn stk(&mut self, n: usize, al: usize) -> Vec<u8> {
        self.off = align(self.off, al);
        let v = unsafe { mem(self.stack + self.off as u64, n) };
        self.off += n;
        v
    }
    fn gpr(&mut self) -> Option<u64> {
        if self.ngrn < 8 {
            self.ngrn += 1;
            Some(self.ctx.x[self.ngrn - 1])
        } else {
            None
        }
    }
    pub fn read(&mut self, t: &Ty) -> Vec<u8> {
        let size = t.size();
        match t {
            Ty::Int(n, _) => match self.gpr() {
                Some(v) => v.to_le_bytes()[..*n].to_vec(),
                None => self.stk(*n, *n),
            },
            Ty::F32 | Ty::F64 => {
                if self.nsrn < 8 {
                    self.nsrn += 1;
                    q_get(self.ctx, self.nsrn - 1, size)
                } else {
                    self.stk(size, size)
                }
            }
            _ if hfa(t).is_some() => {
                let (dbl, n) = hfa(t).unwrap();
                let esz = if dbl { 8 } else { 4 };
                if self.nsrn + n <= 8 {
                    let mut v = vec![];
                    for k in 0..n {
                        v.extend(q_get(self.ctx, self.nsrn + k, esz));
                    }
                    self.nsrn += n;
                    v
                } else {
                    self.nsrn = 8;
                    self.stk(size, t.align().max(8))
                }
            }
            _ if size > 16 => {
                let p = match self.gpr() {
                    Some(p) => p,
                    None => u64::from_le_bytes(self.stk(8, 8).try_into().unwrap()),
                };
                unsafe { mem(p, size) }
            }
            _ => {
                let n = (size + 7) / 8;
                if self.ngrn + n <= 8 {
                    let mut v = vec![];
                    for k in 0..n {
                        v.extend(self.ctx.x[self.ngrn + k].to_le_bytes());
                    }
                    self.ngrn += n;
                    v.truncate(size);
                    v
                } else {
                    self.ngrn = 8;
                    self.stk(size, t.align().max(8))
                }
            }
        }
    }
}

/// Places arguments where an arm64 callee expects them. Stack arguments and by-reference
/// copies are built in `stack` / `copies`, then laid out below the guest sp by `finish`.
pub struct ArmOut {
    pub x: Vec<(usize, u64)>,
    pub v: Vec<(usize, Vec<u8>)>,
    ngrn: usize,
    nsrn: usize,
    stack: Vec<u8>,
    /// (index into x or stack offset, bytes) of structs passed by reference
    refs: Vec<(RefAt, Vec<u8>)>,
}

enum RefAt {
    Reg(usize),
    Stack(usize),
}

impl ArmOut {
    pub fn new() -> ArmOut {
        ArmOut { x: vec![], v: vec![], ngrn: 0, nsrn: 0, stack: vec![], refs: vec![] }
    }
    fn stk(&mut self, b: &[u8], al: usize) -> usize {
        let off = align(self.stack.len(), al);
        self.stack.resize(off, 0);
        self.stack.extend(b);
        off
    }
    fn gpr(&mut self, v: u64) -> bool {
        if self.ngrn < 8 {
            self.x.push((self.ngrn, v));
            self.ngrn += 1;
            true
        } else {
            false
        }
    }
    pub fn put(&mut self, t: &Ty, b: &[u8]) {
        let size = t.size();
        match t {
            Ty::Int(n, signed) => {
                let mut w = [0u8; 8];
                w[..*n].copy_from_slice(&b[..*n]);
                let mut v = u64::from_le_bytes(w);
                if *signed && *n < 8 {
                    let sh = 64 - 8 * *n as u32;
                    v = (((v << sh) as i64) >> sh) as u64;
                }
                if !self.gpr(v) {
                    self.stk(&b[..*n], *n);
                }
            }
            Ty::F32 | Ty::F64 => {
                if self.nsrn < 8 {
                    self.v.push((self.nsrn, b[..size].to_vec()));
                    self.nsrn += 1;
                } else {
                    self.stk(&b[..size], size);
                }
            }
            _ if hfa(t).is_some() => {
                let (dbl, n) = hfa(t).unwrap();
                let esz = if dbl { 8 } else { 4 };
                if self.nsrn + n <= 8 {
                    for k in 0..n {
                        self.v.push((self.nsrn + k, b[k * esz..(k + 1) * esz].to_vec()));
                    }
                    self.nsrn += n;
                } else {
                    self.nsrn = 8;
                    self.stk(&b[..size], t.align().max(8));
                }
            }
            _ if size > 16 => {
                if self.ngrn < 8 {
                    self.refs.push((RefAt::Reg(self.ngrn), b[..size].to_vec()));
                    self.gpr(0);
                } else {
                    let off = self.stk(&[0; 8], 8);
                    self.refs.push((RefAt::Stack(off), b[..size].to_vec()));
                }
            }
            _ => {
                let n = (size + 7) / 8;
                let mut w = b[..size].to_vec();
                w.resize(n * 8, 0);
                if self.ngrn + n <= 8 {
                    for k in 0..n {
                        let v = u64::from_le_bytes(w[k * 8..k * 8 + 8].try_into().unwrap());
                        self.gpr(v);
                    }
                } else {
                    self.ngrn = 8;
                    self.stk(&w[..size], t.align().max(8));
                }
            }
        }
    }
    /// Write registers into ctx and the stack image below `sp`; returns the new sp.
    pub fn finish(mut self, ctx: &mut Ctx, sp: u64) -> u64 {
        let mut copies = vec![];
        let mut total = align(self.stack.len(), 16);
        for (_, b) in &self.refs {
            copies.push(total);
            total = align(total + b.len(), 16);
        }
        let base = (sp - total as u64) & !15;
        for (k, (at, b)) in self.refs.iter().enumerate() {
            let p = base + copies[k] as u64;
            unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p as *mut u8, b.len()) };
            match at {
                RefAt::Reg(r) => {
                    for e in self.x.iter_mut() {
                        if e.0 == *r {
                            e.1 = p;
                        }
                    }
                }
                RefAt::Stack(off) => self.stack[*off..*off + 8].copy_from_slice(&p.to_le_bytes()),
            }
        }
        unsafe { std::ptr::copy_nonoverlapping(self.stack.as_ptr(), base as *mut u8, self.stack.len()) };
        for (r, v) in &self.x {
            ctx.x[*r] = *v;
        }
        for (r, b) in &self.v {
            q_set(ctx, *r, b);
        }
        base
    }
}

/// How an arm64 function returns `t`: write it into ctx.
pub fn arm_set_ret(ctx: &mut Ctx, t: &Ty, b: &[u8]) {
    match t {
        Ty::Void => {}
        Ty::Int(..) => {
            let mut w = [0u8; 8];
            w[..b.len().min(8)].copy_from_slice(&b[..b.len().min(8)]);
            ctx.x[0] = u64::from_le_bytes(w);
        }
        Ty::F32 | Ty::F64 => q_set(ctx, 0, &b[..t.size()]),
        _ => {
            if let Some((dbl, n)) = hfa(t) {
                let esz = if dbl { 8 } else { 4 };
                for k in 0..n {
                    q_set(ctx, k, &b[k * esz..(k + 1) * esz]);
                }
            } else if t.size() <= 16 {
                let mut w = b.to_vec();
                w.resize(16, 0);
                ctx.x[0] = u64::from_le_bytes(w[..8].try_into().unwrap());
                ctx.x[1] = u64::from_le_bytes(w[8..16].try_into().unwrap());
            } else {
                unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), ctx.x[8] as *mut u8, b.len()) };
            }
        }
    }
}

/// Read an arm64 return value of `t` from ctx.
pub fn arm_get_ret(ctx: &Ctx, t: &Ty) -> Vec<u8> {
    match t {
        Ty::Void => vec![],
        Ty::Int(n, _) => ctx.x[0].to_le_bytes()[..*n].to_vec(),
        Ty::F32 | Ty::F64 => q_get(ctx, 0, t.size()),
        _ => {
            if let Some((dbl, n)) = hfa(t) {
                let esz = if dbl { 8 } else { 4 };
                (0..n).flat_map(|k| q_get(ctx, k, esz)).collect()
            } else if t.size() <= 16 {
                let mut v = ctx.x[0].to_le_bytes().to_vec();
                v.extend(ctx.x[1].to_le_bytes());
                v.truncate(t.size());
                v
            } else {
                // returned through memory: the caller kept the pointer it passed in x8
                vec![]
            }
        }
    }
}

/// True when an arm64 function returns `t` through memory at x8.
pub fn arm_ret_indirect(t: &Ty) -> bool {
    t.is_agg() && hfa(t).is_none() && t.size() > 16
}

// ---------------------------------------------------------------- x86_64 side

/// x86_64 argument registers and stack being built for a call.
pub struct X86Out {
    pub gpr: Vec<u64>,
    pub sse: Vec<u64>,
    pub stack: Vec<u64>,
}

fn words(b: &[u8]) -> Vec<u64> {
    let mut w = b.to_vec();
    w.resize(align(b.len().max(1), 8), 0);
    w.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()
}

impl X86Out {
    pub fn new() -> X86Out {
        X86Out { gpr: vec![], sse: vec![], stack: vec![] }
    }
    pub fn put(&mut self, t: &Ty, b: &[u8]) {
        match t {
            Ty::Int(n, signed) => {
                let mut w = [0u8; 8];
                w[..*n].copy_from_slice(&b[..*n]);
                let mut v = u64::from_le_bytes(w);
                if *signed && *n < 8 {
                    let sh = 64 - 8 * *n as u32;
                    v = (((v << sh) as i64) >> sh) as u64;
                }
                if self.gpr.len() < 6 {
                    self.gpr.push(v)
                } else {
                    self.stack.push(v)
                }
            }
            Ty::F32 | Ty::F64 => {
                let v = words(&b[..t.size()])[0];
                if self.sse.len() < 8 {
                    self.sse.push(v)
                } else {
                    self.stack.push(v)
                }
            }
            _ => {
                let w = words(&b[..t.size()]);
                match classify(t) {
                    Some(c) => {
                        let ni = c.iter().filter(|x| **x == Cls::Int).count();
                        let ns = c.len() - ni;
                        if self.gpr.len() + ni <= 6 && self.sse.len() + ns <= 8 {
                            for (k, cl) in c.iter().enumerate() {
                                if *cl == Cls::Int {
                                    self.gpr.push(w[k])
                                } else {
                                    self.sse.push(w[k])
                                }
                            }
                        } else {
                            self.stack.extend(w);
                        }
                    }
                    None => self.stack.extend(w),
                }
            }
        }
    }
}

/// How x86_64 returns `t`: None = memory through the hidden pointer, else per-eightbyte classes.
fn x86_ret_classes(t: &Ty) -> Option<Vec<Cls>> {
    match t {
        Ty::Void => Some(vec![]),
        Ty::Int(..) => Some(vec![Cls::Int]),
        Ty::F32 | Ty::F64 => Some(vec![Cls::Sse]),
        _ => classify(t),
    }
}

pub fn x86_ret_memory(t: &Ty) -> bool {
    x86_ret_classes(t).is_none()
}

/// Reassemble an x86 register return (rax, rdx, xmm0, xmm1) into the bytes of `t`.
pub fn x86_get_ret(t: &Ty, rax: u64, rdx: u64, x0: u64, x1: u64) -> Vec<u8> {
    let c = x86_ret_classes(t).unwrap_or_default();
    let (mut gi, mut si) = (0, 0);
    let mut out = vec![];
    for cl in c {
        let v = if cl == Cls::Int {
            gi += 1;
            [rax, rdx][gi - 1]
        } else {
            si += 1;
            [x0, x1][si - 1]
        };
        out.extend(v.to_le_bytes());
    }
    out.truncate(t.size());
    out
}

/// Split the bytes of `t` into the x86 return registers (rax, rdx, xmm0, xmm1).
pub fn x86_set_ret(t: &Ty, b: &[u8]) -> [u64; 4] {
    let mut r = [0u64; 4];
    let c = x86_ret_classes(t).unwrap_or_default();
    let w = words(b);
    let (mut gi, mut si) = (0, 0);
    for (k, cl) in c.iter().enumerate() {
        if *cl == Cls::Int {
            r[gi] = w[k];
            gi += 1;
        } else {
            r[2 + si] = w[k];
            si += 1;
        }
    }
    r
}

/// Reads arguments the way an x86_64 callee sees them.
pub struct X86In {
    pub gpr: [u64; 6],
    pub sse: [u64; 8],
    pub stack: u64,
    pub gi: usize,
    pub si: usize,
    pub off: u64,
}

impl X86In {
    fn stk(&mut self, n: usize) -> Vec<u8> {
        let v = unsafe { mem(self.stack + self.off, n) };
        self.off += align(n, 8) as u64;
        v
    }
    pub fn read(&mut self, t: &Ty) -> Vec<u8> {
        let size = t.size();
        match t {
            Ty::Int(n, _) => {
                if self.gi < 6 {
                    self.gi += 1;
                    self.gpr[self.gi - 1].to_le_bytes()[..*n].to_vec()
                } else {
                    self.stk(8)[..*n].to_vec()
                }
            }
            Ty::F32 | Ty::F64 => {
                if self.si < 8 {
                    self.si += 1;
                    self.sse[self.si - 1].to_le_bytes()[..size].to_vec()
                } else {
                    self.stk(8)[..size].to_vec()
                }
            }
            _ => match classify(t) {
                Some(c) => {
                    let ni = c.iter().filter(|x| **x == Cls::Int).count();
                    let ns = c.len() - ni;
                    if self.gi + ni <= 6 && self.si + ns <= 8 {
                        let mut v = vec![];
                        for cl in c {
                            if cl == Cls::Int {
                                v.extend(self.gpr[self.gi].to_le_bytes());
                                self.gi += 1;
                            } else {
                                v.extend(self.sse[self.si].to_le_bytes());
                                self.si += 1;
                            }
                        }
                        v.truncate(size);
                        v
                    } else {
                        self.stk(size)
                    }
                }
                None => self.stk(size),
            },
        }
    }
}

// ---------------------------------------------------------------- objc lookups

extern "C" {
    fn object_getClass(o: *mut c_void) -> *mut c_void;
    fn class_getInstanceMethod(c: *mut c_void, s: *mut c_void) -> *mut c_void;
    fn class_getSuperclass(c: *mut c_void) -> *mut c_void;
    fn method_getTypeEncoding(m: *mut c_void) -> *const c_char;
}

/// Type encoding of the method a message to `recv` (or, for a super send, the method
/// found from `super_cls`'s superclass) with selector `sel` would run.
pub fn method_types(recv: u64, sel: u64, super_cls: Option<u64>) -> Option<Vec<u8>> {
    unsafe {
        let cls = match super_cls {
            Some(c) => class_getSuperclass(c as *mut c_void),
            None => {
                if recv == 0 {
                    return None;
                }
                object_getClass(recv as *mut c_void)
            }
        };
        if cls.is_null() {
            return None;
        }
        let m = class_getInstanceMethod(cls, sel as *mut c_void);
        if m.is_null() {
            return None;
        }
        let e = method_getTypeEncoding(m);
        if e.is_null() {
            return None;
        }
        Some(CStr::from_ptr(e).to_bytes().to_vec())
    }
}
