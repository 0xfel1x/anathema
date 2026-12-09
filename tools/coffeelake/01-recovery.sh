#!/bin/bash
# Step 1: the recovery disk image. Apple's x86_64 recovery BaseSystem from the user's own Tahoe 26.7.3 (25G342)
# installer, with the team's helper edits, made by the m27 pipeline's mk_helper_mac.sh (no VM, no root).
# Out: $WORK/ws_inst.img (GPT: empty ESP + the APFS container) and $WORK/recovery.apfs (that container alone,
# read by step 3).
# Env: M27            a checkout of summythq/anathema's m27-273 branch (tested at 5729121)
#      SHAREDSUPPORT  the 25G342 installer's SharedSupport.dmg (or anything mk_helper_mac.sh takes as TAHOE)
. "$(dirname "$0")/lib.sh"
need M27 SHAREDSUPPORT
MEDIA=${MEDIA:-$M27/target/release/anathema-media}
[ -x "$MEDIA" ] || (cd "$M27" && cargo build --release -p anathema-media)
TAHOE="$SHAREDSUPPORT" MEDIA="$MEDIA" WORK="$WORK" "$M27/tools/m27/r273/pipeline/mk_helper_mac.sh" "$WORK/ws_inst.img"
# p2 of gpt_wrap.py's disk: the container at sector 411648, as long as its superblock says
python3 -I - "$WORK/ws_inst.img" "$WORK/recovery.apfs" <<'EOF'
import struct, sys
with open(sys.argv[1], 'rb') as src, open(sys.argv[2], 'wb') as dst:
    src.seek(411648 * 512)
    sb = src.read(4096)
    assert sb[32:36] == b'NXSB', 'no APFS container at sector 411648'
    bs, n = struct.unpack_from('<IQ', sb, 36)
    src.seek(411648 * 512)
    left = bs * n
    while left:
        b = src.read(min(left, 16 << 20))
        assert b, 'image ends inside the container'
        dst.write(b)
        left -= len(b)
EOF
echo "recovery image: $WORK/ws_inst.img, container: $WORK/recovery.apfs"
