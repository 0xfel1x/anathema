<p align="center">
  <img src=".github/assets/anathema-banner.png" alt="Anathema: macOS 27.3, on a PC Apple never made" width="100%">
</p>

<p align="center">
  <a href="https://github.com/riftaway7-code/anathema/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/riftaway7-code/anathema?style=for-the-badge&logo=github&labelColor=000000&color=d11a20"></a>
  <a href="https://github.com/riftaway7-code/anathema/forks"><img alt="Forks" src="https://img.shields.io/github/forks/riftaway7-code/anathema?style=for-the-badge&logo=github&labelColor=000000&color=d11a20"></a>
  <a href="https://discord.gg/ZSQxYC8RT7"><img alt="Discord" src="https://img.shields.io/badge/discord-join-d11a20?style=for-the-badge&logo=discord&logoColor=white&labelColor=000000"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/rust-UEFI-d11a20?style=for-the-badge&logo=rust&logoColor=white&labelColor=000000">
  <img alt="macOS 27.3" src="https://img.shields.io/badge/macOS-27.3-d11a20?style=for-the-badge&logo=apple&logoColor=white&labelColor=000000">
</p>

<p align="center">
  <a href="#where-it-stands"><b>Status</b></a> ·
  <a href="#how-it-works"><b>How it works</b></a> ·
  <a href="#build-and-test"><b>Build</b></a> ·
  <a href="FAQ.md"><b>FAQ</b></a> ·
  <a href="TODO.md"><b>TODO</b></a> ·
  <a href="CONTRIBUTING.md"><b>Contributing</b></a> ·
  <a href="https://github.com/riftaway7-code/anathema-ideas"><b>Ideas</b></a>
</p>

---

# riftaway7-code here, yes, i am still the owner and developer of Anathema, I have just moved the repository to @thecatthatflies' company and org.

Anathema boots **macOS 27** on a regular PC with **our own boot loader**. No OpenCore. It starts Apple's real Intel macOS 27 kernel from a UEFI loader, loads the kexts it needs, and brings up Apple's real userspace on top.

The native path runs Apple's Intel (x86_64) kernel and userspace directly. **It does not translate or emulate ARM at runtime.** The arm64 translator (`anathema-xlat`) and virtual machine (`anathema-rt`) in this repo belong to a separate, older [research track](#research-track-arm64-translation-the-original-approach) and are not used to boot.

<p align="center">
  <img src=".github/assets/desktop-27-3.png" alt="A macOS 27.3 desktop with a Dock and a TextEdit window, running on Anathema in QEMU" width="760">
  <br>
  <sub>The macOS 27.3 desktop on Anathema (QEMU on a Debian box, 2026-12-06): Dock, wallpaper and a TextEdit window. The menu bar is missing and the alert is the test disk, see below.</sub>
</p>

> [!WARNING]
> **This is fully vibe coded.** Every line was written by an AI (Claude Code) under human direction. It has bugs, it has not been audited, and a lot of it was found by trial and error against a real macOS kernel. Read it as a research log that happens to work.

## Where it stands

<sub>Updated 2026-12-06. The target moved from macOS 27.2.1 (26B131) to **27.3 (26C5056a, kernel `xnu-13432.61.2`)** on 2026-12-06.</sub>

**What is true today:** on an emulated PC (QEMU with KVM, Intel Haswell), Anathema boots the macOS 27.3 kernel from a USB stick, the real launchd and WindowServer come up, `loginwindow` logs the test user in on its own, and a **macOS 27 desktop draws**: a wallpaper, the Dock, Finder and a TextEdit window. That is the first time a macOS 27 desktop has appeared on this project, and it is rough.

