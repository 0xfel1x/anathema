use anathema_xboot::boot_data::crc32;
use anathema_xboot::runtime::{
    write_runtime_services, APPLE_NVRAM_GUID, DEFAULT_VAR_ATTRS, EFI_BUFFER_TOO_SMALL,
    EFI_GLOBAL_VARIABLE_GUID, EFI_INVALID_PARAMETER, EFI_NOT_FOUND, EFI_OUT_OF_RESOURCES,
    EFI_SUCCESS, EFI_UNSUPPORTED, NVRAM_MAX_DATA_LEN, NVRAM_MAX_SLOTS, RT_BLOCK_SIZE, InitialVar,
};

fn read_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn read_u64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

#[test]
fn runtime_table_header_crc_and_pointers_valid() {
    let mut rt = [0u8; 0x1000];
    let mut block = vec![0u8; RT_BLOCK_SIZE];
    let rt_code_va = 0xffff_ff80_028c_9000u64;
    write_runtime_services(&mut rt, &mut block, rt_code_va, &[]);

    assert_eq!(read_u64(&rt, 0), 0x5652_4553_544e_5552); // "RUNTSERV"
    assert_eq!(read_u32(&rt, 8), 0x0002_0000);
    let hdr_len = read_u32(&rt, 12) as usize;
    assert_eq!(hdr_len, 24 + 14 * 8);
    let stored_crc = read_u32(&rt, 16);
    let mut hdr_copy = rt[..hdr_len].to_vec();
    hdr_copy[16..20].fill(0);
    assert_eq!(crc32(&hdr_copy), stored_crc);

    for i in 0..14 {
        let ptr = read_u64(&rt, 24 + i * 8);
        assert!(ptr >= rt_code_va && ptr < rt_code_va + 0x1000, "slot {i} ptr out of range");
    }
}

#[cfg(target_arch = "x86_64")]
mod exec {
    use super::*;
    use core::ffi::c_void;

    struct RwxRegion {
        ptr: *mut u8,
        len: usize,
    }

    #[cfg(target_os = "windows")]
    mod os {
        use super::*;
        #[link(name = "kernel32")]
        extern "system" {
            fn VirtualAlloc(addr: *mut c_void, size: usize, alloc_type: u32, protect: u32) -> *mut c_void;
            fn VirtualFree(addr: *mut c_void, size: usize, free_type: u32) -> i32;
        }
        pub unsafe fn alloc_rwx(len: usize) -> *mut u8 {
            let p = VirtualAlloc(core::ptr::null_mut(), len, 0x3000, 0x40);
            assert!(!p.is_null(), "VirtualAlloc RWX failed");
            p as *mut u8
        }
        pub unsafe fn free_rwx(ptr: *mut u8, _len: usize) {
            VirtualFree(ptr as *mut c_void, 0, 0x8000);
        }
    }

