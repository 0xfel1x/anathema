#!/bin/sh
exec > /dev/console 2>&1
say() { echo "m27diag: $*"; }
say "up $(/bin/date)"
/bin/launchctl bootout system/com.apple.bluetoothd 2>&1 && say "bluetoothd out"
/bin/sleep 30
/bin/cp /System/Library/CoreServices/Finder.app/Contents/MacOS/Finder /usr/local/bin/lwF
B=/System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow
for p in /usr/local/bin/h0 /usr/local/bin/h1 /usr/local/bin/h2 /usr/local/bin/lwF /usr/local/bin/lwG /usr/local/bin/lwH $B; do
  [ -f "$p" ] || { say "missing $p"; continue; }
  /usr/local/bin/exitwhy "$p" 2>&1 | /usr/bin/cut -c1-240
done
/usr/bin/otool -l $B 2>/dev/null | /usr/bin/grep -c LC_SEGMENT_64 | /usr/bin/sed 's/^/m27diag: installed lw segs /'
/usr/bin/lipo -info $B 2>&1 | /usr/bin/sed 's/^/m27diag: /'
say "end"
