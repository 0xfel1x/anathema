#!/bin/bash
# Step 3: Apple's Intel GPU userspace for the recovery, staged on the Mac (nothing is written to the stick here).
# The Tahoe recovery ships the Intel kexts' on-disk bundles but none of the driver code: AppleIntelKBLGraphics
# {MTL,GL}Driver, GPUSupport and MTLCompiler live only in the full macOS x86_64h dyld cache, inside the installer's
# system cryptex (a RIDIFF10 patch that Apple's RawImagePatch turns back into the cryptex image). From the same
# installer:
#   gpu/make_stage.py   the x86_64h cache + the GPU bundles and frameworks the recovery lacks -> stage/, manifest.tsv
#   gpu/make_stage2.py  MetalPerformancePrimitives, colorsyncd and colorsync.displayservices -> stage2/, manifest2.tsv
#   gpu/patch_launchd_cache.py  launchd's framework -> XPC service table with MTLCompilerService -> launchd.plist.gpu
# Only paths the recovery does not have are staged; step 6 adds them and never overwrites anything.
# Needs about 25 GB free in $WORK while it runs (the payload pass and the cryptex), 7 GB afterwards.
# Env: M27, SHAREDSUPPORT as in step 1.
. "$(dirname "$0")/lib.sh"
need M27 SHAREDSUPPORT
MEDIA=${MEDIA:-$M27/target/release/anathema-media}
[ -f "$WORK/recovery.apfs" ] || die "missing $WORK/recovery.apfs: run 01-recovery.sh"
no_stick_attached
G=$WORK/gpu; mkdir -p "$G"
MNT=$G/mnt CMNT=$G/cmnt RMNT=$G/rmnt; mkdir -p "$MNT" "$CMNT" "$RMNT"
cleanup() {
	for v in "$RMNT"/* "$CMNT"/*; do [ -d "$v" ] && hdiutil detach -quiet "$v" 2>/dev/null; done
	hdiutil detach -quiet "$MNT" 2>/dev/null || true
}
trap cleanup EXIT
hdiutil attach -nobrowse -readonly -noverify -mountpoint "$MNT" "$SHAREDSUPPORT" > /dev/null
ZIP=$(ls -S "$MNT"/com_apple_MobileAsset_MacSoftwareUpdate/*.zip | head -1)
echo "payload: $ZIP"

# one pass over the system payload
rm -rf "$G/payload"; mkdir -p "$G/payload"
python3 -I "$M27/tools/m27/r273/pipeline/pbzx_stream.py" "$ZIP" | aa extract -d "$G/payload" \
	-include-regex '^System/Library/Extensions/(AppleIntel|AMDRadeon|AppleGVA|AppleVA|IOAccel|IOGPU|GPU)' \
	-include-regex '^System/Library/PrivateFrameworks/(GPUSupport|GPUCompiler|MTLCompiler|IOAccelerator|IOGPU|AppleGVA|AppleGVACore|IOSurfaceAccelerator)\.framework' \
	-include-regex '^System/Library/Frameworks/(Metal|OpenGL|MetalPerformanceShaders|CoreDisplay|IOSurface)\.framework' \
	-include-regex '^System/Library/xpc/' -include-regex '^System/Library/LaunchDaemons/' -include-regex '^System/Library/LaunchAgents/' \
	-include-regex '^System/Library/Frameworks/MetalPerformancePrimitives.framework' \
	-include-regex '^usr/libexec/colorsync' -include-regex '^System/Library/Sandbox/Profiles/(colorsyncd|com.apple.colorsync)' \
	-include-regex '^System/Library/ColorSync/' -include-regex '^System/Library/Frameworks/ColorSync.framework/'

# the system cryptex (holds the x86_64h cache); the patch is a full image, no input needed
[ -f "$G/cryptex-system-x86_64.dmg" ] || {
	python3 -I "$PD/gpu/ridiff_apply.py" "$ZIP" AssetData/payloadv2/image_patches/cryptex-system-x86_64 \
		"$G/cryptex-system-x86_64.ridiff" "$G/cryptex-system-x86_64.dmg"
	rm -f "$G/cryptex-system-x86_64.ridiff"
}
hdiutil attach -readonly -nobrowse -noverify -mountroot "$CMNT" "$G/cryptex-system-x86_64.dmg" > /dev/null
CRYPTEX=$(ls -d "$CMNT"/*SystemCryptex | head -1)
[ -d "$CRYPTEX/System/Library/dyld" ] || die "no dyld cache in the cryptex at $CRYPTEX"
hdiutil attach -readonly -nobrowse -noverify -imagekey diskimage-class=CRawDiskImage -mountroot "$RMNT" "$WORK/recovery.apfs" > /dev/null
REC="$RMNT/macOS Base System"
[ -d "$REC/System" ] || die "recovery volume not mounted at $REC"

python3 -I "$PD/gpu/make_stage.py" "$G/payload" "$CRYPTEX" "$REC" "$G/stage"
cp "$REC/System/Library/xpc/launchd.plist" "$G/recovery_launchd.plist"
cleanup; trap - EXIT
python3 -I "$PD/gpu/make_stage2.py" "$G/payload" "$WORK/recovery.apfs" "$MEDIA" "$G/stage2" "$G/manifest2.tsv"
ANATHEMA_MEDIA=$MEDIA RECOVERY_IMAGE=$WORK/recovery.apfs python3 -I "$PD/gpu/patch_launchd_cache.py" \
	"$G/recovery_launchd.plist" "$G/payload/System/Library/xpc/launchd.plist" "$G/manifest.tsv" "$G/launchd.plist.gpu"
awk -F'\t' '$1=="f"{s+=$3} END{printf "stage: %d entries, %.2f GB\n", NR, s/1e9}' "$G/manifest.tsv"
awk -F'\t' '$1=="f"{s+=$3} END{printf "stage2: %d entries, %.1f MB\n", NR, s/1e6}' "$G/manifest2.tsv"
echo "the cryptex image ($G/cryptex-system-x86_64.dmg, 2.5 GB) and $G/payload can go once step 6 is done"
