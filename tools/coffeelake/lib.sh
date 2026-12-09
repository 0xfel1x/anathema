# Settings and helpers shared by the tools/coffeelake steps (sourced, not run).
set -euo pipefail
PD=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=$(cd "$PD/../.." && pwd)
WORK=${WORK:-$REPO/coffeelake-work}
mkdir -p "$WORK"
# role-1 volume of Apple's 25G342 BaseSystem: the recovery root, and xargs.txt's boot-uuid
RECOVERY_UUID=799A9BDF-BE67-493C-9EA5-BF73A6EC3A0D

die() { echo "error: $*" >&2; exit 1; }
need() { local v; for v in "$@"; do [ -n "${!v:-}" ] || die "set $v (see tools/coffeelake/README.md)"; done; }
plist_get() { python3 -I -c 'import plistlib,sys; print(plistlib.loads(sys.stdin.buffer.read()).get(sys.argv[1], ""))' "$1"; }

# a disk that may be overwritten: external, USB, removable, at most 64 GB
check_stick_disk() {
	local d=$1 info bytes
	[[ "$d" =~ ^disk[0-9]+$ ]] || die "not a whole-disk identifier: '$d'"
	info=$(diskutil info "$d") || die "no disk $d"
	printf '%s\n' "$info" | grep -q 'Protocol: *USB' || die "$d is not on USB"
	printf '%s\n' "$info" | grep -q 'Device Location: *External' || die "$d is not external"
	printf '%s\n' "$info" | grep -q 'Removable Media: *Removable' || die "$d is not removable media"
	bytes=$(printf '%s\n' "$info" | sed -n 's/^ *Disk Size:.*(\([0-9]*\) Bytes).*/\1/p')
	[ -n "$bytes" ] && [ "$bytes" -le 68719476736 ] || die "$d is larger than 64 GB: not a stick"
}

# the Anathema stick: exactly one external disk with an EFI partition named ANATHEMA
find_stick() {
	local parts d
	parts=$(diskutil list external physical | awk '/EFI ANATHEMA/{print $NF}')
	[ "$(printf '%s\n' "$parts" | grep -c .)" -eq 1 ] || die "need exactly one stick with an EFI partition ANATHEMA, found: '$parts'"
	d=${parts%s1}
	check_stick_disk "$d"
	echo "$d"
}

# the recovery volume ("macOS Base System") in the APFS container on STORE (e.g. disk7s2)
base_system_volume() {
	diskutil apfs list -plist | python3 -I -c '
import plistlib, sys
for c in plistlib.loads(sys.stdin.buffer.read())["Containers"]:
    if any(p["DeviceIdentifier"] == sys.argv[1] for p in c.get("PhysicalStores", [])):
        for v in c["Volumes"]:
            if v.get("Name") == "macOS Base System": print(v["DeviceIdentifier"])
' "$1"
}
mountpoint_of() { diskutil info -plist "$1" | plist_get MountPoint; }

# the recovery image's volume has the same UUID as the stick's: never mount both at once
no_stick_attached() {
	[ "$(diskutil list external physical | grep -c 'EFI ANATHEMA' || true)" = 0 ] || die "unplug the Anathema stick first (its recovery volume has the same UUID as the image)"
}
