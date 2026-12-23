#!/bin/sh
set -e
if [ "$1" = configure ] && command -v systemctl >/dev/null; then
    # Start with the desktop, for every account on this computer.
    systemctl --global enable talkosd.service >/dev/null 2>&1 || true
    # After an update, whoever is signed in gets the new version right away.
    if [ -n "$2" ]; then
        for dir in /run/user/*/systemd; do
            who=$(id -un "$(basename "$(dirname "$dir")")" 2>/dev/null) || continue
            systemctl --user -M "$who@" daemon-reload >/dev/null 2>&1 || true
            systemctl --user -M "$who@" try-restart talkosd.service >/dev/null 2>&1 || true
        done
    fi
fi
exit 0
