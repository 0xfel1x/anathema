//! Position-independent x86_64 EFI Runtime Services and in-memory NVRAM store.
//!
//! Replaces the `EFI_NOT_FOUND` stub table with working `GetVariable`, `GetNextVariableName`,
//! `SetVariable`, `QueryVariableInfo`, `GetNextHighMonotonicCount`, `GetTime`, `SetTime`, and
//! `ResetSystem` handlers placed in RWX kext-block memory alongside an in-memory NVRAM table.

use crate::boot_data::crc32;
use alloc::vec::Vec;

pub const EFI_SUCCESS: u64 = 0;
pub const EFI_INVALID_PARAMETER: u64 = 0x8000_0000_0000_0002;
pub const EFI_UNSUPPORTED: u64 = 0x8000_0000_0000_0003;
pub const EFI_BUFFER_TOO_SMALL: u64 = 0x8000_0000_0000_0005;
pub const EFI_OUT_OF_RESOURCES: u64 = 0x8000_0000_0000_0009;
pub const EFI_NOT_FOUND: u64 = 0x8000_0000_0000_000e;

pub const EFI_VARIABLE_NON_VOLATILE: u32 = 0x1;
pub const EFI_VARIABLE_BOOTSERVICE_ACCESS: u32 = 0x2;
pub const EFI_VARIABLE_RUNTIME_ACCESS: u32 = 0x4;
pub const DEFAULT_VAR_ATTRS: u32 =
    EFI_VARIABLE_NON_VOLATILE | EFI_VARIABLE_BOOTSERVICE_ACCESS | EFI_VARIABLE_RUNTIME_ACCESS;

/// `EFI_GLOBAL_VARIABLE` (`8BE4DF61-93CA-11D2-AA0D-00E098032B8C`).
pub const EFI_GLOBAL_VARIABLE_GUID: [u8; 16] = [
    0x61, 0xDF, 0xE4, 0x8B, 0xCA, 0x93, 0xD2, 0x11, 0xAA, 0x0D, 0x00, 0xE0, 0x98, 0x03, 0x2B, 0x8C,
];

/// `APPLE_NVRAM_VARIABLE_GUID` (`7C436110-AB2A-4BBB-A880-FE41995C9F82`).
pub const APPLE_NVRAM_GUID: [u8; 16] = [
    0x10, 0x61, 0x43, 0x7C, 0x2A, 0xAB, 0xBB, 0x4B, 0xA8, 0x80, 0xFE, 0x41, 0x99, 0x5C, 0x9F, 0x82,
];

/// Code page (`0x1000`) + NVRAM store (`0x4000`) placed inside the RWX kext-block reserve.
pub const RT_CODE_SIZE: usize = 0x1000;
pub const NVRAM_STORE_OFFSET: usize = RT_CODE_SIZE; // 0x1000
pub const NVRAM_STORE_SIZE: usize = 0x4000;
pub const RT_BLOCK_SIZE: usize = RT_CODE_SIZE + NVRAM_STORE_SIZE; // 0x5000

const NVRAM_MAGIC: u32 = 0x4E56_524D; // "NVRM"
const NVRAM_HEADER_SIZE: usize = 32;
pub const NVRAM_SLOT_SIZE: usize = 512;
pub const NVRAM_MAX_SLOTS: usize = (NVRAM_STORE_SIZE - NVRAM_HEADER_SIZE) / NVRAM_SLOT_SIZE; // 31
pub const NVRAM_MAX_NAME_CHARS: usize = 51; // 51 UTF-16 chars + NUL = 104 bytes
pub const NVRAM_MAX_NAME_BYTES: usize = (NVRAM_MAX_NAME_CHARS + 1) * 2; // 104
pub const NVRAM_MAX_DATA_LEN: usize = 380;

// Slot layout (512 bytes):
//   0x00..0x10: vendor_guid [u8; 16]
//   0x10..0x14: attributes u32 (0 => free slot)
//   0x14..0x18: name_bytes u32 (byte length including trailing NUL)
//   0x18..0x1C: data_len u32
//   0x1C..0x84: name [u16; 52] (104 bytes)
//   0x84..0x200: data [u8; 380]
const SLOT_OFF_GUID: i32 = 0x00;
const SLOT_OFF_ATTR: i32 = 0x10;
const SLOT_OFF_NAME_BYTES: i32 = 0x14;
const SLOT_OFF_DATA_LEN: i32 = 0x18;
const SLOT_OFF_NAME: i32 = 0x1C;
const SLOT_OFF_DATA: i32 = 0x84;

// Header layout (32 bytes at NVRAM_STORE_OFFSET):
//   0x00..0x04: magic u32 ("NVRM")
//   0x04..0x08: max_slots u32
//   0x08..0x0C: mono_high u32
const HDR_OFF_MONO_HIGH: usize = 8;

/// Initial variable to seed into the in-memory NVRAM store.
pub struct InitialVar<'a> {
    pub name: &'a str,
    pub vendor_guid: [u8; 16],
    pub attributes: u32,
    pub data: &'a [u8],
}

