# TODO

Open work, roughly in order. Pick one and say so in `dev-talk`.

## What a stick weakens
Testers should know these checks are relaxed on every boot:
- **APFS key services.** apfs no longer waits for AppleKeyStore (not in the collection) when it needs a volume key; it is told the service is missing. Encrypted volumes, such as a FileVault Data volume on an internal disk, fail to mount and stay locked instead of hanging mount_apfs and the recovery UI. Nothing is unlocked; it only means recovery cannot open them.
- **Entitlements in kernel extensions** (the `tools/coffeelake` stick). In lifs, CoreAnalyticsFamily, IOHIDFamily, IOGraphicsFamily, IONetworkingFamily, AppleGPUWrangler, AppleGraphicsDeviceControl and IOAcceleratorFamily2, `IOUserClient::copyClientEntitlement` is replaced by `OSBoolean::withBoolean`, so their entitlement checks pass for every process. Without it the AMFI stand-in answers no entitlement lookup and these kexts refuse their own clients (IOAcceleratorFamily2: one client per display pipe, so no Metal display).
- **No IOMMU** (the `tools/coffeelake` stick). Boot-arg `dart=0` leaves VT-d off.

## Getting to the installer
- [x] **WindowServer on real hardware (Intel).** Done on the Intel PC (i5-9500T): WindowServer draws the Tahoe recovery and composites with Metal on the UHD 630. The Ryzen is still open: there launchd's `posix_spawn` of WindowServer failed with errno 2 (`ENOENT`). Suspected cause: the macOS 27 kernel running with a userspace from a different build. Not confirmed. In QEMU WindowServer now starts and stays up; those fixes have not been tried on the real PC.
- [ ] **Real Sandbox policy.** A stand-in Sandbox policy in the loader now keeps launchd's service lookups working. Loading Apple's Sandbox kext still panics ("shenanigans", `evaluate.c`): it needs the platform sandbox profile.
- [ ] **Trusted services.** launchd rejects plists with `_Conclave` (for example WindowServer) because there is no trust cache. We strip the key for now; a proper trust-cache story is better.
- [ ] **Power management.** `pmset`/powerd have nothing to talk to, so the recovery system reboots. We stub `pmset` for now.
- [ ] **Graphics.** The kext collection now includes the graphics kexts it was missing (IONDRVSupport added), and Apple's generic framebuffer driver lets WindowServer draw in QEMU. Next is the NVIDIA driver (built on NullMoth's macOS 27 driver) for real hardware. Intel UHD 630: done, Apple's Intel driver with Metal in the recovery (`tools/coffeelake`).
- [x] **Kext daemon and LiveFS.** The loader no longer holds the IOKit registry root busy while waiting for the kext daemon, and the LiveFS kext (lifs) is added to the collection and loaded at boot. work_interval_ctl can now create work intervals without the PRIV_WORK_INTERVAL grant.
- [x] **USB keyboard and mouse** (HID) in the recovery environment. Done on the Intel PC: IOUSBHostHIDDevice and IOHIDEventDriver without `IOMatchDefer` plus their SafeBoot twins (as in #47); the language chooser, the main menu and Disk Utility work.
- [ ] **Installer app** launching on top of the above.

## Platform
- [ ] **AMD multi-core.** Update 2026-12-01: in QEMU (WHPX, EPYC-Rome, `-smp 4`) dropping `cpus=1` already works with the current patches: cpus 1 to 3 start and the boot reaches the Language Chooser. Each core shows up as its own package; real topology and the Ryzen are still open. Before: In QEMU the kernel divides by zero while sizing the CPU topology on the EPYC model. The AMD patches avoid it by reporting one core and one thread (`cpus=1`, MSR 0x35 and two topology patches), so real Ryzen runs on one core too. See `docs/notes/amd-patches-review-ee87577.md`.
- [ ] **Real hardware.** First tests on an AMD Ryzen PC: the kernel and launchd boot, WindowServer doesn't (see above). An Intel PC (HP ProDesk 400 G5, i5-9500T) runs the recovery with keyboard, mouse, Ethernet, six cores and Metal. More boards, NVMe and USB wanted, with notes in `hardware-support`.
- [ ] **AMFI.** The AMFI stand-in returns 0 everywhere; a more faithful stub or the real thing would help.
- [ ] **NVRAM and EFI runtime.** Proper runtime services instead of the stub table.
- [ ] **Wi-Fi, audio, Bluetooth.** Not started.

## Tooling
- [x] Rust port of `tools/kcbuild.py` (`crates/anathema-kc`).
- [x] An installer/setup tool (`crates/anathema-setup`) that downloads KDKs, links `xkc.bin`, and writes the `anathema-xboot` ESP on Windows (full root/payload image staging stays in `tools/`).
- [x] Unit tests for the `anathema-xboot` loader (`crates/anathema-xboot`).
- [x] Faster test loop: parallel emulator runs, disk snapshots.

## Good first issues
- [x] **GitHub Actions CI.** Added `.github/workflows/ci.yml` building `anathema-xboot`/`anathema-boot` for UEFI and running host unit/integration tests on Linux, macOS, and Windows.
- [x] **Fix `anathema-setup` Windows debug/test builds.** `crates/anathema-setup/build.rs` now falls back to the placeholder loader when `ANATHEMA_EFI` is unset in debug/test builds (release still requires it).
- [x] **Clean up Cargo & clippy warnings.** Removed the ignored `[profile.release]` in `crates/anathema-setup/Cargo.toml`, fixed the `unreachable pattern` in `anathema-xlat`, and fixed `f32` fallback warnings in `anathema-setup`.
- [x] **Triage `tools/` scripts.** Added `tools/README.md` summarizing the scripts by role (obsolete script archival/removal is still open).
- [x] **Expand `CONTRIBUTING.md`.** Added a quick-start guide covering Rust toolchain setup, running unit tests, building `anathema-xboot`, and a crate overview.
- [ ] **Port remaining `tools/` staging scripts to `anathema-setup`.** `crates/anathema-setup/src/gpt.rs` and `anathema-esp --gpt-out` now handle GPT disk image assembly (porting `tools/images/mkdisk*.sh`). Root/payload image staging (`mkroot.sh`, `patchroot*.sh`) is still open.
- [x] **Hardware summary for `#hardware-support`.** Added `anathema-test hwinfo` to output a copy-pasteable Markdown summary of host CPU, board, memory, GPUs, storage, and USB controllers (`anathema-hwcheck` is for the ARM64 translator).
- [x] **Unit tests for pure-Rust crates.** Added unit tests for `anathema-setup` (`stick.rs`, `gpt.rs`) and `anathema-test` (`hwinfo.rs`), complementing existing suites in `anathema-kc`, `anathema-media`, and `anathema-xlat`.
