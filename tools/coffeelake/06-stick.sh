#!/bin/bash
# Step 6: the recovery edits on the stick (asks for your password; touches only the stick found by its
# "EFI ANATHEMA" partition).
#   1. grows the recovery's APFS container over the rest of the stick (the image ends at 1.7 GB; the GPU files are
#      6.4 GB): repairs the GPT first if it still ends where the image did
#   2. adds step 3's stage/ and stage2/ (gpu/install_gpu.py: creates only what is missing, root:wheel, every file
#      read back against its sha256; the kernel maps a dyld cache only if root owns it)
#   3. replaces launchd's service table (System/Library/xpc/launchd.plist) with step 3's, only if it is still
#      Apple's original, so launchd knows Metal's MTLCompilerService
#   4. disables analyticsd (on the test machine its IOServiceOpen of CoreAnalyticsMessenger panicked the kernel),
#      osanalyticshelper, ReportCrash.Root and bluetoothd, as summythq/anathema#34 did
# DIAG=1 also installs diag/: a launchd job that writes GPU diagnostics to \anathema\ on the stick's EFI partition
# about four minutes after each boot, and mtltest, a Metal blit and compute test.
. "$(dirname "$0")/lib.sh"
G=$WORK/gpu
for f in "$G/manifest.tsv" "$G/manifest2.tsv" "$G/launchd.plist.gpu" "$G/recovery_launchd.plist"; do
	[ -f "$f" ] || die "missing $f: run 03-gpu.sh"
done
D=$(find_stick)
STORE=${D}s2
VOL=$(base_system_volume "$STORE")
[ -n "$VOL" ] || die "no volume \"macOS Base System\" on $STORE"
[ "$(diskutil info "$VOL" | sed -n 's/^ *Volume UUID: *//p')" = "$RECOVERY_UUID" ] || die "$VOL is not the 25G342 recovery volume"
store_bytes() { diskutil info -plist "$STORE" | plist_get TotalSize; }
diskutil mount "$VOL" > /dev/null || true
MP=$(mountpoint_of "$VOL"); [ -n "$MP" ] || die "$VOL did not mount"
free_bytes() { echo $(( $(df -k "$MP" | awk 'NR==2{print $4}') * 1024 )); }
NEED=$(cat "$G/manifest.tsv" "$G/manifest2.tsv" | awk -F'\t' '$1=="f"{s+=$3} END{printf "%d", s + 400*1024*1024}')
if [ "$(free_bytes)" -lt "$NEED" ]; then
	BEFORE=$(store_bytes)
	sudo diskutil apfs resizeContainer "$STORE" 0 || true
	if [ "$(store_bytes)" -le "$BEFORE" ]; then
		# diskutil reports success even when the GPT (from the 1.7 GB image) leaves no room to grow
		printf 'y\n' | sudo diskutil repairDisk "$D"
		sudo diskutil apfs resizeContainer "$STORE" 0 || true
		[ "$(store_bytes)" -gt "$BEFORE" ] || die "the container did not grow"
	fi
	diskutil mount "$VOL" > /dev/null || true
	MP=$(mountpoint_of "$VOL")
	[ "$(free_bytes)" -ge "$NEED" ] || die "still not enough room on $VOL"
fi
sudo diskutil enableOwnership "$VOL"
diskutil info "$VOL" | grep -q 'Owners: *Enabled' || die "could not enable owners on $VOL"
sudo mount -uw "$MP"
sudo python3 -I "$PD/gpu/install_gpu.py" install "$MP" "$G/stage" "$G/manifest.tsv"
sudo python3 -I "$PD/gpu/install_gpu.py" install "$MP" "$G/stage2" "$G/manifest2.tsv"
L=$MP/System/Library/xpc/launchd.plist
if ! cmp -s "$L" "$G/launchd.plist.gpu"; then
	cmp -s "$L" "$G/recovery_launchd.plist" || die "$L is not Apple's original, left alone"
	sudo sh -c 'cat "$1" > "$2"' sh "$G/launchd.plist.gpu" "$L"
	cmp -s "$L" "$G/launchd.plist.gpu" || die "writing $L failed"
fi
echo "launchd.plist: with MTLCompilerService"
sudo python3 -I "$PD/stick/disable_daemons.py" "$MP" com.apple.analyticsd.plist com.apple.osanalytics.osanalyticshelper.plist \
	com.apple.ReportCrash.Root.plist com.apple.bluetoothd.plist
if [ "${DIAG:-0}" = 1 ]; then
	xcrun clang -fobjc-arc -arch x86_64 -mmacosx-version-min=13.0 -framework Metal -framework Foundation \
		"$PD/diag/mtltest.m" -o "$WORK/mtltest"
	codesign -s - -f "$WORK/mtltest"
	[ -d "$MP/usr/local/bin" ] || sudo mkdir -p "$MP/usr/local/bin"
	sudo install -o root -g wheel -m 755 "$PD/diag/gpudiag.sh" "$MP/usr/local/bin/gpudiag.sh"
	sudo install -o root -g wheel -m 755 "$WORK/mtltest" "$MP/usr/local/bin/mtltest"
	sudo install -o root -g wheel -m 644 "$PD/diag/com.anathema.gpudiag.plist" "$MP/System/Library/LaunchDaemons/com.anathema.gpudiag.plist"
	echo "diagnostics installed"
fi
sync
diskutil eject "$D"
echo "done: plug the stick into the PC and boot from it (F9, the USB stick)"
