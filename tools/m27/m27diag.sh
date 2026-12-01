#!/bin/sh
exec > /dev/console 2>&1
say() { echo "m27diag: $*"; }
say "up $(/bin/date)"
/bin/launchctl bootout system/com.apple.bluetoothd 2>&1 && say "bluetoothd out"
/bin/sleep 30
ps_ui() { /bin/ps -axo pid,etime,comm | /usr/bin/grep -E "loginwindow|SystemUIServer|Dock|Finder|/mds|WindowServer" | /usr/bin/grep -v grep | /usr/bin/cut -c1-150 | /usr/bin/sed "s/^/m27diag: ps /"; }
ps_ui
/bin/launchctl list 2>/dev/null | /usr/bin/grep -i -E "loginwindow|SystemUIServer|mds|WindowServer" | /usr/bin/sed "s/^/m27diag: lc /"
/bin/sleep 60
say "after 60s"
ps_ui
/bin/launchctl list 2>/dev/null | /usr/bin/grep -i -E "loginwindow|SystemUIServer|mds" | /usr/bin/sed "s/^/m27diag: lc /"
say "end"
