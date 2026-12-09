# Coffee Lake recovery stick

Builds a USB stick that boots Apple's macOS 27.2.1 (26B131) Intel kernel with anathema-xboot on a Coffee Lake PC,
into Apple's Tahoe 26.7.3 (25G342) recovery, with USB keyboard and mouse, Ethernet and **Metal on the Intel UHD 630**.
Intel port and this recipe by [0xfel1x](https://github.com/0xfel1x).

Tested on one machine: HP ProDesk 400 G5 Desktop Mini, i5-9500T, UHD 630 (`8086:3e92`) on DisplayPort, Realtek
RTL8111. Nothing else has been tried.

What is specific to what:

| Part | Applies to |
|---|---|
| GPU: `esp/xigpu` (`AAPL,ig-platform-id` 0x3E9B0007), `-disablegfxfirmware`, step 3, the IOAcceleratorFamily2 shim | **Intel UHD 630 only** (Coffee Lake GT2). Other iGPUs need another platform id and other driver bundles; 0x3E9B0007's connectors fit this board's DisplayPort |
| `kc/patches/add_usb_ports_to_driver.py`, `add_usb_portmap.py` | the test machine's chipset xHCI (`8086:a36d`) and its port layout (HS01-HS14); other boards need their own table |
| `kc/patches/disable_smc_personalities.py` | PCs whose ACPI has an embedded controller instead of an Apple SMC |
| everything else | any Intel machine this loader boots |

## What it needs

- A Mac (made on an x86_64 Mac with macOS 15) with the Xcode command line tools, Python 3, Rust via rustup (this
  repo's `rust-toolchain.toml`), about 30 GB free next to the installer, and a USB stick of 16 GB or more that may
  be erased.
- `M27`: a checkout of `summythq/anathema` at branch `m27-273` (tested at 5729121). Its pipeline makes the recovery
  image (`tools/m27/r273/pipeline/mk_helper_mac.sh`), unpacks KDKs (`anathema-media`) and builds the Ethernet kexts.
- `SHAREDSUPPORT`: `SharedSupport.dmg` of Apple's macOS Tahoe 26.7.3 (25G342) full installer, which you download
  yourself and whose licence you accept (InstallAssistant.pkg, product 142-54128 in Apple's software update
  catalog; the installer app it puts in /Applications has it in `Contents/SharedSupport/`).

Nothing from Apple is in this repo. Every step reads Apple's files from your downloads and writes into `$WORK`
(default `coffeelake-work/` in the checkout, ignored by git).

## Steps

```sh
export M27=/path/to/anathema-m27 SHAREDSUPPORT=/path/to/SharedSupport.dmg
tools/coffeelake/00-inputs.sh       # KDKs 25G342 + 26B131 (pinned sha256), Ethernet kexts
tools/coffeelake/01-recovery.sh     # recovery disk image from the Tahoe installer
tools/coffeelake/02-kexts.sh        # kext collection xkc.bin
tools/coffeelake/03-gpu.sh          # UHD 630 userspace, staged (stick unplugged)
tools/coffeelake/04-esp.sh          # loader, kernel, stubs, boot-args for the EFI partition
tools/coffeelake/05-write-stick.sh diskN   # ERASES the stick, asks you to type its name
tools/coffeelake/06-stick.sh        # recovery edits on the stick (sudo); DIAG=1 adds GPU diagnostics
```

Then boot the PC from the stick (on the HP: Secure Boot off, F9 for the boot menu). The recovery's language
chooser comes up after a minute or two.

## What each step changes, and why

- **Kext collection** (step 2): the m27 team's helper-stick collection plus Apple's Intel graphics kexts from the
  Tahoe KDK, then five fixes on the linked file: three IOKit personalities that wait forever for an Apple SMC are
  turned off (#31), the xHCI gets a USB port table (ACPI names no ports, so no port came up), apfs stops waiting
  for AppleKeyStore (#38), and USB keyboards and mice match without DriverKit (#47).
- **UHD 630 userspace** (steps 3 and 6): the Tahoe recovery has the Intel kexts' bundles but none of the driver
  code. That code (AppleIntelKBLGraphicsMTLDriver/GLDriver, GPUSupport, MTLCompiler) is only in the full macOS
  x86_64h dyld cache, inside the installer's system cryptex. Step 3 rebuilds that cryptex with Apple's own
  RawImagePatch and stages the cache and the GPU bundles and frameworks the recovery lacks (6.4 GB), plus
  MetalPerformancePrimitives and the two ColorSync daemons. dyld takes the x86_64h cache on Haswell and newer
  CPUs whenever it exists; the recovery's own cache stays as it was. launchd's service table gets the full OS's
  entry for Metal, so it knows MTLCompilerService.
- **Display pipe**: IOAcceleratorFamily2's display pipe lets a second client in only with an entitlement nobody
  can show here, so IOPresentment could not create one and WindowServer stalled ("timed out fence") and aborted.
  The entitlement shim fixes it (see below).
- **Daemons**: analyticsd (its IOServiceOpen of CoreAnalyticsMessenger panicked the kernel), osanalyticshelper,
  ReportCrash.Root and bluetoothd are disabled, as #34 did.

## Security: what this stick weakens

- **No code signing enforcement.** The kernel runs with the loader's AMFI stand-in instead of Apple's AMFI, a
  Sandbox and a Quarantine stand-in (`xcp3.bin`), and the loader's AMFI stand-in kernel patches.
- **Entitlement shim.** In lifs, CoreAnalyticsFamily, IOHIDFamily, IOGraphicsFamily, IONetworkingFamily,
  AppleGPUWrangler, AppleGraphicsDeviceControl and IOAcceleratorFamily2, `IOUserClient::copyClientEntitlement` is
  replaced by `OSBoolean::withBoolean`, so their entitlement checks pass for every process.
- **No IOMMU.** `dart=0` leaves VT-d off.
- Diagnostics (`DIAG=1`) run as root at every boot and write logs to the stick's EFI partition.

Use a machine and a stick that hold nothing you need.

## Known issues

- The first compile of some Metal shaders takes 7 to 9 s, and a window stalls once while it runs. The recovery
  keeps no shader cache, so this comes back after every boot.
- The boot is verbose (`-v` in `esp/xargs.txt`).

## How it was checked

Steps 2, 3 and 4 were run from these scripts on the Mac and give byte-identical files to the stick the test machine
booted with (kext collection, staged GPU files and manifests, launchd table, kernel, stubs, boot-args), apart from
the loader, which now also sets the boot logo to white on black. Step 1 is the m27 pipeline's own script, run as
here. Steps 5 and 6 combine the single scripts used during bring-up and have not been run end to end in this form.

## Credits

Intel bring-up, the HP firmware fixes, USB, Ethernet, the UHD 630 work and this recipe: [0xfel1x](https://github.com/0xfel1x).
It builds on anathema's loader and the m27 team's helper-stick pipeline, kext collection and stand-ins.
