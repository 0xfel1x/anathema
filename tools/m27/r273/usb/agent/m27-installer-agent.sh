#!/bin/sh
# m27-installer-agent.sh: LaunchDaemon helper (m27.installer). Root, runs at boot.
# Does nothing unless /usr/local/m27/installer-mode exists (the stick has it, the installed system does not).
# Waits for the autologin console user + Finder/Dock, then starts the M27 Installer app in that user's GUI session.
LOG=/var/log/m27-install.log
MARK=/usr/local/m27/installer-mode
APP=/usr/local/m27/M27Installer.app/Contents/MacOS/M27Installer
STARTED=/var/run/m27-install-started   # the app creates this right before it runs install-to-disk.sh

[ -e "$MARK" ] || exit 0
say() { echo "m27agent: $(/bin/date '+%F %T') $*" >>"$LOG"; }
say "installer-mode set, waiting for a console user"

n=0
while [ "$n" -lt 900 ]; do
  U=$(/usr/bin/stat -f %Su /dev/console 2>/dev/null)
  if [ -n "$U" ] && [ "$U" != root ] && { /usr/bin/pgrep -x Finder >/dev/null || /usr/bin/pgrep -x Dock >/dev/null; }; then break; fi
  /bin/sleep 1; n=$((n + 1))
done
[ "$n" -lt 900 ] || { say "gave up after 15 min: no console user / Finder / Dock"; exit 1; }
UID_=$(/usr/bin/id -u "$U")
say "console user $U (uid $UID_) after ${n}s"
/bin/sleep 3   # let the session settle (menu bar, window server)

try=1
while :; do
  /bin/rm -f "$STARTED"
  say "launching installer app (attempt $try)"
  /bin/launchctl asuser "$UID_" "$APP" >>"$LOG" 2>&1
  rc=$?
  say "installer app exited $rc"
  [ "$rc" -ne 0 ] || exit 0
  # relaunch once, but only if it died before the install started
  if [ -e "$STARTED" ] || [ "$try" -ge 2 ]; then exit "$rc"; fi
  try=$((try + 1)); /bin/sleep 5
done