    #[cfg(unix)]
    mod os {
        use super::*;
        extern "C" {
            fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: isize) -> *mut c_void;
            fn munmap(addr: *mut c_void, len: usize) -> i32;
        }
        pub unsafe fn alloc_rwx(len: usize) -> *mut u8 {
            #[cfg(target_os = "macos")]
            const MAP_ANON: i32 = 0x1002;
            #[cfg(not(target_os = "macos"))]
            const MAP_ANON: i32 = 0x22;
            let p = mmap(core::ptr::null_mut(), len, 7, MAP_ANON, -1, 0);
            assert_ne!(p as isize, -1, "mmap RWX failed");
            p as *mut u8
        }
        pub unsafe fn free_rwx(ptr: *mut u8, len: usize) {
            munmap(ptr as *mut c_void, len);
        }
    }

    impl RwxRegion {
        fn new(initial: &[InitialVar<'_>]) -> (Self, [u64; 14]) {
            unsafe {
                let ptr = os::alloc_rwx(RT_BLOCK_SIZE);
                let mut rt_table = [0u8; 0x1000];
                let block = core::slice::from_raw_parts_mut(ptr, RT_BLOCK_SIZE);
                write_runtime_services(&mut rt_table, block, ptr as u64, initial);
                let mut fns = [0u64; 14];
                for i in 0..14 {
                    fns[i] = read_u64(&rt_table, 24 + i * 8);
                }
                (Self { ptr, len: RT_BLOCK_SIZE }, fns)
            }
        }
    }

    impl Drop for RwxRegion {
        fn drop(&mut self) {
            unsafe { os::free_rwx(self.ptr, self.len) };
        }
    }

    type FnSetTime = unsafe extern "efiapi" fn(*const u8) -> u64;
    type FnUnsupported = unsafe extern "efiapi" fn(u64, u64, u64, u64) -> u64;
    type FnGetVariable =
        unsafe extern "efiapi" fn(*const u16, *const [u8; 16], *mut u32, *mut usize, *mut u8) -> u64;
    type FnGetNextVar = unsafe extern "efiapi" fn(*mut usize, *mut u16, *mut [u8; 16]) -> u64;
    type FnSetVariable =
        unsafe extern "efiapi" fn(*const u16, *const [u8; 16], u32, usize, *const u8) -> u64;
    type FnGetNextMono = unsafe extern "efiapi" fn(*mut u32) -> u64;
    type FnQueryVarInfo = unsafe extern "efiapi" fn(u32, *mut u64, *mut u64, *mut u64) -> u64;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    #[test]
    fn executes_nvram_get_next_set_delete_and_query_info() {
        let seed = [
            InitialVar {
                name: "boot-args",
                vendor_guid: APPLE_NVRAM_GUID,
                attributes: DEFAULT_VAR_ATTRS,
                data: b"-v serial=3\0",
            },
            InitialVar {
                name: "csr-active-config",
                vendor_guid: APPLE_NVRAM_GUID,
                attributes: DEFAULT_VAR_ATTRS,
                data: &[0x7f, 0x00, 0x00, 0x00],
            },
        ];
        let (_mem, fns) = RwxRegion::new(&seed);
        unsafe {
            let get_var: FnGetVariable = core::mem::transmute(fns[6]);
            let get_next: FnGetNextVar = core::mem::transmute(fns[7]);
            let set_var: FnSetVariable = core::mem::transmute(fns[8]);
            let get_mono: FnGetNextMono = core::mem::transmute(fns[9]);
            let query_info: FnQueryVarInfo = core::mem::transmute(fns[13]);
            let set_time: FnSetTime = core::mem::transmute(fns[1]);
            let set_vam: FnUnsupported = core::mem::transmute(fns[4]);

            // Unsupported returns EFI_UNSUPPORTED
            assert_eq!(set_vam(0, 0, 0, 0), EFI_UNSUPPORTED);

            // SetTime validates fields
            assert_eq!(set_time(core::ptr::null()), EFI_INVALID_PARAMETER);
            let mut time_ok = [0u8; 16];
            time_ok[0..2].copy_from_slice(&2026u16.to_le_bytes());
            time_ok[2] = 12;
            time_ok[3] = 2;
            time_ok[4] = 23;
            time_ok[5] = 45;
            time_ok[6] = 10;
            assert_eq!(set_time(time_ok.as_ptr()), EFI_SUCCESS);
            let mut time_bad = time_ok;
            time_bad[2] = 13; // invalid month
            assert_eq!(set_time(time_bad.as_ptr()), EFI_INVALID_PARAMETER);

            // Monotonic counter increments atomically
            let mut hi1 = 0u32;
            let mut hi2 = 0u32;
            assert_eq!(get_mono(&mut hi1), EFI_SUCCESS);
            assert_eq!(get_mono(&mut hi2), EFI_SUCCESS);
            assert_eq!(hi2, hi1 + 1);

            // QueryVariableInfo reflects 2 seeded variables out of 31
            let (mut max_s, mut rem_s, mut max_v) = (0u64, 0u64, 0u64);
            assert_eq!(query_info(DEFAULT_VAR_ATTRS, &mut max_s, &mut rem_s, &mut max_v), EFI_SUCCESS);
            assert_eq!(max_s, (NVRAM_MAX_SLOTS * NVRAM_MAX_DATA_LEN) as u64);
            assert_eq!(rem_s, ((NVRAM_MAX_SLOTS - 2) * NVRAM_MAX_DATA_LEN) as u64);
            assert_eq!(max_v, NVRAM_MAX_DATA_LEN as u64);

            // GetVariable: small buffer -> EFI_BUFFER_TOO_SMALL + needed size
            let k_boot = utf16("boot-args");
            let mut attrs = 0u32;
            let mut dsz = 4usize;
            let mut buf = [0u8; 64];
            assert_eq!(
                get_var(k_boot.as_ptr(), &APPLE_NVRAM_GUID, &mut attrs, &mut dsz, buf.as_mut_ptr()),
                EFI_BUFFER_TOO_SMALL
            );
            assert_eq!(dsz, 12);
            assert_eq!(attrs, DEFAULT_VAR_ATTRS);

            // GetVariable: full read
            dsz = buf.len();
            assert_eq!(
                get_var(k_boot.as_ptr(), &APPLE_NVRAM_GUID, &mut attrs, &mut dsz, buf.as_mut_ptr()),
                EFI_SUCCESS
            );
            assert_eq!(&buf[..dsz], b"-v serial=3\0");

            // GetNextVariableName enumerates both seeded vars then returns EFI_NOT_FOUND
            let mut nbuf = [0u16; 64];
            let mut guid = [0u8; 16];
            let mut nsz = 4usize; // too small first
            assert_eq!(get_next(&mut nsz, nbuf.as_mut_ptr(), &mut guid), EFI_BUFFER_TOO_SMALL);
            assert_eq!(nsz, "boot-args".len() * 2 + 2);

            nsz = nbuf.len() * 2;
            assert_eq!(get_next(&mut nsz, nbuf.as_mut_ptr(), &mut guid), EFI_SUCCESS);
            assert_eq!(&nbuf[..nsz / 2], utf16("boot-args").as_slice());
            assert_eq!(guid, APPLE_NVRAM_GUID);

            nsz = nbuf.len() * 2;
            assert_eq!(get_next(&mut nsz, nbuf.as_mut_ptr(), &mut guid), EFI_SUCCESS);
            assert_eq!(&nbuf[..nsz / 2], utf16("csr-active-config").as_slice());

            nsz = nbuf.len() * 2;
            assert_eq!(get_next(&mut nsz, nbuf.as_mut_ptr(), &mut guid), EFI_NOT_FOUND);

            // SetVariable: create new variable under EFI_GLOBAL_VARIABLE_GUID
            let k_new = utf16("PlatformLang");
            assert_eq!(
                set_var(
                    k_new.as_ptr(),
                    &EFI_GLOBAL_VARIABLE_GUID,
                    DEFAULT_VAR_ATTRS,
                    6,
                    b"en-US\0".as_ptr(),
                ),
                EFI_SUCCESS
            );
            dsz = buf.len();
            assert_eq!(
                get_var(k_new.as_ptr(), &EFI_GLOBAL_VARIABLE_GUID, &mut attrs, &mut dsz, buf.as_mut_ptr()),
                EFI_SUCCESS
            );
            assert_eq!(&buf[..dsz], b"en-US\0");

            // SetVariable: update existing variable
            assert_eq!(
                set_var(
                    k_new.as_ptr(),
                    &EFI_GLOBAL_VARIABLE_GUID,
                    DEFAULT_VAR_ATTRS,
                    6,
                    b"pt-BR\0".as_ptr(),
                ),
                EFI_SUCCESS
            );
            dsz = buf.len();
            assert_eq!(
                get_var(k_new.as_ptr(), &EFI_GLOBAL_VARIABLE_GUID, &mut attrs, &mut dsz, buf.as_mut_ptr()),
                EFI_SUCCESS
            );
            assert_eq!(&buf[..dsz], b"pt-BR\0");

            // SetVariable: oversized payload rejected
            let big = [0x55u8; NVRAM_MAX_DATA_LEN + 1];
            assert_eq!(
                set_var(
                    k_new.as_ptr(),
                    &EFI_GLOBAL_VARIABLE_GUID,
                    DEFAULT_VAR_ATTRS,
                    big.len(),
                    big.as_ptr(),
                ),
                EFI_OUT_OF_RESOURCES
            );

            // SetVariable: delete (DataSize == 0)
            assert_eq!(
                set_var(k_new.as_ptr(), &EFI_GLOBAL_VARIABLE_GUID, DEFAULT_VAR_ATTRS, 0, core::ptr::null()),
                EFI_SUCCESS
            );
            assert_eq!(
                get_var(k_new.as_ptr(), &EFI_GLOBAL_VARIABLE_GUID, &mut attrs, &mut dsz, buf.as_mut_ptr()),
                EFI_NOT_FOUND
            );
            assert_eq!(
                set_var(k_new.as_ptr(), &EFI_GLOBAL_VARIABLE_GUID, DEFAULT_VAR_ATTRS, 0, core::ptr::null()),
                EFI_NOT_FOUND
            );
        }
    }
}