/// Initializes an NVRAM store buffer (`NVRAM_STORE_SIZE` bytes) with optional initial variables.
pub fn init_nvram_store(buf: &mut [u8], vars: &[InitialVar<'_>]) {
    assert!(buf.len() >= NVRAM_STORE_SIZE);
    buf[..NVRAM_STORE_SIZE].fill(0);
    buf[0..4].copy_from_slice(&NVRAM_MAGIC.to_le_bytes());
    buf[4..8].copy_from_slice(&(NVRAM_MAX_SLOTS as u32).to_le_bytes());
    buf[HDR_OFF_MONO_HIGH..HDR_OFF_MONO_HIGH + 4].copy_from_slice(&1u32.to_le_bytes());

    let mut slot = 0usize;
    for v in vars {
        if slot >= NVRAM_MAX_SLOTS {
            break;
        }
        let mut utf16: Vec<u16> = v.name.encode_utf16().collect();
        utf16.push(0);
        let name_bytes = utf16.len() * 2;
        if name_bytes > NVRAM_MAX_NAME_BYTES || v.data.len() > NVRAM_MAX_DATA_LEN || v.attributes == 0
        {
            continue;
        }
        let base = NVRAM_HEADER_SIZE + slot * NVRAM_SLOT_SIZE;
        buf[base + SLOT_OFF_GUID as usize..base + SLOT_OFF_GUID as usize + 16]
            .copy_from_slice(&v.vendor_guid);
        buf[base + SLOT_OFF_ATTR as usize..base + SLOT_OFF_ATTR as usize + 4]
            .copy_from_slice(&v.attributes.to_le_bytes());
        buf[base + SLOT_OFF_NAME_BYTES as usize..base + SLOT_OFF_NAME_BYTES as usize + 4]
            .copy_from_slice(&(name_bytes as u32).to_le_bytes());
        buf[base + SLOT_OFF_DATA_LEN as usize..base + SLOT_OFF_DATA_LEN as usize + 4]
            .copy_from_slice(&(v.data.len() as u32).to_le_bytes());
        for (j, cu) in utf16.iter().enumerate() {
            let off = base + SLOT_OFF_NAME as usize + j * 2;
            buf[off..off + 2].copy_from_slice(&cu.to_le_bytes());
        }
        buf[base + SLOT_OFF_DATA as usize..base + SLOT_OFF_DATA as usize + v.data.len()]
            .copy_from_slice(v.data);
        slot += 1;
    }
}

/// Writes the 14-slot `EFI_RUNTIME_SERVICES` table into `rt_table_buf`, the position-independent
/// x86_64 runtime handlers into `code_nvram_buf[..RT_CODE_SIZE]`, and the NVRAM store into
/// `code_nvram_buf[RT_CODE_SIZE..RT_BLOCK_SIZE]`.
///
/// `rt_code_va` is the virtual address of `code_nvram_buf[0]`; `nvram` is located at `rt_code_va +
/// NVRAM_STORE_OFFSET`.
pub fn write_runtime_services(
    rt_table_buf: &mut [u8],
    code_nvram_buf: &mut [u8],
    rt_code_va: u64,
    initial_vars: &[InitialVar<'_>],
) {
    assert!(rt_table_buf.len() >= 24 + 14 * 8);
    assert!(code_nvram_buf.len() >= RT_BLOCK_SIZE);

    code_nvram_buf[..RT_CODE_SIZE].fill(0xCC);
    init_nvram_store(&mut code_nvram_buf[NVRAM_STORE_OFFSET..RT_BLOCK_SIZE], initial_vars);

    let (code, offsets) = emit_runtime_code();
    assert!(code.len() <= RT_CODE_SIZE, "runtime code exceeded 4 KiB page: {}", code.len());
    code_nvram_buf[..code.len()].copy_from_slice(&code);

    let mut t = [0u8; 24 + 14 * 8];
    t[0..8].copy_from_slice(&0x5652_4553_544e_5552u64.to_le_bytes()); // "RUNTSERV"
    t[8..12].copy_from_slice(&0x0002_0000u32.to_le_bytes());
    let tl = t.len() as u32;
    t[12..16].copy_from_slice(&tl.to_le_bytes());
    for (i, &off) in offsets.iter().enumerate() {
        let va = rt_code_va + off as u64;
        t[24 + i * 8..32 + i * 8].copy_from_slice(&va.to_le_bytes());
    }
    let c = crc32(&t);
    t[16..20].copy_from_slice(&c.to_le_bytes());
    rt_table_buf[..t.len()].copy_from_slice(&t);
}

// --- Minimal x86_64 emitter for position-independent EFI runtime handlers ---

#[derive(Clone, Copy)]
#[repr(u8)]
enum Reg {
    Rax = 0,
    Rcx = 1,
    Rdx = 2,
    Rbx = 3,
    Rsp = 4,
    Rbp = 5,
    Rsi = 6,
    Rdi = 7,
    R8 = 8,
    R9 = 9,
    R10 = 10,
    R11 = 11,
    R12 = 12,
    R13 = 13,
    R14 = 14,
    R15 = 15,
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Cc {
    E = 0x84,
    Ne = 0x85,
    B = 0x82,
    Ae = 0x83,
    A = 0x87,
}

struct Asm {
    code: Vec<u8>,
    fixups: Vec<(usize, usize)>, // (patch_pos, label_idx)
    labels: Vec<Option<usize>>,
}

impl Asm {
    fn new() -> Self {
        Self { code: Vec::with_capacity(1536), fixups: Vec::new(), labels: Vec::new() }
    }

    fn label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(None);
        id
    }

    fn bind(&mut self, id: usize) {
        self.labels[id] = Some(self.code.len());
    }

    fn finish(mut self) -> Vec<u8> {
        for (pos, id) in self.fixups {
            let target = self.labels[id].expect("unbound label") as i64;
            let next = (pos + 4) as i64;
            let rel = (target - next) as i32;
            self.code[pos..pos + 4].copy_from_slice(&rel.to_le_bytes());
        }
        self.code
    }

    fn rex(&mut self, w: bool, r: u8, x: u8, b: u8) {
        let mut v = 0x40u8;
        if w {
            v |= 0x08;
        }
        if r >= 8 {
            v |= 0x04;
        }
        if x >= 8 {
            v |= 0x02;
        }
        if b >= 8 {
            v |= 0x01;
        }
        if v != 0x40 {
            self.code.push(v);
        }
    }

    fn modrm_disp(&mut self, reg: u8, base: Reg, disp: i32) {
        let r = reg & 7;
        let b = (base as u8) & 7;
        if disp == 0 && b != 5 {
            self.code.push((r << 3) | b);
            if b == 4 {
                self.code.push(0x24);
            }
        } else if (-128..=127).contains(&disp) {
            self.code.push(0x40 | (r << 3) | b);
            if b == 4 {
                self.code.push(0x24);
            }
            self.code.push(disp as i8 as u8);
        } else {
            self.code.push(0x80 | (r << 3) | b);
            if b == 4 {
                self.code.push(0x24);
            }
            self.code.extend_from_slice(&disp.to_le_bytes());
        }
    }

    fn push(&mut self, r: Reg) {
        let id = r as u8;
        if id >= 8 {
            self.code.push(0x41);
        }
        self.code.push(0x50 + (id & 7));
    }

    fn pop(&mut self, r: Reg) {
        let id = r as u8;
        if id >= 8 {
            self.code.push(0x41);
        }
        self.code.push(0x58 + (id & 7));
    }

    fn ret(&mut self) {
        self.code.push(0xC3);
    }

    fn cli(&mut self) {
        self.code.push(0xFA);
    }

    fn hlt(&mut self) {
        self.code.push(0xF4);
    }

    fn mov64_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src as u8, 0, dst as u8);
        self.code.push(0x89);
        self.code.push(0xC0 | (((src as u8) & 7) << 3) | ((dst as u8) & 7));
    }

    fn mov32_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(false, src as u8, 0, dst as u8);
        self.code.push(0x89);
        self.code.push(0xC0 | (((src as u8) & 7) << 3) | ((dst as u8) & 7));
    }

    fn xor32_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(false, src as u8, 0, dst as u8);
        self.code.push(0x31);
        self.code.push(0xC0 | (((src as u8) & 7) << 3) | ((dst as u8) & 7));
    }

    fn mov64_imm64(&mut self, dst: Reg, val: u64) {
        self.rex(true, 0, 0, dst as u8);
        self.code.push(0xB8 + ((dst as u8) & 7));
        self.code.extend_from_slice(&val.to_le_bytes());
    }

    fn mov32_imm32(&mut self, dst: Reg, val: u32) {
        self.rex(false, 0, 0, dst as u8);
        self.code.push(0xB8 + ((dst as u8) & 7));
        self.code.extend_from_slice(&val.to_le_bytes());
    }

    /// `lea dst, [rip + disp32]` pointing to `rt_code_va + target_off` (e.g. `NVRAM_STORE_OFFSET`).
    fn lea_fixed_off(&mut self, dst: Reg, target_off: usize) {
        self.rex(true, dst as u8, 0, 0);
        self.code.push(0x8D);
        self.code.push((((dst as u8) & 7) << 3) | 5);
        let next_ip = self.code.len() + 4;
        let disp = (target_off as isize - next_ip as isize) as i32;
        self.code.extend_from_slice(&disp.to_le_bytes());
    }

    fn lea_disp(&mut self, dst: Reg, base: Reg, disp: i32) {
        self.rex(true, dst as u8, 0, base as u8);
        self.code.push(0x8D);
        self.modrm_disp(dst as u8, base, disp);
    }

    fn mov64_rm(&mut self, dst: Reg, base: Reg, disp: i32) {
        self.rex(true, dst as u8, 0, base as u8);
        self.code.push(0x8B);
        self.modrm_disp(dst as u8, base, disp);
    }

    fn mov64_mr(&mut self, base: Reg, disp: i32, src: Reg) {
        self.rex(true, src as u8, 0, base as u8);
        self.code.push(0x89);
        self.modrm_disp(src as u8, base, disp);
    }

    fn mov32_rm(&mut self, dst: Reg, base: Reg, disp: i32) {
        self.rex(false, dst as u8, 0, base as u8);
        self.code.push(0x8B);
        self.modrm_disp(dst as u8, base, disp);
    }

    fn mov32_mr(&mut self, base: Reg, disp: i32, src: Reg) {
        self.rex(false, src as u8, 0, base as u8);
        self.code.push(0x89);
        self.modrm_disp(src as u8, base, disp);
    }

    fn movzx16_rm(&mut self, dst: Reg, base: Reg, disp: i32) {
        self.rex(false, dst as u8, 0, base as u8);
        self.code.extend_from_slice(&[0x0F, 0xB7]);
        self.modrm_disp(dst as u8, base, disp);
    }

    fn mov16_mr(&mut self, base: Reg, disp: i32, src: Reg) {
        self.code.push(0x66);
        self.rex(false, src as u8, 0, base as u8);
        self.code.push(0x89);
        self.modrm_disp(src as u8, base, disp);
    }

    fn movzx8_rm(&mut self, dst: Reg, base: Reg, disp: i32) {
        self.rex(false, dst as u8, 0, base as u8);
        self.code.extend_from_slice(&[0x0F, 0xB6]);
        self.modrm_disp(dst as u8, base, disp);
    }

    fn mov8_mr(&mut self, base: Reg, disp: i32, src: Reg) {
        // Need REX for spl/bpl/sil/dil if src >= 4
        if (src as u8) >= 4 || (base as u8) >= 8 {
            let mut v = 0x40u8;
            if (src as u8) >= 8 {
                v |= 0x04;
            }
            if (base as u8) >= 8 {
                v |= 0x01;
            }
            self.code.push(v);
        }
        self.code.push(0x88);
        self.modrm_disp(src as u8, base, disp);
    }

    fn add64_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(true, src as u8, 0, dst as u8);
        self.code.push(0x01);
        self.code.push(0xC0 | (((src as u8) & 7) << 3) | ((dst as u8) & 7));
    }

    fn add32_rr(&mut self, dst: Reg, src: Reg) {
        self.rex(false, src as u8, 0, dst as u8);
        self.code.push(0x01);
        self.code.push(0xC0 | (((src as u8) & 7) << 3) | ((dst as u8) & 7));
    }

    fn add64_ri(&mut self, dst: Reg, imm: i32) {
        self.rex(true, 0, 0, dst as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xC0 | ((dst as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xC0 | ((dst as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn sub64_ri(&mut self, dst: Reg, imm: i32) {
        self.rex(true, 0, 0, dst as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xE8 | ((dst as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xE8 | ((dst as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn add32_ri(&mut self, dst: Reg, imm: i32) {
        self.rex(false, 0, 0, dst as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xC0 | ((dst as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xC0 | ((dst as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn imul32_rr_imm(&mut self, dst: Reg, src: Reg, imm: i32) {
        self.rex(false, dst as u8, 0, src as u8);
        self.code.push(0x69);
        self.code.push(0xC0 | (((dst as u8) & 7) << 3) | ((src as u8) & 7));
        self.code.extend_from_slice(&imm.to_le_bytes());
    }

    fn shr32_imm(&mut self, dst: Reg, cnt: u8) {
        self.rex(false, 0, 0, dst as u8);
        self.code.push(0xC1);
        self.code.push(0xE8 | ((dst as u8) & 7));
        self.code.push(cnt);
    }

    fn and32_imm(&mut self, dst: Reg, imm: i32) {
        self.rex(false, 0, 0, dst as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xE0 | ((dst as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xE0 | ((dst as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn test64_rr(&mut self, a: Reg, b: Reg) {
        self.rex(true, b as u8, 0, a as u8);
        self.code.push(0x85);
        self.code.push(0xC0 | (((b as u8) & 7) << 3) | ((a as u8) & 7));
    }

    fn test32_rr(&mut self, a: Reg, b: Reg) {
        self.rex(false, b as u8, 0, a as u8);
        self.code.push(0x85);
        self.code.push(0xC0 | (((b as u8) & 7) << 3) | ((a as u8) & 7));
    }

    fn test32_imm(&mut self, a: Reg, imm: i32) {
        self.rex(false, 0, 0, a as u8);
        self.code.push(0xF7);
        self.code.push(0xC0 | ((a as u8) & 7));
        self.code.extend_from_slice(&imm.to_le_bytes());
    }

    fn cmp64_rr(&mut self, a: Reg, b: Reg) {
        self.rex(true, b as u8, 0, a as u8);
        self.code.push(0x39);
        self.code.push(0xC0 | (((b as u8) & 7) << 3) | ((a as u8) & 7));
    }

    fn cmp32_rr(&mut self, a: Reg, b: Reg) {
        self.rex(false, b as u8, 0, a as u8);
        self.code.push(0x39);
        self.code.push(0xC0 | (((b as u8) & 7) << 3) | ((a as u8) & 7));
    }

    fn cmp64_ri(&mut self, a: Reg, imm: i32) {
        self.rex(true, 0, 0, a as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xF8 | ((a as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xF8 | ((a as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn cmp32_ri(&mut self, a: Reg, imm: i32) {
        self.rex(false, 0, 0, a as u8);
        if (-128..=127).contains(&imm) {
            self.code.push(0x83);
            self.code.push(0xF8 | ((a as u8) & 7));
            self.code.push(imm as i8 as u8);
        } else {
            self.code.push(0x81);
            self.code.push(0xF8 | ((a as u8) & 7));
            self.code.extend_from_slice(&imm.to_le_bytes());
        }
    }

    fn jcc(&mut self, cc: Cc, lbl: usize) {
        self.code.push(0x0F);
        self.code.push(cc as u8);
        let pos = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.fixups.push((pos, lbl));
    }

    fn jmp(&mut self, lbl: usize) {
        self.code.push(0xE9);
        let pos = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.fixups.push((pos, lbl));
    }

    fn call_lbl(&mut self, lbl: usize) {
        self.code.push(0xE8);
        let pos = self.code.len();
        self.code.extend_from_slice(&0i32.to_le_bytes());
        self.fixups.push((pos, lbl));
    }

    fn out_imm8_al(&mut self, port: u8) {
        self.code.extend_from_slice(&[0xE6, port]);
    }

    fn in_al_imm8(&mut self, port: u8) {
        self.code.extend_from_slice(&[0xE4, port]);
    }

    fn out_dx_al(&mut self) {
        self.code.push(0xEE);
    }

    fn lock_xadd_mr32(&mut self, base: Reg, disp: i32, src: Reg) {
        self.code.push(0xF0);
        self.rex(false, src as u8, 0, base as u8);
        self.code.extend_from_slice(&[0x0F, 0xC1]);
        self.modrm_disp(src as u8, base, disp);
    }
}

fn emit_runtime_code() -> (Vec<u8>, [usize; 14]) {
    let mut a = Asm::new();

    // Common helpers (internal SysV-like register conventions)
    //
    // helper_find_var(rcx = name *const u16, rdx = guid *const [u8; 16])
    //   -> rax = slot pointer (or 0 if not found), r10 = slot index
    //   clobbers r8, r9, r10, r11, rax; preserves rbx, rbp, rdi, rsi, r12..r15, rcx, rdx
    let fn_find_var = a.label();
    {
        a.bind(fn_find_var);
        a.push(Reg::Rbx);
        a.push(Reg::Rsi);
        a.lea_fixed_off(Reg::Rbx, NVRAM_STORE_OFFSET + NVRAM_HEADER_SIZE);
        a.xor32_rr(Reg::R10, Reg::R10); // slot_idx = 0

        let loop_slot = a.label();
        let next_slot = a.label();
        let not_found = a.label();
        let found = a.label();

        a.bind(loop_slot);
        a.cmp32_ri(Reg::R10, NVRAM_MAX_SLOTS as i32);
        a.jcc(Cc::Ae, not_found);

        a.mov32_rm(Reg::Rax, Reg::Rbx, SLOT_OFF_ATTR);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, next_slot);

        // Compare 16-byte GUID at [rbx + 0] vs [rdx + 0]
        a.mov64_rm(Reg::R8, Reg::Rbx, 0);
        a.mov64_rm(Reg::R9, Reg::Rdx, 0);
        a.cmp64_rr(Reg::R8, Reg::R9);
        a.jcc(Cc::Ne, next_slot);
        a.mov64_rm(Reg::R8, Reg::Rbx, 8);
        a.mov64_rm(Reg::R9, Reg::Rdx, 8);
        a.cmp64_rr(Reg::R8, Reg::R9);
        a.jcc(Cc::Ne, next_slot);

        // Compare UTF-16LE NUL-terminated name: rcx vs [rbx + SLOT_OFF_NAME]
        a.lea_disp(Reg::Rsi, Reg::Rbx, SLOT_OFF_NAME);
        a.xor32_rr(Reg::R11, Reg::R11); // byte offset = 0
        let cmp_loop = a.label();
        a.bind(cmp_loop);
        a.mov64_rr(Reg::R8, Reg::Rcx);
        a.add64_rr(Reg::R8, Reg::R11);
        a.movzx16_rm(Reg::R8, Reg::R8, 0);
        a.mov64_rr(Reg::R9, Reg::Rsi);
        a.add64_rr(Reg::R9, Reg::R11);
        a.movzx16_rm(Reg::R9, Reg::R9, 0);
        a.cmp32_rr(Reg::R8, Reg::R9);
        a.jcc(Cc::Ne, next_slot);
        a.test32_rr(Reg::R8, Reg::R8);
        a.jcc(Cc::E, found);
        a.add64_ri(Reg::R11, 2);
        a.cmp64_ri(Reg::R11, NVRAM_MAX_NAME_BYTES as i32);
        a.jcc(Cc::B, cmp_loop);
        a.jmp(next_slot);

        a.bind(next_slot);
        a.add64_ri(Reg::Rbx, NVRAM_SLOT_SIZE as i32);
        a.add32_ri(Reg::R10, 1);
        a.jmp(loop_slot);

        a.bind(found);
        a.mov64_rr(Reg::Rax, Reg::Rbx);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.ret();

        a.bind(not_found);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.ret();
    }

    // helper_memcpy(rdi = dst, rsi = src, rcx = len_bytes)
    //   preserves rbx, rbp, r12..r15; clobbers rax, rcx, rdi, rsi
    let fn_memcpy = a.label();
    {
        a.bind(fn_memcpy);
        let loop_b = a.label();
        let done = a.label();
        a.bind(loop_b);
        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, done);
        a.movzx8_rm(Reg::Rax, Reg::Rsi, 0);
        a.mov8_mr(Reg::Rdi, 0, Reg::Rax);
        a.add64_ri(Reg::Rsi, 1);
        a.add64_ri(Reg::Rdi, 1);
        a.sub64_ri(Reg::Rcx, 1);
        a.jmp(loop_b);
        a.bind(done);
        a.ret();
    }

    // helper_read_cmos(al = reg) -> eax = binary byte value
    let fn_read_cmos = a.label();
    {
        a.bind(fn_read_cmos);
        a.out_imm8_al(0x70);
        a.in_al_imm8(0x71);
        a.and32_imm(Reg::Rax, 0xFF);
        a.ret();
    }

    // helper_bcd_to_bin(eax = bcd) -> eax = binary (if edx == 0, convert; if edx != 0, leave binary)
    let fn_bcd_to_bin = a.label();
    {
        a.bind(fn_bcd_to_bin);
        let is_bin = a.label();
        a.test32_rr(Reg::Rdx, Reg::Rdx);
        a.jcc(Cc::Ne, is_bin);
        a.mov32_rr(Reg::R8, Reg::Rax);
        a.and32_imm(Reg::R8, 0x0F);
        a.shr32_imm(Reg::Rax, 4);
        a.imul32_rr_imm(Reg::Rax, Reg::Rax, 10);
        a.add32_rr(Reg::Rax, Reg::R8);
        a.bind(is_bin);
        a.ret();
    }

    // 0: GetTime(EFI_TIME *Time [rcx], EFI_TIME_CAPABILITIES *Caps [rdx])
    let off_get_time = a.code.len();
    {
        let invalid = a.label();
        let uip_wait = a.label();
        let uip_done = a.label();
        let no_pm = a.label();
        let no_caps = a.label();

        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);

        a.push(Reg::Rbx);
        a.push(Reg::Rsi);
        a.push(Reg::Rdi);
        a.mov64_rr(Reg::Rdi, Reg::Rcx); // Time*
        a.mov64_rr(Reg::Rsi, Reg::Rdx); // Caps*

        // Wait for RTC UIP (reg 0x0A bit 7 == 0), bounded
        a.mov32_imm32(Reg::Rbx, 10_000);
        a.bind(uip_wait);
        a.mov32_imm32(Reg::Rax, 0x0A);
        a.call_lbl(fn_read_cmos);
        a.test32_imm(Reg::Rax, 0x80);
        a.jcc(Cc::E, uip_done);
        a.sub64_ri(Reg::Rbx, 1);
        a.test32_rr(Reg::Rbx, Reg::Rbx);
        a.jcc(Cc::Ne, uip_wait);
        a.bind(uip_done);

        // Read Status Register B -> edx = (regB & 0x04) (nonzero => binary mode)
        a.mov32_imm32(Reg::Rax, 0x0B);
        a.call_lbl(fn_read_cmos);
        a.mov32_rr(Reg::R9, Reg::Rax); // save regB in r9d
        a.mov32_rr(Reg::Rdx, Reg::Rax);
        a.and32_imm(Reg::Rdx, 0x04);

        // Zero 16-byte EFI_TIME first
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.mov64_mr(Reg::Rdi, 0, Reg::Rax);
        a.mov64_mr(Reg::Rdi, 8, Reg::Rax);

        // TimeZone = 0x07FF (EFI_UNSPECIFIED_TIMEZONE) at offset 12 (u16)
        a.mov32_imm32(Reg::Rax, 0x07FF);
        a.mov16_mr(Reg::Rdi, 12, Reg::Rax);

        // Second (0x00) -> +6
        a.mov32_imm32(Reg::Rax, 0x00);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        a.mov8_mr(Reg::Rdi, 6, Reg::Rax);

        // Minute (0x02) -> +5
        a.mov32_imm32(Reg::Rax, 0x02);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        a.mov8_mr(Reg::Rdi, 5, Reg::Rax);

        // Hour (0x04) -> +4 (handle 12h bit 7 if regB bit 1 == 0)
        a.mov32_imm32(Reg::Rax, 0x04);
        a.call_lbl(fn_read_cmos);
        a.mov32_rr(Reg::R10, Reg::Rax);
        a.and32_imm(Reg::Rax, 0x7F);
        a.call_lbl(fn_bcd_to_bin);
        a.test32_imm(Reg::R9, 0x02);
        a.jcc(Cc::Ne, no_pm);
        a.test32_imm(Reg::R10, 0x80);
        a.jcc(Cc::E, no_pm);
        a.add32_ri(Reg::Rax, 12);
        a.cmp32_ri(Reg::Rax, 24);
        a.jcc(Cc::B, no_pm);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.bind(no_pm);
        a.mov8_mr(Reg::Rdi, 4, Reg::Rax);

        // Day (0x07) -> +3
        a.mov32_imm32(Reg::Rax, 0x07);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        a.mov8_mr(Reg::Rdi, 3, Reg::Rax);

        // Month (0x08) -> +2
        a.mov32_imm32(Reg::Rax, 0x08);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        a.mov8_mr(Reg::Rdi, 2, Reg::Rax);

        // Year (0x09) + Century (0x32, fallback 20) -> +0 (u16)
        a.mov32_imm32(Reg::Rax, 0x09);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        a.mov32_rr(Reg::Rbx, Reg::Rax);
        a.mov32_imm32(Reg::Rax, 0x32);
        a.call_lbl(fn_read_cmos);
        a.call_lbl(fn_bcd_to_bin);
        let have_cent = a.label();
        a.cmp32_ri(Reg::Rax, 19);
        a.jcc(Cc::Ae, have_cent);
        a.mov32_imm32(Reg::Rax, 20);
        a.bind(have_cent);
        a.imul32_rr_imm(Reg::Rax, Reg::Rax, 100);
        a.add32_rr(Reg::Rax, Reg::Rbx);
        a.mov16_mr(Reg::Rdi, 0, Reg::Rax);

        // Optional Capabilities (12 bytes: Resolution=1, Accuracy=50_000_000, SetsToZero=0)
        a.test64_rr(Reg::Rsi, Reg::Rsi);
        a.jcc(Cc::E, no_caps);
        a.mov32_imm32(Reg::Rax, 1);
        a.mov32_mr(Reg::Rsi, 0, Reg::Rax);
        a.mov32_imm32(Reg::Rax, 50_000_000);
        a.mov32_mr(Reg::Rsi, 4, Reg::Rax);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.mov32_mr(Reg::Rsi, 8, Reg::Rax);
        a.bind(no_caps);

        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.pop(Reg::Rdi);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.ret();

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.ret();
    }

    // 1: SetTime(EFI_TIME *Time [rcx])
    let off_set_time = a.code.len();
    {
        let invalid = a.label();
        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.movzx8_rm(Reg::Rax, Reg::Rcx, 2); // Month 1..=12
        a.cmp32_ri(Reg::Rax, 1);
        a.jcc(Cc::B, invalid);
        a.cmp32_ri(Reg::Rax, 12);
        a.jcc(Cc::A, invalid);
        a.movzx8_rm(Reg::Rax, Reg::Rcx, 3); // Day 1..=31
        a.cmp32_ri(Reg::Rax, 1);
        a.jcc(Cc::B, invalid);
        a.cmp32_ri(Reg::Rax, 31);
        a.jcc(Cc::A, invalid);
        a.movzx8_rm(Reg::Rax, Reg::Rcx, 4); // Hour <= 23
        a.cmp32_ri(Reg::Rax, 23);
        a.jcc(Cc::A, invalid);
        a.movzx8_rm(Reg::Rax, Reg::Rcx, 5); // Minute <= 59
        a.cmp32_ri(Reg::Rax, 59);
        a.jcc(Cc::A, invalid);
        a.movzx8_rm(Reg::Rax, Reg::Rcx, 6); // Second <= 59
        a.cmp32_ri(Reg::Rax, 59);
        a.jcc(Cc::A, invalid);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.ret();

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.ret();
    }

    // 2, 3, 4, 5, 11, 12: Unsupported runtime services
    let off_unsupported = a.code.len();
    {
        a.mov64_imm64(Reg::Rax, EFI_UNSUPPORTED);
        a.ret();
    }

    // 6: GetVariable(Name [rcx], VendorGuid [rdx], Attributes [r8], DataSize [r9], Data [[rsp+0x28]])
    let off_get_variable = a.code.len();
    {
        let invalid = a.label();
        let not_found = a.label();
        let too_small = a.label();
        let no_attrs = a.label();
        let ok = a.label();

        a.push(Reg::Rbp);
        a.mov64_rr(Reg::Rbp, Reg::Rsp);
        a.push(Reg::Rbx);
        a.push(Reg::Rsi);
        a.push(Reg::Rdi);
        a.push(Reg::R12);
        a.push(Reg::R13);

        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::Rdx, Reg::Rdx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::R9, Reg::R9);
        a.jcc(Cc::E, invalid);
        a.movzx16_rm(Reg::Rax, Reg::Rcx, 0);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, invalid);

        a.mov64_rr(Reg::R12, Reg::R8); // Attributes*
        a.mov64_rr(Reg::R13, Reg::R9); // DataSize*
        a.mov64_rm(Reg::Rbx, Reg::Rbp, 0x30); // 5th arg Data*

        a.call_lbl(fn_find_var);
        a.test64_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, not_found);

        // Write Attributes if non-null
        a.test64_rr(Reg::R12, Reg::R12);
        a.jcc(Cc::E, no_attrs);
        a.mov32_rm(Reg::R8, Reg::Rax, SLOT_OFF_ATTR);
        a.mov32_mr(Reg::R12, 0, Reg::R8);
        a.bind(no_attrs);

        // Compare *DataSize with data_len
        a.mov64_rm(Reg::R8, Reg::R13, 0); // caller DataSize
        a.mov32_rm(Reg::R9, Reg::Rax, SLOT_OFF_DATA_LEN); // entry data_len (zero-extended)
        a.mov64_mr(Reg::R13, 0, Reg::R9); // *DataSize = data_len
        a.cmp64_rr(Reg::R8, Reg::R9);
        a.jcc(Cc::B, too_small);

        a.test64_rr(Reg::R9, Reg::R9);
        a.jcc(Cc::E, ok);
        a.test64_rr(Reg::Rbx, Reg::Rbx);
        a.jcc(Cc::E, invalid);

        a.mov64_rr(Reg::Rdi, Reg::Rbx);
        a.lea_disp(Reg::Rsi, Reg::Rax, SLOT_OFF_DATA);
        a.mov64_rr(Reg::Rcx, Reg::R9);
        a.call_lbl(fn_memcpy);

        a.bind(ok);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        let ret_common = a.label();
        a.bind(ret_common);
        a.pop(Reg::R13);
        a.pop(Reg::R12);
        a.pop(Reg::Rdi);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.pop(Reg::Rbp);
        a.ret();

        a.bind(too_small);
        a.mov64_imm64(Reg::Rax, EFI_BUFFER_TOO_SMALL);
        a.jmp(ret_common);

        a.bind(not_found);
        a.mov64_imm64(Reg::Rax, EFI_NOT_FOUND);
        a.jmp(ret_common);

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.jmp(ret_common);
    }

    // 7: GetNextVariableName(NameSize [rcx], Name [rdx], VendorGuid [r8])
    let off_get_next_var = a.code.len();
    {
        let invalid = a.label();
        let not_found = a.label();
        let too_small = a.label();
        let first_var = a.label();
        let scan_next = a.label();
        let scan_loop = a.label();
        let have_slot = a.label();
        let ret_common = a.label();

        a.push(Reg::Rbx);
        a.push(Reg::Rsi);
        a.push(Reg::Rdi);
        a.push(Reg::R12);
        a.push(Reg::R13);

        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::Rdx, Reg::Rdx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::R8, Reg::R8);
        a.jcc(Cc::E, invalid);

        a.mov64_rr(Reg::R12, Reg::Rcx); // NameSize*
        a.mov64_rr(Reg::R13, Reg::Rdx); // Name*
        a.mov64_rr(Reg::Rdi, Reg::R8);  // VendorGuid*

        // Check if Name[0] == 0
        a.movzx16_rm(Reg::Rax, Reg::R13, 0);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, first_var);

        // Find current variable (rcx = Name, rdx = VendorGuid)
        a.mov64_rr(Reg::Rcx, Reg::R13);
        a.mov64_rr(Reg::Rdx, Reg::Rdi);
        a.call_lbl(fn_find_var);
        a.test64_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, invalid);

        // Advance to next slot: rbx = rax + NVRAM_SLOT_SIZE, r10 += 1
        a.lea_disp(Reg::Rbx, Reg::Rax, NVRAM_SLOT_SIZE as i32);
        a.add32_ri(Reg::R10, 1);
        a.jmp(scan_next);

        a.bind(first_var);
        a.lea_fixed_off(Reg::Rbx, NVRAM_STORE_OFFSET + NVRAM_HEADER_SIZE);
        a.xor32_rr(Reg::R10, Reg::R10);

        a.bind(scan_next);
        a.bind(scan_loop);
        a.cmp32_ri(Reg::R10, NVRAM_MAX_SLOTS as i32);
        a.jcc(Cc::Ae, not_found);
        a.mov32_rm(Reg::Rax, Reg::Rbx, SLOT_OFF_ATTR);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::Ne, have_slot);
        a.add64_ri(Reg::Rbx, NVRAM_SLOT_SIZE as i32);
        a.add32_ri(Reg::R10, 1);
        a.jmp(scan_loop);

        a.bind(have_slot);
        a.mov64_rm(Reg::R8, Reg::R12, 0); // caller *NameSize
        a.mov32_rm(Reg::R9, Reg::Rbx, SLOT_OFF_NAME_BYTES);
        a.mov64_mr(Reg::R12, 0, Reg::R9); // *NameSize = name_bytes
        a.cmp64_rr(Reg::R8, Reg::R9);
        a.jcc(Cc::B, too_small);

        // Copy name_bytes to Name*
        a.mov64_rr(Reg::R8, Reg::Rdi); // save VendorGuid* in r8
        a.mov64_rr(Reg::Rdi, Reg::R13);
        a.lea_disp(Reg::Rsi, Reg::Rbx, SLOT_OFF_NAME);
        a.mov64_rr(Reg::Rcx, Reg::R9);
        a.push(Reg::R8);
        a.call_lbl(fn_memcpy);
        a.pop(Reg::R8);

        // Copy 16-byte VendorGuid
        a.mov64_rm(Reg::Rax, Reg::Rbx, 0);
        a.mov64_mr(Reg::R8, 0, Reg::Rax);
        a.mov64_rm(Reg::Rax, Reg::Rbx, 8);
        a.mov64_mr(Reg::R8, 8, Reg::Rax);

        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.bind(ret_common);
        a.pop(Reg::R13);
        a.pop(Reg::R12);
        a.pop(Reg::Rdi);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.ret();

        a.bind(too_small);
        a.mov64_imm64(Reg::Rax, EFI_BUFFER_TOO_SMALL);
        a.jmp(ret_common);

        a.bind(not_found);
        a.mov64_imm64(Reg::Rax, EFI_NOT_FOUND);
        a.jmp(ret_common);

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.jmp(ret_common);
    }

    // 8: SetVariable(Name [rcx], VendorGuid [rdx], Attributes [r8d], DataSize [r9], Data [[rsp+0x28]])
    let off_set_variable = a.code.len();
    {
        let invalid = a.label();
        let not_found = a.label();
        let out_of_res = a.label();
        let name_len_loop = a.label();
        let name_len_done = a.label();
        let do_delete = a.label();
        let find_free_loop = a.label();
        let write_slot = a.label();
        let copy_done = a.label();
        let ret_common = a.label();

        a.push(Reg::Rbp);
        a.mov64_rr(Reg::Rbp, Reg::Rsp);
        a.push(Reg::Rbx);
        a.push(Reg::Rsi);
        a.push(Reg::Rdi);
        a.push(Reg::R12);
        a.push(Reg::R13);
        a.push(Reg::R14);
        a.push(Reg::R15);

        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::Rdx, Reg::Rdx);
        a.jcc(Cc::E, invalid);
        a.movzx16_rm(Reg::Rax, Reg::Rcx, 0);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, invalid);

        a.mov64_rr(Reg::R12, Reg::Rcx); // Name*
        a.mov64_rr(Reg::R13, Reg::Rdx); // VendorGuid*
        a.mov32_rr(Reg::R14, Reg::R8);  // Attributes (u32)
        a.mov64_rr(Reg::R15, Reg::R9);  // DataSize

        a.mov64_rm(Reg::Rbx, Reg::Rbp, 0x30); // Data*
        a.test64_rr(Reg::R15, Reg::R15);
        let data_ptr_ok = a.label();
        a.jcc(Cc::E, data_ptr_ok);
        a.test64_rr(Reg::Rbx, Reg::Rbx);
        a.jcc(Cc::E, invalid);
        a.bind(data_ptr_ok);

        // Compute name_bytes (including NUL) in rdi
        a.xor32_rr(Reg::Rdi, Reg::Rdi);
        a.bind(name_len_loop);
        a.cmp64_ri(Reg::Rdi, NVRAM_MAX_NAME_BYTES as i32);
        a.jcc(Cc::Ae, out_of_res);
        a.mov64_rr(Reg::R8, Reg::R12);
        a.add64_rr(Reg::R8, Reg::Rdi);
        a.movzx16_rm(Reg::Rax, Reg::R8, 0);
        a.add64_ri(Reg::Rdi, 2);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::Ne, name_len_loop);
        a.bind(name_len_done);

        // Lookup existing slot
        a.mov64_rr(Reg::Rcx, Reg::R12);
        a.mov64_rr(Reg::Rdx, Reg::R13);
        a.call_lbl(fn_find_var); // rax = slot or 0

        // Delete if DataSize == 0 or Attributes == 0
        a.test64_rr(Reg::R15, Reg::R15);
        a.jcc(Cc::E, do_delete);
        a.test32_rr(Reg::R14, Reg::R14);
        a.jcc(Cc::E, do_delete);

        // Check DataSize <= NVRAM_MAX_DATA_LEN
        a.cmp64_ri(Reg::R15, NVRAM_MAX_DATA_LEN as i32);
        a.jcc(Cc::A, out_of_res);

        a.test64_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::Ne, write_slot);

        // Find free slot
        a.lea_fixed_off(Reg::Rax, NVRAM_STORE_OFFSET + NVRAM_HEADER_SIZE);
        a.xor32_rr(Reg::R10, Reg::R10);
        a.bind(find_free_loop);
        a.cmp32_ri(Reg::R10, NVRAM_MAX_SLOTS as i32);
        a.jcc(Cc::Ae, out_of_res);
        a.mov32_rm(Reg::R8, Reg::Rax, SLOT_OFF_ATTR);
        a.test32_rr(Reg::R8, Reg::R8);
        a.jcc(Cc::E, write_slot);
        a.add64_ri(Reg::Rax, NVRAM_SLOT_SIZE as i32);
        a.add32_ri(Reg::R10, 1);
        a.jmp(find_free_loop);

        a.bind(write_slot);
        // Save slot ptr in r10, Data* in rbx
        a.mov64_rr(Reg::R10, Reg::Rax);
        // GUID
        a.mov64_rm(Reg::R8, Reg::R13, 0);
        a.mov64_mr(Reg::R10, SLOT_OFF_GUID, Reg::R8);
        a.mov64_rm(Reg::R8, Reg::R13, 8);
        a.mov64_mr(Reg::R10, SLOT_OFF_GUID + 8, Reg::R8);
        // Attributes, name_bytes, data_len
        a.mov32_mr(Reg::R10, SLOT_OFF_ATTR, Reg::R14);
        a.mov32_mr(Reg::R10, SLOT_OFF_NAME_BYTES, Reg::Rdi);
        a.mov32_mr(Reg::R10, SLOT_OFF_DATA_LEN, Reg::R15);
        // Copy name (rdi bytes)
        a.push(Reg::R10);
        a.mov64_rr(Reg::Rcx, Reg::Rdi);
        a.lea_disp(Reg::Rdi, Reg::R10, SLOT_OFF_NAME);
        a.mov64_rr(Reg::Rsi, Reg::R12);
        a.call_lbl(fn_memcpy);
        a.pop(Reg::R10);
        // Copy data (r15 bytes)
        a.test64_rr(Reg::R15, Reg::R15);
        a.jcc(Cc::E, copy_done);
        a.mov64_rr(Reg::Rcx, Reg::R15);
        a.lea_disp(Reg::Rdi, Reg::R10, SLOT_OFF_DATA);
        a.mov64_rr(Reg::Rsi, Reg::Rbx);
        a.call_lbl(fn_memcpy);
        a.bind(copy_done);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.jmp(ret_common);

        a.bind(do_delete);
        a.test64_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::E, not_found);
        a.xor32_rr(Reg::R8, Reg::R8);
        a.mov32_mr(Reg::Rax, SLOT_OFF_ATTR, Reg::R8);
        a.xor32_rr(Reg::Rax, Reg::Rax);

        a.bind(ret_common);
        a.pop(Reg::R15);
        a.pop(Reg::R14);
        a.pop(Reg::R13);
        a.pop(Reg::R12);
        a.pop(Reg::Rdi);
        a.pop(Reg::Rsi);
        a.pop(Reg::Rbx);
        a.pop(Reg::Rbp);
        a.ret();

        a.bind(not_found);
        a.mov64_imm64(Reg::Rax, EFI_NOT_FOUND);
        a.jmp(ret_common);

        a.bind(out_of_res);
        a.mov64_imm64(Reg::Rax, EFI_OUT_OF_RESOURCES);
        a.jmp(ret_common);

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.jmp(ret_common);
    }

    // 9: GetNextHighMonotonicCount(HighCount [rcx])
    let off_get_next_high_mono = a.code.len();
    {
        let invalid = a.label();
        a.test64_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.lea_fixed_off(Reg::R8, NVRAM_STORE_OFFSET + HDR_OFF_MONO_HIGH);
        a.mov32_imm32(Reg::Rax, 1);
        a.lock_xadd_mr32(Reg::R8, 0, Reg::Rax);
        a.add32_ri(Reg::Rax, 1);
        a.mov32_mr(Reg::Rcx, 0, Reg::Rax);
        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.ret();

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.ret();
    }

    // 10: ResetSystem(ResetType [ecx], ResetStatus [rdx], DataSize [r8], ResetData [r9])
    let off_reset_system = a.code.len();
    {
        let warm = a.label();
        let spin = a.label();
        a.cli();
        a.mov32_imm32(Reg::Rdx, 0x0CF9);
        a.mov32_imm32(Reg::Rax, 0x02);
        a.out_dx_al();
        a.cmp32_ri(Reg::Rcx, 1); // EfiResetWarm == 1
        a.jcc(Cc::E, warm);
        a.mov32_imm32(Reg::Rax, 0x0E);
        let do_cf9 = a.label();
        a.jmp(do_cf9);
        a.bind(warm);
        a.mov32_imm32(Reg::Rax, 0x06);
        a.bind(do_cf9);
        a.out_dx_al();
        // Fallback 8042 keyboard reset
        a.mov32_imm32(Reg::Rax, 0xFE);
        a.out_imm8_al(0x64);
        a.bind(spin);
        a.hlt();
        a.jmp(spin);
    }

    // 13: QueryVariableInfo(Attributes [ecx], MaxStorage [rdx], RemainingStorage [r8], MaxVarSize [r9])
    let off_query_var_info = a.code.len();
    {
        let invalid = a.label();
        let count_loop = a.label();
        let next_slot = a.label();
        let count_done = a.label();

        a.test32_rr(Reg::Rcx, Reg::Rcx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::Rdx, Reg::Rdx);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::R8, Reg::R8);
        a.jcc(Cc::E, invalid);
        a.test64_rr(Reg::R9, Reg::R9);
        a.jcc(Cc::E, invalid);

        a.push(Reg::Rbx);
        a.lea_fixed_off(Reg::Rbx, NVRAM_STORE_OFFSET + NVRAM_HEADER_SIZE);
        a.xor32_rr(Reg::R10, Reg::R10); // slot index
        a.xor32_rr(Reg::R11, Reg::R11); // free count

        a.bind(count_loop);
        a.cmp32_ri(Reg::R10, NVRAM_MAX_SLOTS as i32);
        a.jcc(Cc::Ae, count_done);
        a.mov32_rm(Reg::Rax, Reg::Rbx, SLOT_OFF_ATTR);
        a.test32_rr(Reg::Rax, Reg::Rax);
        a.jcc(Cc::Ne, next_slot);
        a.add32_ri(Reg::R11, 1);
        a.bind(next_slot);
        a.add64_ri(Reg::Rbx, NVRAM_SLOT_SIZE as i32);
        a.add32_ri(Reg::R10, 1);
        a.jmp(count_loop);

        a.bind(count_done);
        let max_total = (NVRAM_MAX_SLOTS * NVRAM_MAX_DATA_LEN) as u64;
        a.mov64_imm64(Reg::Rax, max_total);
        a.mov64_mr(Reg::Rdx, 0, Reg::Rax);
        a.imul32_rr_imm(Reg::R11, Reg::R11, NVRAM_MAX_DATA_LEN as i32);
        a.mov64_mr(Reg::R8, 0, Reg::R11);
        a.mov64_imm64(Reg::Rax, NVRAM_MAX_DATA_LEN as u64);
        a.mov64_mr(Reg::R9, 0, Reg::Rax);

        a.xor32_rr(Reg::Rax, Reg::Rax);
        a.pop(Reg::Rbx);
        a.ret();

        a.bind(invalid);
        a.mov64_imm64(Reg::Rax, EFI_INVALID_PARAMETER);
        a.ret();
    }

    let offsets = [
        off_get_time,           // 0: GetTime
        off_set_time,           // 1: SetTime
        off_unsupported,        // 2: GetWakeupTime
        off_unsupported,        // 3: SetWakeupTime
        off_unsupported,        // 4: SetVirtualAddressMap
        off_unsupported,        // 5: ConvertPointer
        off_get_variable,       // 6: GetVariable
        off_get_next_var,       // 7: GetNextVariableName
        off_set_variable,       // 8: SetVariable
        off_get_next_high_mono, // 9: GetNextHighMonotonicCount
        off_reset_system,       // 10: ResetSystem
        off_unsupported,        // 11: UpdateCapsule
        off_unsupported,        // 12: QueryCapsuleCapabilities
        off_query_var_info,     // 13: QueryVariableInfo
    ];
    (a.finish(), offsets)
}
