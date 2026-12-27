#!/bin/sh
set -e
if [ "$1" = configure ] && command -v systemctl >/dev/null; then
    # Start with the desktop, for every account on this computer.
    systemctl --global enable talkosd.service >/dev/null 2>&1 || true
    systemctl daemon-reload >/dev/null 2>&1 || true
    systemctl enable --now talkos-lock.socket >/dev/null 2>&1 || true
    # After an update, whoever is signed in gets the new version as soon as
    # nothing is going on. The update itself may have been started from
    # TalkOS, and restarting it now would cut that off halfway.
    if [ -n "$2" ]; then
        # Who gave this permission gave it for what it says now, or for more.
        rule=/etc/polkit-1/rules.d/50-talkos-housekeeping.rules
        if [ -f "$rule" ]; then
            install -m 644 /usr/share/talkos/housekeeping.rules "$rule" || true
        fi
        restart=true
        for dir in /run/user/*/systemd; do
            who=$(id -un "$(basename "$(dirname "$dir")")" 2>/dev/null) || continue
            systemctl --user -M "$who@" daemon-reload >/dev/null 2>&1 || true
            restart="$restart; systemctl --user -M $who@ try-restart talkosd.service"
        done
        # From 0.4.2 on it notices by itself. One from before that is
        # restarted when apt is done.
        if dpkg --compare-versions "$2" lt 0.4.2; then
            busy=$PPID
            up=$busy
            while [ "${up:-1}" -gt 1 ]; do
                case $(cat "/proc/$up/comm" 2>/dev/null) in
                dpkg | apt | apt-get | aptitude) busy=$up ;;
                esac
                up=$(sed -n 's/^PPid:[[:space:]]*//p' "/proc/$up/status" 2>/dev/null)
            done
            systemd-run --quiet --collect --no-block /bin/sh -c \
                "while [ -d /proc/$busy ]; do sleep 1; done; sleep 2; $restart" \
                >/dev/null 2>&1 || sh -c "$restart" >/dev/null 2>&1 || true
        fi
    fi
fi
exit 0
