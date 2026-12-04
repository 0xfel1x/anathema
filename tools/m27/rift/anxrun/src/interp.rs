//! Single-instruction fallback interpreter.
//!
//! anathema-xlat translates the integer core of AArch64 well but refuses much of
//! AdvSIMD/FP. When translate() refuses the first instruction of a block, run_guest asks
//! step() to execute just that instruction on the context, then carries on translating
//! from the next pc. Adding an instruction here is a few lines of Rust instead of x86
//! code generation, which suits the long tail an app like InstallAssistant hits.

use anathema_xlat::run::{flags_to_nzcv, nzcv_to_flags, Ctx};

fn bits(w: u32, hi: u32, lo: u32) -> u32 {
    (w >> lo) & ((1u32 << (hi - lo + 1)) - 1)
}

fn get_s(ctx: &Ctx, r: u32) -> u32 {
    u32::from_le_bytes(ctx.q[r as usize][..4].try_into().unwrap())
}
fn get_d(ctx: &Ctx, r: u32) -> u64 {
    u64::from_le_bytes(ctx.q[r as usize][..8].try_into().unwrap())
}
/// Scalar writes to a SIMD register zero the rest of it.
fn set_s(ctx: &mut Ctx, r: u32, v: u32) {
    let q = &mut ctx.q[r as usize];
    *q = [0; 16];
    q[..4].copy_from_slice(&v.to_le_bytes());
}
fn set_d(ctx: &mut Ctx, r: u32, v: u64) {
    let q = &mut ctx.q[r as usize];
    *q = [0; 16];
    q[..8].copy_from_slice(&v.to_le_bytes());
}

fn set_x(ctx: &mut Ctx, r: u32, sf: bool, v: u64) {
    if r != 31 {
        ctx.x[r as usize] = if sf { v } else { v & 0xffff_ffff };
    }
}

/// Read an FP scalar of `ftype` (0 single, 1 double) as f64.
fn get_f(ctx: &Ctx, r: u32, ftype: u32) -> f64 {
    if ftype == 0 { f32::from_bits(get_s(ctx, r)) as f64 } else { f64::from_bits(get_d(ctx, r)) }
}
fn set_f(ctx: &mut Ctx, r: u32, ftype: u32, v: f64) {
    if ftype == 0 { set_s(ctx, r, (v as f32).to_bits()) } else { set_d(ctx, r, v.to_bits()) }
}

/// Round per AArch64 rounding mode letter: n (nearest even), a (ties away), p, m, z.
fn round(v: f64, mode: u8) -> f64 {
    match mode {
        b'n' => {
            let r = v.round();
            if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 { r - v.signum() } else { r }
        }
        b'a' => v.round(),
        b'p' => v.ceil(),
        b'm' => v.floor(),
        _ => v.trunc(),
    }
}

/// FP -> integer with saturation; NaN converts to 0 (Rust `as` already does both).
fn f_to_i(v: f64, sf: bool, signed: bool) -> u64 {
    match (sf, signed) {
        (true, true) => (v as i64) as u64,
        (true, false) => v as u64,
        (false, true) => (v as i32) as u32 as u64,
        (false, false) => (v as u32) as u64,
    }
}

fn cond_holds(nzcv: u64, cond: u32) -> bool {
    let (n, z, c, v) = ((nzcv >> 31) & 1 == 1, (nzcv >> 30) & 1 == 1, (nzcv >> 29) & 1 == 1, (nzcv >> 28) & 1 == 1);
    let r = match cond >> 1 {
        0 => z,
        1 => c,
        2 => n,
        3 => v,
        4 => c && !z,
        5 => n == v,
        6 => n == v && !z,
        _ => true,
    };
    if cond & 1 == 1 && cond != 15 { !r } else { r }
}

fn fcmp_nzcv(a: f64, b: f64) -> u64 {
    if a.is_nan() || b.is_nan() {
        0x3 << 28
    } else if a == b {
        0x6 << 28
    } else if a < b {
        0x8 << 28
    } else {
        0x2 << 28
    }
}

