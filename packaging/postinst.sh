#!/bin/sh
# ============================================================================
# File: packaging/postinst.sh
# Module: After Installing (package script)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# dpkg runs this as root after the files of the package are in place, for a
# new installation and for an update. It switches the services on and makes
# sure that people who are signed in get the new version.
#
#   - "$1" is what dpkg is doing. Only "configure" matters here.
#   - "$2" is the version that was there before. It is empty for a new
#     installation.
#   - Hardly anything here may make the installation fail: a computer without
#     a running systemd, like a container, can have the package too. That is
#     why most lines end with "|| true".
# ============================================================================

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
        # "restart" is a piece of shell that is built up here and only run
        # later. The first word is there so that the parts can be joined with a
        # semicolon.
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
            # Goes up from the parent process, from one program to the one that
            # started it, and remembers the last package manager it meets. That
            # is the one to wait for.
            while [ "${up:-1}" -gt 1 ]; do
                case $(cat "/proc/$up/comm" 2>/dev/null) in
                dpkg | apt | apt-get | aptitude) busy=$up ;;
                esac
                up=$(sed -n 's/^PPid:[[:space:]]*//p' "/proc/$up/status" 2>/dev/null)
            done
            # systemd-run starts the waiting outside of the package manager, so
            # this script can end now. If that does not work, the restart
            # happens right away.
            systemd-run --quiet --collect --no-block /bin/sh -c \
                "while [ -d /proc/$busy ]; do sleep 1; done; sleep 2; $restart" \
                >/dev/null 2>&1 || sh -c "$restart" >/dev/null 2>&1 || true
        fi
    fi
fi
exit 0

# END OF FILE
