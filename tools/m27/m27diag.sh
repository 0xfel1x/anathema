#!/bin/sh
exec > /dev/console 2>&1
say() { echo "m27diag: $*"; }
say "up $(/bin/date)"
/bin/sleep 20
/bin/ps -axo pid,etime,comm | /usr/bin/grep -E "loginwindow|SystemUIServer|Dock|Finder|WindowServer" | /usr/bin/grep -v grep | /usr/bin/cut -c1-150 | /usr/bin/sed "s/^/m27diag: ps /"
/usr/bin/log show --last 20m --info --style compact --predicate 'process == "WindowServer"' 2>&1 | /usr/bin/grep -i -E "IOPresent|compositor|acquire map|online enabled|WSAA|DisplayPipe|flush|VRAM|vram" | /usr/bin/grep -v -E "Volatiliz|defaults|iohid|BackBoard" | /usr/bin/head -20 | /usr/bin/cut -c1-210 | /usr/bin/sed "s/^/m27diag: ws /"
/usr/bin/log show --last 20m --style compact --predicate 'process == "loginwindow"' 2>&1 | /usr/bin/grep -E "login state|No windows|SessionStateMonitor" | /usr/bin/tail -8 | /usr/bin/cut -c1-210 | /usr/bin/sed "s/^/m27diag: lw /"
say "end"
