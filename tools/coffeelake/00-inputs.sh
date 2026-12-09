#!/bin/bash
# Step 0: the inputs that can be fetched without a licence prompt.
#   - Kernel Debug Kits 25G342 (Tahoe 26.7.3: Intel kexts) and 26B131 (27.2.1: the kernel and its libkern kexts),
#     from dortania/KdkSupportPkg, pinned like crates/anathema-media/src/kdk/pin.rs, unpacked by anathema-media.
#   - the Ethernet kexts (RealtekRTL8111 for the test machine's RTL8111, IntelMausi for boards with an I219), built by the m27 branch's thirdparty-net/build.sh.
# The Tahoe installer is not fetched here: download it yourself (step 1 says how) and accept Apple's licence.
# Out: $WORK/kdk/k_<build>/kdk_files, $WORK/net
# Env: M27  a checkout of summythq/anathema's m27-273 branch (tested at 5729121)
. "$(dirname "$0")/lib.sh"
need M27
MEDIA=${MEDIA:-$M27/target/release/anathema-media}
[ -x "$MEDIA" ] || (cd "$M27" && cargo build --release -p anathema-media)
K=$WORK/kdk
get() {
	local build=$1 url=$2 size=$3 sha=$4 f
	f=$K/dl-$build/$(basename "$url")
	[ -d "$K/k_$build/kdk_files/System/Library/Extensions" ] && { echo "[$build] already unpacked"; return; }
	mkdir -p "$K/dl-$build"
	curl -sSfL -C - --retry 5 -o "$f" "$url" || die "[$build] download failed"
	[ "$(stat -f %z "$f")" = "$size" ] || die "[$build] size $(stat -f %z "$f") != $size"
	[ "$(shasum -a 256 "$f" | cut -d' ' -f1)" = "$sha" ] || die "[$build] sha256 mismatch"
	rm -rf "$K/k_$build"; mkdir -p "$K/k_$build"
	"$MEDIA" kdk extract "$f" "$K/k_$build/kdk_files" > "$K/k_$build/extract.log" 2>&1 || die "[$build] extract failed, see $K/k_$build/extract.log"
	echo "[$build] unpacked"
}
get 25G342 https://github.com/dortania/KdkSupportPkg/releases/download/25G342/Kernel_Debug_Kit_26.7.3_build_25G342.dmg \
	1181028172 219f27c7e039b6ab3426496e0d5852d55a31d00b3d3984d855cba04377c5dba0
get 26B131 https://github.com/dortania/KdkSupportPkg/releases/download/26B131/Kernel_Debug_Kit_27.2.1_build_26B131.dmg \
	1251401698 287377a4c52ae3ad04476a35195fc143129a18a2d34cd585cbec7b35cfc42c81
[ -d "$WORK/net/IntelMausiEthernet.kext" ] || "$M27/tools/m27/kext/thirdparty-net/build.sh" "$WORK/net"
ls -d "$WORK/net/"*.kext