**What is not true yet:** it is not a usable desktop, and **nothing from 27.3 has been tried on a real PC**. The last real-hardware test (a Ryzen 5 5500, on 27.2) got the kernel and most daemons up, but not WindowServer. The newer fixes have not been run there. An Intel PC, an HP ProDesk 400 G5 with an i5-9500T ([0xfel1x](https://github.com/0xfel1x)), runs the Tahoe recovery on the 27.2 kernel from a USB stick, with keyboard, mouse, Ethernet, all six cores and Metal on its UHD 630 ([`tools/coffeelake`](tools/coffeelake/README.md) builds the stick).

**Why Intel is the easier PC:** every Intel Mac had an Intel CPU, so Apple's x86 kernel and drivers expect one. On Intel the kernel needs none of the AMD CPU patches, Apple's own Intel USB driver runs the chipset's controller, and the Mac mini 2018 has a UHD 630 too, so Apple's Metal driver runs it. On AMD the kernel needs patches for Intel-only CPU registers and CPUID leaves, Ryzen graphics has no macOS driver, and the chipset has no Apple driver of its own.
**What is not true yet:** it is not a usable desktop, and **nothing from 27.3 has been tried on a real PC**. The last real-hardware test (a Ryzen 5 5500 with an RTX 3050, on 27.2) now gets the kernel, the full userspace and `loginwindow` up, and **WindowServer starts** on the NVIDIA framebuffer (NullMoth's driver, `nvaccel=0`): it runs about 90 seconds, then exits before a desktop draws. 27.3 has not been tried there yet. An Intel PC (i5-9500T) starts the 27.2 kernel, with no root system tried on it yet.

| | QEMU | Real PC (Ryzen 5 5500) | Real PC (Intel i5-9500T) |
| --- | :---: | :---: | :---: |
| Own UEFI loader starts the macOS 27 kernel | ✅ 27.3 | ✅ 27.2 | ✅ 27.2⁷ |
| Our kext collection (storage, USB, APFS, ...) | ✅ | ✅ | ✅⁸ |
| launchd, dyld and most of Apple's daemons | ✅ | ✅ | ✅⁸ |
| Apple's recovery environment | ✅ | 🟡 | ✅⁸ |
| WindowServer | ✅ | ❌ | ✅⁸ |
| `loginwindow` and automatic login | ✅ | ❌ | ❌ |
| Our kext collection (storage, USB, APFS, ...) | ✅ | ✅ | ❌ |
| launchd, dyld and most of Apple's daemons | ✅ | ✅ | ❌ |
| Apple's recovery environment | ✅ | 🟡 | ❌ |
| WindowServer | ✅ | 🟡⁸ | ❌ |
| `loginwindow` and automatic login | ✅ | 🟡⁸ | ❌ |
| Desktop: wallpaper, Dock, Finder | 🟡⁶ | ❌ | ❌ |
| Menu bar | ❌⁶ | ❌ | ❌ |
| Keyboard and mouse in recovery | ✅¹ | ❌ | ✅⁹ |
| Recovery main menu | ✅¹ | ❌ | ✅⁹ |
| Installer | ✅¹ | ❌ | ❌ |
| Ethernet (QEMU `virtio-net`) | ✅³ | ❌ | ✅¹¹ |
| Audio (QEMU `virtio-sound`) | ✅⁴ | ❌ | ❌ |
| Sleep | ❌ | ❌ | ❌ |
| GPU acceleration | ❌⁵ | ❌ | ✅¹² |
| Wi-Fi, Bluetooth | ➖⁵ | ❌ | ❌ |
| Multi-core | ✅² | ❌ | ✅¹⁰ |

<sub>✅ works · 🟡 partly · ❌ not yet · ➖ not possible there · ¹ needs boot-arg `dk=0x8001` (DriverKit HID) and the QEMU setup in [docs/notes-windowserver.md](docs/notes-windowserver.md)</sub>

² 4 cores (`-smp 4`, EPYC-Rome) reach the Language Chooser once boot-arg `cpus=1` is removed. The kernel sees each core as its own package, which works but is not the real topology. Not tried on the Ryzen yet.

³ Apple's `AppleVirtIO` driver. Needed a loader patch: NECP dropped all traffic from programs without a network entitlement, and with our AMFI stand-in no program has one. Ping, HTTP and a TLS handshake with Apple's servers work from the recovery shell (address set by hand; DHCP not yet). [docs/notes-qemu-devices.md](docs/notes-qemu-devices.md)

⁴ Apple's `AppleVirtIOSound` kext and CoreAudio plug-in. Shows up as "Apple Virtual Sound Device" and `afplay` plays through it.

⁵ Not possible in QEMU: it has no Wi-Fi device and no Bluetooth controller to emulate, and none of its graphics devices has a macOS GPU driver. Everything is drawn in software.

⁶ The desktop is drawn by Apple's real WindowServer, Dock and Finder, but they are partly **recompiled** (see below), the menu bar window sits off screen, Dock icons take a minute or more each to load, and the wallpaper is a still image: the dynamic one needs a GPU and a network. The "disk you attached was not readable" alert in the screenshot is the VM's blank test disk.

⁷ HP ProDesk 400 G5 Desktop Mini with an i5-9500T (UHD 630), 27.2.1 kernel. Intel bring-up and tests on this machine by [0xfel1x](https://github.com/0xfel1x). The loader needs the HP firmware fixes of [#45](https://github.com/summythq/anathema/pull/45) (no allocation after `exit_boot_services`, `cr0.wp` cleared before the kernel copy).

⁸ Same ProDesk, with the Tahoe 26.7.3 recovery on the stick and `cpus=1`. Its chipset USB controller (8086:a36d) needed a port map: without one AppleUSBXHCIPCI rejects every port and powers the controller off. With the map, the #31 SMC personalities left out and #29's xcp3.bin, the kernel mounts the recovery from the USB stick and launchd starts Apple's daemons. It also needed the entitlement shim of [#34](https://github.com/summythq/anathema/pull/34), IOSurface and the graphics kexts of the team's recovery collection, and the boot display's device path taken from the GOP (Pci(0x2,0x0), not QEMU's slot); then WindowServer draws and the recovery comes up.

⁹ USB keyboard works once IOUSBHostHIDDevice and IOHIDEventDriver are in the collection without `IOMatchDefer` (as in [#47](https://github.com/summythq/anathema/pull/47)); the language chooser, the main menu and Disk Utility can be used with it. Mice need the SafeBoot twins (IOUSBHostHIDDeviceSafeBoot, IOHIDEventDriverSafeBoot) as well: IOUSBHostHIDDevice alone only matches boot keyboards. With them a Razer wireless dongle works too.

¹⁰ All six cores, without `cpus=1` and without any of the AMD CPU patches: `sysctl hw.ncpu` answers 6.

¹¹ Onboard Realtek RTL8111 (the ProDesk 400 G5 has no Intel I219) with Mieze's GPLv2 RealtekRTL8111, built by `tools/m27/kext/thirdparty-net/build.sh`, plus IONetworkingFamily with the entitlement shim. The recovery gets an address by DHCP and reaches the internet (`ping 1.1.1.1`).

¹² Metal on the UHD 630 (`8086:3e92`) in the recovery. Apple's Intel framebuffer (AppleIntelCFLGraphicsFramebuffer, `AAPL,ig-platform-id` 0x3E9B0007 on the GOP's PCI path) and accelerator (AppleIntelKBLGraphics) come from the Tahoe KDK; boot-arg `-disablegfxfirmware` selects the host scheduler instead of the GuC firmware. The Tahoe recovery ships no Intel GPU user-space drivers, so the stick gets the full Tahoe x86_64h shared cache and the GPU bundles from Apple's installer. WindowServer composites with Metal through IOPresentment, with correct colors. That needs IOAcceleratorFamily2 with the entitlement shim (`copyClientEntitlement` answers yes): otherwise a display pipe takes only one client and IOPresentment cannot create one. This relaxes both entitlement checks in IOAcceleratorFamily2. A Metal blit and a compute kernel run and complete in milliseconds. The first compile of some shaders takes 7 to 9 s and stalls a window once per boot, because the recovery keeps no shader cache. These GPU changes are for the UHD 630 only. The stick is built by [`tools/coffeelake`](tools/coffeelake/README.md).

⁸ Ryzen 5 5500 + RTX 3050 (Ampere), 27.2, with the `m27-userspace` root and NullMoth's NVIDIA framebuffer (`nvfb=1 nvaccel=0 nvfbheads=4`, Above 4G + Resizable BAR on). The full userspace comes up, `loginwindow` spawns, and WindowServer starts and runs about 90 s, then `exit(1)` before a desktop draws — it appears to give up just before the NVRM auto-go display handoff finishes (~100 s+). First WindowServer run on real hardware; no desktop there yet. `cpus=4` (untested here) and NVRM settle timing are the next things to try.

> [!WARNING]
> **Anathema is still in development.** Do not expect it to work.

### The macOS 27 userspace

Apple ships no Intel build of macOS 27, so there is no ready-made x86_64 root to boot. We assemble one:

* **x86_64 code that exists.** The Rosetta cryptex on a 27.3 Mac carries an x86_64 dyld shared cache for macOS 27. It is re-signed with 4 KiB pages, since x86 kernels reject 16 KiB pages. Every other file that still carries x86_64 code is thinned out of the 27.3 install.
* **Tahoe stand-ins.** About 600 of 27's programs are arm64-only. Where possible the Tahoe (26.x) x86_64 build of the same program stands in, with imports 27 dropped marked weak.
* **A static recompiler for what is left.** Where no x86_64 build exists at all (Dock, Finder, SystemUIServer, WallpaperAgent, WindowManager), a recompiler lifts the arm64e executable to x86_64 ahead of time and links it against a small runtime. The 27.3 desktop above runs on those. Bugs in this layer are what the current work is about (struct returns through `x8`, thread-local descriptors, floating-point structs).
* **Patches for a PC.** A handful of cache and daemon patches stop things that trap on this VM: the app-sandbox, `tccd`, a few user-account updaters that wait forever on services that are not there.

Everything that rebuilds this root reads Apple's files from the Mac running it. **The repo contains no Apple software.** This work lives on branches that have not landed on `main` yet: `m27-userspace` is pushed, the 27.3 port and the recompiler are still local. Notes are in `tools/m27/` on those branches.

### Open blockers

* **No menu bar.** Finder owns its menu windows, but WindowServer places the Menubar window at `y=-30` instead of `0`.
* **Slow Dock.** Every icon request blocks for 50 to 70 seconds because the icon-services store is missing.
* **Real hardware.** On the Ryzen box (27.2) WindowServer now starts on NullMoth's NVIDIA framebuffer (`nvaccel=0`) and runs ~90 s, then `exit(1)` before a desktop — it looks like a race with the NVRM auto-go display handoff (~100 s+), which completes just after WindowServer gives up. `cpus=4` and NVRM settle timing are the next things to try. 27.3 not tried there yet.
* **No GPU.** Software drawing only. The NVIDIA driver by NullMoth (RTX 20/30/40/50, separate noncommercial license) is being wired in for real hardware.

### Working

* 🥾 **Own UEFI loader** (`crates/anathema-xboot`) starts the macOS 27 Intel kernel (`xnu-13432.61.2` on 27.3, `xnu-13432.41.4` on 27.2) from a USB stick: memory map, device tree, boot args, patches, and the UEFI framebuffer for on-screen boot text.
* 🧩 **Kext collection built by us** (`tools/kcbuild.py` and `crates/anathema-kc`): links Apple's Intel kexts from the Tahoe and macOS 27 KDKs into one block the kernel loads. Storage (AHCI, NVMe, USB mass storage), USB, ACPI, APFS/HFS+, tmpfs and filesystem compression.
* 🍎 **Real userspace**: Apple's launchd, syslogd, bash, dyld and the real dyld shared cache run on the kernel. The commpage is mapped by a loader hook, and a stand-in Sandbox policy keeps launchd's service lookups working.
* 🛟 **Apple's recovery environment** (the x86_64 BaseSystem, APFS) boots and stays up, and is what installs the 27 root onto the test disk.
* 🖥️ **WindowServer** starts and stays up in QEMU, with two loader patches and Apple's generic framebuffer driver (`IONDRVSupport`) in the kext collection.
* 🪪 **Code signing**: a kernel patch makes every process look signed, so containers and TCC work. AMFI is a stand-in.
* 🧠 **CPUs**: Intel (Haswell to Cascade Lake in QEMU) and AMD (the loader detects it and patches CPU identification and timing; 4 cores in QEMU without `cpus=1`, one core on the real PC for now).
* 💾 A `tools/` kit to build a GPT USB image: ESP with the loader, kernel and kexts, plus a root partition.

### In progress

* **The menu bar and a faster Dock**, then a normal-looking desktop.
* **Moving more of the root off Tahoe stand-ins** onto native 27 binaries and recompiled ones.
* **Getting the 27.3 userspace work onto `main`.**
* **Real hardware tests** (`crates/anathema-setup` builds the `anathema-xboot` USB stick ESP on Windows).

## How it works

```
UEFI firmware -> anathema-xboot (loader) -> macOS 27 Intel kernel
                     |                          |
                     |  patches + stand-ins     |  our kext collection
                     v                          v
              commpage, sandbox,          storage, USB, APFS, ...
              amfi, runtime services            |
                                                v
                              Apple's launchd, dyld, WindowServer,
                              loginwindow, Dock, Finder
```

The loader gives the kernel what a Mac's firmware normally would (a fake EFI environment and kernel-collection header), applies a short list of byte patches for things the Intel kernel expects from Apple hardware (every address is specific to one kernel build, so the 27.3 move meant re-finding them), and adds small stand-ins in code space for pieces we can't run (trust cache, AMFI, sandbox). `TODO.md` lists what each stand-in should become.

## Build and test

```sh
# the loader (also builds on Apple silicon Macs)
cargo build --release -p anathema-xboot --target x86_64-unknown-uefi
# result: target/x86_64-unknown-uefi/release/anathema-xboot.efi

# host unit tests; anathema-boot can't build for the host, so leave it out
cargo test --workspace --exclude anathema-boot
```

The unit tests need no Apple software. A few tests that need a real KDK or the network are marked `#[ignore]`. Building the 27.3 root and stick is not a one-liner yet; see `tools/m27/` on the branches above.

## Try it / help

* 🔌 Test on real hardware and report in the Discord `hardware-support` channel.
* 🛠️ Pick a task from [TODO.md](TODO.md) and say so in `dev-talk`.
* 📦 The repo contains no Apple software: the tools download what they need.

Issues and patches are welcome, and outside review especially. If you find a bug, an issue with the file and line and a short explanation is already a big help. For anything larger, open an issue first so work doesn't overlap. New tests are always welcome, especially for parsers and the instruction decoder.

<p align="center">
  <a href="https://discord.gg/ZSQxYC8RT7"><img alt="Join the Discord" src="https://img.shields.io/badge/join%20the%20discord-d11a20?style=for-the-badge&logo=discord&logoColor=white"></a>
</p>

---

## Research track: arm64 translation (the original approach)

Anathema started as an attempt to boot the *arm64* macOS 27 VM kernel on an x86-64 PC by translating arm64 to x86-64. That work (the crates below) is kept as a research track; the native Intel path above is what's moving fast.

<details>
<summary><b>What it is</b></summary>

<br>

Anathema targets the **VirtualMac2,1 (`vma2macosap`)** build of macOS 27.2. That is the kernel Apple ships for macOS virtual machines. It has no SPTM and no TXM, runs on a fairly plain virtual platform (GICv3, PL011 UART, PL031 RTC, virtio PCIe devices) and is the easiest arm64 macOS to bring up without Apple silicon.

The pieces:

| crate | what it does |
| --- | --- |
| `anathema-xlat` | AArch64 to x86-64 translator. Decoder, x86 emitter, block translator and runner. `no_std`. Fuzzed instruction by instruction against `qemu-user` as an oracle. |
| `anathema-rt` | The runtime: a virtual arm64 machine built around the translator, plus the `rt-boot` test harness and a `no_std` `Vm` library. |
| `anathema-boot` | A UEFI application: boot menu, hardware report, readiness check, bring-up test, and a "Boot macOS" entry that runs the runtime inside the loader. |
| `anathema-media` | IPSW tooling: update feed and ranged download, zip, plist, IM4P, AEA decryption, APFS reader, dyld shared cache reader. |
| `anathema-setup` | Windows installer that prepares the USB stick (targets `anathema-xboot` ESP). |

</details>

<details>
<summary><b>The translator</b> (<code>anathema-xlat</code>)</summary>

<br>

* Decodes arm64 (integer, FP, a large part of NEON, atomics, exclusives, crypto) and emits x86-64.
* On the macOS kernel's `__TEXT_EXEC` the output measured about 9.7 bytes of x86 per arm instruction, and translation ran at roughly 106 to 128 ns per instruction in our benchmark. These are our numbers on our machine, nothing more.
* Every translated instruction is checked against `qemu-user` with random state (`rt-boot fbcheck`). Several real bugs were found this way (SHA-256/512 schedule mistakes, flag handling around indirect branches, and others).
* The runtime uses the "exit" memory model: every load and store leaves translated code and goes through a software MMU. That is simple and correct and also slow. Faster memory models are future work.

</details>

<details>
<summary><b>The runtime</b> (<code>anathema-rt</code>)</summary>

<br>

A virtual machine around the translator:

* software MMU with a 16K granule walker, TLB, permission and access-flag faults, AT/PAR_EL1, DC ZVA
* EL0 and EL1, exception entry and `eret`, `svc`, SP_EL0/SP_EL1 banking, PAN, exclusive monitor
* GICv3 (distributor, redistributor, ICC system registers, MSI frame) and the ARM generic timer, with Apple style FIQ timer delivery
* PL011 UART (the kernel's verbose boot log comes out here), framebuffer
* PCIe host (ECAM) with a virtio-blk device, MSI-X into the GIC
* the Apple AES engine (key, IV and data commands over the FIFO, real AES with DMA)
* NVRAM image, boot_args and device tree builder, Mach-O loader with chained fixups, RAM disk hand-off
* hand-written NEON/crypto fallbacks for instructions the translator does not cover yet, all verified against qemu

`rt-boot` is the Linux harness. It has a lot of env-var debug knobs (`RT_HIST`, `RT_EXC`, `RT_RDWATCH`, `RT_WSEARCH`, ...). They are documented only by the code.

</details>

<details>
<summary><b>The loader</b> (<code>anathema-boot</code>)</summary>

<br>

* UEFI application for a USB stick.
* Hardware report and readiness check (ACPI, PCI, CPU features, display).
* Bring-up test: own GDT, IDT, paging, APIC, SMP (all cores), AMD-Vi takeover, read-only NVMe and GPT reader. This ran on a real Ryzen 5 5500.
* **Boot macOS** entry: loads the kernel and device tree from the ESP, reads the RAM disk from an exFAT data partition with a built-in read-only exFAT reader, runs the runtime and blits the guest framebuffer to the screen with the kernel log underneath.

</details>

<details>
<summary><b>Status of the arm64 research track</b></summary>

<br>

What works, measured:

* The vma2 kernel (`xnu-13432.41.4`, `RELEASE_ARM64_VMAPPLE`) boots under the translator in the Linux harness, through early boot, the FIPS self test, NVRAM, IOKit startup, PCI enumeration, the AES accelerator, AMFI and the sandbox policies.
* The kernel finds our virtio disk, and the restore RAM disk (`141-12288-175.dmg` from the IPSW) is recognised as the boot device. APFS mounts it as the root filesystem.
* The kernel then tries to run `/sbin/launchd` as PID 1.

Where it stops:

* `exec` of `/sbin/launchd` fails with `errno 8` (exec format error) and the kernel panics. The binary is present and valid in the image, so the suspect is how the kernel reads it back, not the file. This is the current work item.
* So no user-mode code has run yet. All the arm64 that has run so far is kernel code.

What does not work or does not exist yet:

* **Graphics.** macOS VMs use Apple's paravirtualized GPU. Its guest protocol is private to Apple's host framework. The kernel talks to it through a command ring and waits for answers we cannot give. For now the device is removed from the device tree and the kernel runs headless. There is no desktop and no installer UI, and getting one would need an equivalent of Apple's host-side renderer, which is a very large project.
* **Speed.** All memory access is interpreted. The harness takes minutes to reach the point above. Real performance work is still ahead.
* One CPU only. No networking, USB, audio, or sound.
* The "Boot macOS" loader path has only been exercised under QEMU/OVMF, not on a real PC yet.

</details>

<details>
<summary><b>Building and testing the research track</b></summary>

<br>

```sh
# harness (Linux)
cargo build --release -p anathema-rt
# fuzz the arm64 emulation against qemu-user (needs qemu-aarch64 and cross libs)
./target/release/rt-boot fbcheck 2000

# UEFI loader
rustup target add x86_64-unknown-uefi
cargo build --release -p anathema-boot --target x86_64-unknown-uefi
# result: target/x86_64-unknown-uefi/release/anathema-boot.efi
```

The toolchain is pinned in `rust-toolchain.toml`.

Unit tests run on any host, including Apple silicon Macs. They need no Apple software, no QEMU and no network:

```sh
cargo test -p anathema-media                   # IPSW parsers: plist, zip, IM4P/DER, LZSS, device tree
cargo test -p anathema-xlat                    # arm64 decoder and x86-64 emitter (the QEMU diff test is skipped off x86-64 Linux)
cargo test -p anathema-rt --test mmu_and_memory   # software MMU, guest loads/stores, device tree builder
```

The parser tests feed each parser corrupt input as well as good input. A bad file must give an error, never a panic.

Tests marked `#[ignore = "known bug: ..."]` describe a bug that is known and not fixed yet. `cargo test -- --ignored` runs them, and they should fail until the bug is fixed. Remove the `ignore` in the same change as the fix.

Two kinds of check need more:

* `cargo test -p anathema-xlat --test diff` (built only on x86-64 Linux) and `rt-boot fbcheck` run translated code and compare it with `qemu-aarch64`. They need an x86-64 Linux host with `qemu-aarch64` and `aarch64-linux-gnu-objdump` installed.
* The boot path itself (the harness reaching `launchd`) needs your own IPSW, see below.

</details>

<details>
<summary><b>Checking the translator against real arm64 hardware</b></summary>

<br>

QEMU is a good oracle, but it is still an emulator. `anathema-hwcheck` uses a real Apple silicon CPU instead. It generates random programs with the same generator as the QEMU diff tests, runs each one directly on the Mac's CPU, and saves inputs and outputs to a corpus file. The same programs are then replayed through the translator on x86-64 Linux, and every difference is printed.

On an Apple silicon Mac:

```sh
cargo run --release -p anathema-hwcheck -- selftest                       # checks the recording harness itself
cargo run --release -p anathema-hwcheck -- record --cases 5000 --out hw-corpus.bin
cargo run --release -p anathema-hwcheck -- info hw-corpus.bin             # counts, and instructions the CPU refused
```

Copy `hw-corpus.bin` to an x86-64 Linux machine, then:

```sh
cargo run --release -p anathema-hwcheck -- replay hw-corpus.bin --model identity
```

`record --fp-specials` seeds the vector registers with ±0, ±infinity and quiet and signalling NaNs, which the stock generator never produces. `--model` can be `identity`, `kernel` (the runtime's register pinning), `biased` or `checked`. `--strict` also counts differences that are only in NaN payloads or signs, which the default comparison hides.

A case the CPU rejected with SIGILL but the translator ran anyway means the decoder accepts an encoding that real hardware treats as undefined. Those are reported too. Corpora aren't committed (`hw-corpus*.bin` is gitignored). Recording 5000 cases takes well under a second.

</details>

<details>
<summary><b>Running the harness</b></summary>

<br>

The repo contains no Apple software. You need a macOS 27 IPSW that you obtained yourself and you need to extract from it:

* `kernelcache.release.vma2` (an IM4P holding a Mach-O)
* `DeviceTree.vma2macosap` (an IM4P)
* the restore RAM disk (`141-12288-175.dmg`, an IM4P holding a raw APFS container)

`anathema-media` can read the IPSW and unwrap IM4P files. Then:

```sh
RT_VIDEO=1 RT_RAMDISK=ramdisk.bin RT_BOOTARGS="-v serial=3 debug=0x14e rd=md0" \
  rt-boot kc-vm.macho dt-vm.bin
```

The kernel log appears on stdout. The preparation steps are rougher than they should be and the docs are thin. Issues and patches welcome.

</details>

---

## Legal

Anathema contains no Apple code, firmware or images. macOS is licensed by Apple for use on Apple branded hardware. This repository is research into how the platform works. What you do with it is your responsibility.

## Credits and license

MIT, see `LICENSE`. The Intel real-hardware port (HP ProDesk 400 G5, i5-9500T: the HP firmware fixes in the loader, the USB port map, the boot display path taken from the GOP, Realtek Ethernet, the recovery with keyboard and mouse, Metal on the UHD 630 and the stick recipe in `tools/coffeelake`) is by [0xfel1x](https://github.com/0xfel1x). QEMU's vmapple machine was the reference for what the platform looks like. The AES device model in `crates/anathema-rt/src/aesdev.rs` is our own implementation of that device's behaviour, not a copy of QEMU's code. Stela is a separate project and was looked at only for ideas. Anathema is not a fork of it.

<p align="center">
  <img src=".github/assets/emblem.png" alt="" width="96">
</p>

<p align="center">
  <a href="https://star-history.com/#riftaway7-code/anathema&Date">
    <img alt="Star history" src="https://api.star-history.com/svg?repos=riftaway7-code/anathema&type=Date&theme=dark" width="600">
  </a>
</p>