/// Execute the instruction word `w` at ctx.pc. On success the pc is advanced and true is
/// returned; false means the instruction is not handled here either.
pub fn step(ctx: &mut Ctx, w: u32) -> bool {
    let rd = bits(w, 4, 0);
    let rn = bits(w, 9, 5);

    // AdvSIMD scalar two-register miscellaneous: 01 U 11110 size 10000 opcode 10 Rn Rd
    if w & 0xdf3e0c00 == 0x5e200800 {
        let u = bits(w, 29, 29);
        let size = bits(w, 23, 22);
        let opcode = bits(w, 16, 12);
        // SCVTF / UCVTF (vector, integer), scalar: size<1> = 0, size<0> = sz.
        if opcode == 0x1d && size & 2 == 0 {
            if size & 1 == 0 {
                let v = get_s(ctx, rn);
                let f = if u == 1 { v as f32 } else { v as i32 as f32 };
                set_s(ctx, rd, f.to_bits());
            } else {
                let v = get_d(ctx, rn);
                let f = if u == 1 { v as f64 } else { v as i64 as f64 };
                set_d(ctx, rd, f.to_bits());
            }
            ctx.pc += 4;
            return true;
        }
    }
    // Scalar FP <-> integer conversions: sf 0 0 11110 ftype 1 rmode opcode 000000 Rn Rd
    if w & 0x7f20fc00 == 0x1e200000 {
        let sf = w >> 31 != 0;
        let ftype = bits(w, 23, 22);
        let rmode = bits(w, 20, 19);
        let opc = bits(w, 18, 16);
        if ftype < 2 {
            let mode = match (rmode, opc) {
                (0, 0) | (0, 1) => Some(b'n'),
                (0, 4) | (0, 5) => Some(b'a'),
                (1, 0) | (1, 1) => Some(b'p'),
                (2, 0) | (2, 1) => Some(b'm'),
                (3, 0) | (3, 1) => Some(b'z'),
                _ => None,
            };
            if let Some(m) = mode {
                let v = round(get_f(ctx, rn, ftype), m);
                set_x(ctx, rd, sf, f_to_i(v, sf, opc & 1 == 0));
                ctx.pc += 4;
                return true;
            }
            if rmode == 0 && (opc == 2 || opc == 3) {
                let x = if sf { ctx.x[rn as usize] } else { ctx.x[rn as usize] & 0xffff_ffff };
                let x = if rn == 31 { 0 } else { x };
                let v = match (sf, opc == 2) {
                    (true, true) => x as i64 as f64,
                    (true, false) => x as f64,
                    (false, true) => x as u32 as i32 as f64,
                    (false, false) => x as u32 as f64,
                };
                // Single-precision results must round once, from the integer.
                if ftype == 0 {
                    let f = match (sf, opc == 2) {
                        (true, true) => x as i64 as f32,
                        (true, false) => x as f32,
                        (false, true) => x as u32 as i32 as f32,
                        (false, false) => x as u32 as f32,
                    };
                    set_s(ctx, rd, f.to_bits());
                } else {
                    set_d(ctx, rd, v.to_bits());
                }
                ctx.pc += 4;
                return true;
            }
        }
    }

    // Scalar FP data processing (M=0, S=0, ftype single/double): 000 11110 ftype 1 ...
    if w & 0xff200000 == 0x1e200000 && bits(w, 23, 22) < 2 {
        let ftype = bits(w, 23, 22);
        let rm = bits(w, 20, 16);
        // 1 source: opcode in bits 20:15, bits 14:10 = 10000
        if bits(w, 14, 10) == 0b10000 {
            let opcode = bits(w, 20, 15);
            let mode = match opcode {
                8 => Some(b'n'),
                9 => Some(b'p'),
                10 => Some(b'm'),
                11 => Some(b'z'),
                12 => Some(b'a'),
                14 | 15 => Some(b'n'), // FRINTX / FRINTI: current mode, FPCR is round-to-nearest
                _ => None,
            };
            if let Some(m) = mode {
                let v = get_f(ctx, rn, ftype);
                let r = if v.is_nan() || v.is_infinite() { v } else { round(v, m).copysign(v) };
                set_f(ctx, rd, ftype, r);
                ctx.pc += 4;
                return true;
            }
        }
        // 2 source: opcode bits 15:12, bits 11:10 = 10
        if bits(w, 11, 10) == 2 {
            let op = bits(w, 15, 12);
            let (a, b) = (get_f(ctx, rn, ftype), get_f(ctx, rm, ftype));
            let r = match op {
                4 => Some(if a.is_nan() || b.is_nan() { f64::NAN } else if a == b && a == 0.0 { if a.is_sign_negative() { b } else { a } } else { a.max(b) }),
                5 => Some(if a.is_nan() || b.is_nan() { f64::NAN } else if a == b && a == 0.0 { if a.is_sign_negative() { a } else { b } } else { a.min(b) }),
                6 => Some(a.max(b)), // FMAXNM: a quiet NaN loses to a number, as with f64::max
                7 => Some(a.min(b)),
                8 => Some(-(a * b)),
                _ => None,
            };
            if let Some(r) = r {
                if ftype == 0 && op == 8 {
                    let p = f32::from_bits(get_s(ctx, rn)) * f32::from_bits(get_s(ctx, rm));
                    set_s(ctx, rd, (-p).to_bits());
                } else {
                    set_f(ctx, rd, ftype, r);
                }
                ctx.pc += 4;
                return true;
            }
        }
        // FCCMP / FCCMPE: bits 11:10 = 01
        if bits(w, 11, 10) == 1 {
            let cond = bits(w, 15, 12);
            let base = unsafe { crate::rt::EFLAGS_BASE };
            let cur = flags_to_nzcv(ctx.flags);
            let nzcv = if cond_holds(cur, cond) {
                fcmp_nzcv(get_f(ctx, rn, ftype), get_f(ctx, rm, ftype))
            } else {
                ((w & 0xf) as u64) << 28
            };
            ctx.flags = nzcv_to_flags(nzcv, base);
            ctx.pc += 4;
            return true;
        }
    }
    false
}
