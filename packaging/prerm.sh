#!/bin/sh
set -e
if [ "$1" = remove ] && command -v systemctl >/dev/null; then
    rm -f /etc/polkit-1/rules.d/50-talkos-housekeeping.rules
    systemctl --global disable talkosd.service >/dev/null 2>&1 || true
    for dir in /run/user/*/systemd; do
        who=$(id -un "$(basename "$(dirname "$dir")")" 2>/dev/null) || continue
        systemctl --user -M "$who@" stop talkosd.service >/dev/null 2>&1 || true
    done
fi
exit 0
