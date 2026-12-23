#!/bin/sh
set -e
if [ "$1" = configure ] && command -v systemctl >/dev/null; then
    # Start with the desktop, for every account on this computer.
    systemctl --global enable talkosd.service >/dev/null 2>&1 || true
fi
exit 0
