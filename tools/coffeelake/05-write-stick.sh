#!/bin/bash
# Step 5: ERASES the given USB stick and writes the recovery image (step 1) plus the EFI files (step 4) to it.
#   05-write-stick.sh diskN
# Refuses anything that is not an external, removable USB disk of at most 64 GB, and asks you to type its name.
# The image's EFI partition is reformatted as FAT32 "ANATHEMA": the later steps find the stick by that name.
. "$(dirname "$0")/lib.sh"
D=${1:?usage: 05-write-stick.sh diskN   (see: diskutil list external physical)}
IMG=$WORK/ws_inst.img
[ -f "$IMG" ] || die "missing $IMG: run 01-recovery.sh"
[ -f "$WORK/esp/EFI/BOOT/BOOTX64.EFI" ] || die "missing $WORK/esp: run 04-esp.sh"
check_stick_disk "$D"
IMG_BYTES=$(stat -f %z "$IMG")
diskutil list "$D"
echo "EVERYTHING on $D will be overwritten ($(diskutil info "$D" | sed -n 's/^ *Device \/ Media Name: *//p'))."
read -r -p "Type the disk name to confirm ($D): " OK
[ "$OK" = "$D" ] || die "not confirmed, nothing written"
diskutil unmountDisk "$D"
sudo dd if="$IMG" of="/dev/r$D" bs=4m
sync
sudo cmp -n "$IMG_BYTES" "$IMG" "/dev/r$D" || die "read-back differs from the image"
diskutil unmountDisk "$D" || true
sudo newfs_msdos -F 32 -v ANATHEMA "/dev/r${D}s1"
diskutil mount "${D}s1" > /dev/null || sudo diskutil mount "${D}s1" > /dev/null
M=$(mountpoint_of "${D}s1"); [ -n "$M" ] || die "${D}s1 did not mount"
(cd "$WORK/esp" && find . -type f) | while read -r f; do
	mkdir -p "$M/$(dirname "$f")"
	COPYFILE_DISABLE=1 cp "$WORK/esp/$f" "$M/$f"
	cmp -s "$WORK/esp/$f" "$M/$f" || die "copy of $f differs"
done
sync
diskutil unmount "${D}s1"
echo "stick written; next: 06-stick.sh"
