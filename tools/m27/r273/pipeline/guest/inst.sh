#!/bin/sh
#INST-M27
# m27 pipeline install script. Runs as root in the install helper guest (the Tahoe recovery-style root on
# ws_inst.img, started by its diag.sh hook, which runs MiB 0 of the INST disk when it starts with #INST-M27).
# INST disk layout (all MiB aligned, offsets filled in by 60-inst.sh):
#   MiB 0            this script
#   @MAIN_MB@        the 27.3 x86_64 root tar (build_root.py)                    @MAIN_LEN@ MiB
#   @OVL_MB@         Tahoe stand-ins, second batch (build_overlay.py)             @OVL_LEN@ MiB
#   @SIG_MB@         re-signed stand-ins (build_signed.py)                        @SIG_LEN@ MiB
#   @PAY_MB@         payload: patched caches, generated binaries, apply.sh       @PAY_LEN@ MiB
# The TARGET disk is a blank APFS volume named M27 made on the Mac (erasing in the guest fails: device busy).
exec > /dev/console 2>&1
say() { echo "inst: $*"; }
say "start $(date)"
INST="$1"
R=$(echo "$INST" | /usr/bin/sed "s#/dev/disk#/dev/rdisk#")
MP=/Volumes/M27
i=0
while [ ! -d "$MP/." ] && [ $i -lt 30 ]; do /usr/sbin/diskutil mount M27 2>&1; /bin/sleep 4; i=$((i + 1)); done
[ -d "$MP" ] || { say "FAIL M27 not mounted"; say "DONE FAIL"; exit 1; }
/usr/sbin/diskutil enableOwnership "$MP" 2>&1
/sbin/mount | /usr/bin/grep M27
seg() { # name startMiB lenMiB
	say "untar $1 $(date)"
	/bin/dd if="$R" bs=1m skip=$2 count=$3 2>/dev/null | /usr/bin/tar -xpf - -C "$MP" 2>&1 | /usr/bin/tail -20
}
seg main @MAIN_MB@ @MAIN_LEN@
seg overlay @OVL_MB@ @OVL_LEN@
seg signed @SIG_MB@ @SIG_LEN@
say "payload $(date)"
W=/tmp/m27pay; /bin/rm -rf $W; /bin/mkdir -p $W
/bin/dd if="$R" bs=1m skip=@PAY_MB@ count=@PAY_LEN@ 2>/dev/null | /usr/bin/tar -xpf - -C $W 2>&1 | /usr/bin/tail -5
/bin/sh $W/apply.sh "$MP" 2>&1 | /usr/bin/sed 's/^/apply: /'
/bin/sync
say "UUID $(/usr/sbin/diskutil info "$MP" | /usr/bin/sed -n 's/.*Volume UUID: *//p')"
/bin/df -h "$MP"
say "DONE $(date)"
exit 0
