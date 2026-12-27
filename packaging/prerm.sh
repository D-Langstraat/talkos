#!/bin/sh
set -e
if [ "$1" = remove ] && command -v systemctl >/dev/null; then
    rm -f /etc/polkit-1/rules.d/50-talkos-housekeeping.rules
    # They update by themselves again when it was TalkOS that held them.
    if [ -e /var/lib/talkos/holds-the-snaps ]; then
        snap refresh --unhold >/dev/null 2>&1 || true
        rm -f /var/lib/talkos/holds-the-snaps
    fi
    systemctl --global disable talkosd.service >/dev/null 2>&1 || true
    for dir in /run/user/*/systemd; do
        who=$(id -un "$(basename "$(dirname "$dir")")" 2>/dev/null) || continue
        systemctl --user -M "$who@" stop talkosd.service >/dev/null 2>&1 || true
    done
    # The rules about folders go with it. The folders stay as they are.
    systemctl disable --now talkos-lock.socket >/dev/null 2>&1 || true
    for rules in /var/lib/talkos-lock/*; do
        [ -f "$rules" ] || continue
        apparmor_parser --remove "$rules" >/dev/null 2>&1 || true
    done
    rm -rf /var/lib/talkos-lock
fi
exit 0
