#!/bin/bash
# Step 2: the kext collection (xkc.bin). The m27 team's helper-stick collection (tools/kcbuild.py, tools/kc-roots.txt,
# plus IOSurface, IOAcceleratorFamily2, AppleGPUWrangler, AppleGraphicsDeviceControl, HID and Ethernet), Apple's Intel
# graphics (AppleIntelCFLGraphicsFramebuffer, AppleIntelKBLGraphics), then the fixes for the test machine (HP ProDesk 400 G5 Mini, i5-9500T) on the linked file:
#   kc/patches/disable_smc_personalities.py  #31: three personalities wait forever for an Apple SMC (HP has an EC)
#   kc/patches/add_usb_ports_to_driver.py    the xHCI's port table (ACPI names no ports, so no USB port came up)
#   kc/patches/add_usb_portmap.py            the same table as a port map personality
#   kc/patches/patch_apfs_aks_wait.py        #38: apfs must not wait for AppleKeyStore
#   kc/patches/undefer_hid.py                #47: USB keyboards and mice without DriverKit
# The entitlement shim (kc/gen_kext_overrides.py) renames copyClientEntitlement to OSBoolean::withBoolean in eight
# kexts, so every entitlement check in them passes: the AMFI stand-in answers no entitlement lookup. That covers
# IOAcceleratorFamily2: without it a display pipe takes one client and IOPresentment fails ("Unable to create
# IOAccelDisplayPipe"), and WindowServer stalls and aborts. This relaxes security; see README.md.
# Out: $WORK/esp/anathema/xkc.bin (+ $WORK/kc/xkc.map, kcbuild.log)
. "$(dirname "$0")/lib.sh"
KDKH=$WORK/kdk/k_26B131/kdk_files/System/Library
KDKT=$WORK/kdk/k_25G342/kdk_files/System/Library
for d in "$KDKH/Kernels/kernel" "$KDKH/Extensions" "$KDKT/Extensions" "$WORK/net/IntelMausiEthernet.kext"; do
	[ -e "$d" ] || die "missing $d: run 00-inputs.sh"
done
B=$WORK/kc; mkdir -p "$B" "$WORK/esp/anathema"
rm -rf "$B/ovr_a" "$B/ovr_b" "$B/ext_ovr"
python3 -I "$PD/kc/gen_kext_overrides.py" "$B/ovr_a" "$KDKH/Extensions" "$KDKT/Extensions" > /dev/null
python3 -I "$PD/kc/gen_kext_overrides.py" "$B/ovr_b" "$KDKT/Extensions" "$KDKT/Extensions" > /dev/null
O=$B/ext_ovr; mkdir -p "$O"
for k in lifs CoreAnalyticsFamily IOHIDFamily IOGraphicsFamily IONetworkingFamily; do cp -R "$B/ovr_a/$k.kext" "$O/"; done
for k in AppleGPUWrangler AppleGraphicsDeviceControl IOAcceleratorFamily2; do cp -R "$B/ovr_b/$k.kext" "$O/"; done
# --prefer-last takes the kec libraries and AppleImage4 from the last --ext dir, which must be the 26B131 KDK (the
# kernel's build): with Tahoe's AppleImage4 the kernel panics
ROOTS=$(tr '\n' ' ' < "$REPO/tools/kc-roots.txt")
# shellcheck disable=SC2086
python3 -I "$REPO/tools/kcbuild.py" --kernel "$KDKH/Kernels/kernel" \
	--ext "$KDKT/Extensions" --ext "$WORK/net" --ext "$KDKH/Extensions" \
	--prefer-last com.apple.kec.corecrypto --prefer-last com.apple.kec.Compression --prefer-last com.apple.kec.pthread \
	--prefer-last com.apple.kec.Libm --prefer-last com.apple.kec.AppleEncryptedArchive --prefer-last com.apple.kec.XrtHostedXnu \
	--prefer-last com.apple.security.AppleImage4 \
	--override com.apple.filesystems.lifs="$O/lifs.kext" --override com.apple.iokit.CoreAnalyticsFamily="$O/CoreAnalyticsFamily.kext" \
	--override com.apple.iokit.IOHIDFamily="$O/IOHIDFamily.kext" --override com.apple.iokit.IOGraphicsFamily="$O/IOGraphicsFamily.kext" \
	--override com.apple.AppleGPUWrangler="$O/AppleGPUWrangler.kext" --override com.apple.AppleGraphicsDeviceControl="$O/AppleGraphicsDeviceControl.kext" \
	--override com.apple.iokit.IONetworkingFamily="$O/IONetworkingFamily.kext" \
	--override com.apple.iokit.IOAcceleratorFamily2="$O/IOAcceleratorFamily2.kext" \
	--strip com.apple.security.AppleImage4:AppleSecurityExtension --strip com.apple.kext.CoreTrust:AppleSecurityExtension \
	--codeless com.apple.driver.AppleMobileFileIntegrity --base 0xffffff8002000000 --out "$B/xkc-linked.bin" \
	$ROOTS com.apple.iokit.IOSurface com.apple.iokit.IOAcceleratorFamily2 com.apple.AppleGPUWrangler com.apple.AppleGraphicsDeviceControl \
	com.apple.driver.usb.IOUSBHostHIDDevice com.apple.iokit.IOHIDEventDriver com.apple.iokit.IOHIDSystem \
	com.apple.driver.usb.IOUSBHostHIDDeviceSafeBoot com.apple.iokit.IOHIDEventDriverSafeBoot \
	com.apple.iokit.IONetworkingFamily com.insanelymac.IntelMausiEthernet com.insanelymac.RealtekRTL8111 \
	com.apple.driver.AppleIntelCFLGraphicsFramebuffer com.apple.driver.AppleIntelKBLGraphics \
	> "$B/kcbuild.log" 2>&1 || { tail -20 "$B/kcbuild.log"; die "kcbuild failed"; }
[ -f "$B/xkc-linked.bin.map" ] && mv "$B/xkc-linked.bin.map" "$B/xkc.map"
P=$PD/kc/patches
python3 -I "$P/disable_smc_personalities.py" "$B/xkc-linked.bin" "$B/t1.bin"
python3 -I "$P/add_usb_ports_to_driver.py" "$B/t1.bin" "$B/t2.bin"
python3 -I "$P/add_usb_portmap.py" "$B/t2.bin" "$B/t3.bin"
python3 -I "$P/patch_apfs_aks_wait.py" "$B/t3.bin" "$B/t4.bin"
python3 -I "$P/undefer_hid.py" "$B/t4.bin" "$WORK/esp/anathema/xkc.bin"
rm -f "$B/t1.bin" "$B/t2.bin" "$B/t3.bin" "$B/t4.bin"
echo "kext collection: $WORK/esp/anathema/xkc.bin ($(shasum -a 256 "$WORK/esp/anathema/xkc.bin" | cut -c1-16))"
