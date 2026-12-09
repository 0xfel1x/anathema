#!/bin/bash
# Step 4: the files of the stick's EFI partition, in $WORK/esp:
#   EFI/BOOT/BOOTX64.EFI  anathema-xboot from this checkout
#   anathema/xkernel      the 27.2.1 (26B131) kernel from its KDK
#   anathema/xkc.bin      step 2
#   anathema/xcp.bin, xcp2.bin  commpage stubs (tools/xcp/mkxcp.sh)
#   anathema/xcp3.bin     tools/loadkexts.c of the m27 branch at 5d9ac65 (tmpfs, fs compression kexts, the Sandbox and
#                         Quarantine stand-ins, the sandbox sentinel sysctl), before that branch moved to 27.3 offsets
#   anathema/xargs.txt    boot-args (esp/xargs.txt): -disablegfxfirmware picks the Intel driver's host scheduler, not
#                         Apple's GuC firmware; dk=0x8001 enables DriverKit HID; boot-uuid is the recovery volume
#   anathema/xigpu        AAPL,ig-platform-id 0x3E9B0007 for the UHD 630's DisplayPort output
# Env: M27 as in step 1.
. "$(dirname "$0")/lib.sh"
need M27
E=$WORK/esp
[ -f "$E/anathema/xkc.bin" ] || die "missing $E/anathema/xkc.bin: run 02-kexts.sh"
KERNEL=$WORK/kdk/k_26B131/kdk_files/System/Library/Kernels/kernel
[ -f "$KERNEL" ] || die "missing $KERNEL: run 00-inputs.sh"
mkdir -p "$E/EFI/BOOT" "$E/anathema"
(cd "$REPO" && cargo build --release -p anathema-xboot --target x86_64-unknown-uefi)
cp "$REPO/target/x86_64-unknown-uefi/release/anathema-xboot.efi" "$E/EFI/BOOT/BOOTX64.EFI"
cp "$KERNEL" "$E/anathema/xkernel"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/tools" "$T/out"
cp "$REPO"/tools/xcp/{mkxcp.sh,xcplink.py,commpage_stub.c,commpage_enter.c} "$T/tools/"
git -C "$M27" show 5d9ac65:tools/loadkexts.c > "$T/tools/loadkexts.c" || die "$M27 has no commit 5d9ac65"
"$T/tools/mkxcp.sh" "$T/out" > /dev/null
cp "$T/out/xcp.bin" "$T/out/xcp2.bin" "$T/out/xcp3.bin" "$E/anathema/"
cp "$PD/esp/xargs.txt" "$PD/esp/xigpu" "$E/anathema/"
(cd "$E" && find . -type f | sort | while read -r f; do printf '%s  %s\n' "$(shasum -a 256 "$f" | cut -c1-16)" "$f"; done)
