#!/bin/bash
# The whole m27 27.3 pipeline, in order. Steps skip work that is already done where they can.
# usage: TAHOE=/path/to/Install\ macOS\ Tahoe.app ./run.sh [FROM]   e.g. ./run.sh 50 to restart at 50-payload
set -euo pipefail
cd "$(dirname "$0")"
FROM=${1:-00}
for s in 00-preflight 10-tahoe 20-exports 30-root 40-aot 50-payload 60-target 70-stick 80-install 90-boot; do
	[ "${s:0:2}" \< "${FROM:0:2}" ] && continue
	echo "=== $s"; ./$s.sh
done
