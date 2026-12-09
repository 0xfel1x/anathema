#!/bin/sh
# GPU diagnosis for Coffee Lake (UHD 630) (/usr/local/bin/gpudiag.sh, started by com.anathema.gpudiag).
# v5: Metal blit/compute test (mtltest) early and late; interrupt setup of every PCI device (GFX0 included) read twice; saves to \anathema\ on the stick's EFI partition after every stage, so a stage that hangs loses nothing before it.
# Files: gpustage.txt (which stage was reached), gpudmesg0.txt, gpuearly.txt, gpudiag.txt, gpulog.txt.
D=/tmp/gpudiag; /bin/mkdir -p "$D"
save() {
	echo "$1 $(/bin/date +%T)" >> "$D/gpustage.txt"
	M=/tmp/gpudiag-esp; /bin/mkdir -p "$M"
	for d in /dev/disk[0-9]s1 /dev/disk[0-9][0-9]s1; do
		[ -e "$d" ] || continue
		/sbin/mount -t msdos "$d" "$M" 2>/dev/null || continue
		if [ -f "$M/anathema/xkc.bin" ]; then
			for f in "$D"/*.txt; do /bin/cp "$f" "$M/anathema/"; done
			/bin/sync; /sbin/umount "$M"; return 0
		fi
		/sbin/umount "$M"
	done
}
/sbin/dmesg > "$D/gpudmesg0.txt" 2>&1
save stage1-dmesg0
irq() {
	echo "== $1: PCI devices"; /usr/sbin/ioreg -l -w0 -r -c IOPCIDevice -d1 | /usr/bin/grep -E '^\+-o|"IOInterrupt|"IOPCIMSI|"IOName"|"device-id"|"vendor-id"|"IOPCIExpressLinkStatus"|"IOPowerManagement"'
	echo "== $1: MSI controller"; /usr/sbin/ioreg -l -w0 -r -c IOPCIMessagedInterruptController -d1 | /usr/bin/cut -c1-2000
	echo "== $1: framebuffer controller / framebuffers (interrupt related)"; /usr/sbin/ioreg -l -w0 -r -c AppleIntelFramebufferController -d1 | /usr/bin/cut -c1-400; /usr/sbin/ioreg -l -w0 -r -c AppleIntelFramebuffer -d1 | /usr/bin/grep -iE '^\+-o|interr|vbl|IOFBTransform|IOFBCurrentPixelCount|IOFBConfig' | /usr/bin/cut -c1-400
}
mtl() { echo "== mtltest $1 at $(/bin/date +%T)"; /usr/bin/perl -e 'alarm 45; exec @ARGV' /usr/local/bin/mtltest 2>&1; echo "exit $?"; }
mtl early > "$D/gpumtl.txt" 2>&1
save stage1a-mtl
irq start > "$D/gpuirq.txt" 2>&1
save stage1b-irq
# sample the kernel's GPU messages for 100 s before the dmesg buffer wraps
i=0
while [ $i -lt 40 ]; do
	/sbin/dmesg 2>/dev/null | /usr/bin/grep -E 'IGPU|IGFB|IGAccel|Accel|GuC|[Ss]ched|[Ii]nterrupt|MSI|[Ff]ence|[Hh]ang|Restart|[Ff]irmware|VBL|transaction|GFX0|8086' | /usr/bin/grep -v Modeset >> "$D/early.raw"
	/bin/sleep 2; i=$((i+1))
done
/usr/bin/sort -u "$D/early.raw" > "$D/gpuearly.txt"
save stage2-early
O="$D/gpudiag.txt"
{
	echo "== date"; /bin/date
	echo "== sysctl"; /usr/sbin/sysctl hw.cpusubtype hw.ncpu kern.osversion kern.bootargs
	echo "== ps"; /bin/ps axo pid,ppid,stat,etime,command | /usr/bin/grep -iE 'WindowServer|MTLCompiler|Recovery|Language|launchd' | /usr/bin/grep -v grep
	} > "$O" 2>&1
save stage3-gfx0
{
	echo "== accelerator"; /usr/sbin/ioreg -rc IntelAccelerator -d1 -w0 | /usr/bin/cut -c1-600
} >> "$O" 2>&1
save stage4-ioreg
irq later >> "$D/gpuirq.txt" 2>&1
save stage4b-irq
mtl late >> "$D/gpumtl.txt" 2>&1
save stage4c-mtl
{
	echo "== log WindowServer (last 5 min)"
	/usr/bin/log show --last 5m --style compact --predicate 'process == "WindowServer"' 2>&1 | /usr/bin/tail -300
	echo "== dmesg now (filtered)"; /sbin/dmesg 2>&1 | /usr/bin/grep -viE 'CoreAnalyticsHub|anx enter' | /usr/bin/tail -300
} >> "$O" 2>&1
save stage5-log
/usr/bin/log show --last 4m --info --style compact 2>&1 | /usr/bin/grep -viE 'CoreAnalyticsHub|anx enter' | /usr/bin/tail -60000 > "$D/gpulog.txt"
save stage6-done
echo "gpudiag: done" > /dev/console
