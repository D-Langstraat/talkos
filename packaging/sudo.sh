#!/bin/sh
# TalkOS puts this first on the PATH of the commands it runs. There is no
# terminal to type a password in, so sudo is told to ask in a window. That also
# holds for sudo inside a script, whatever shell the script uses.
case "$1" in
-n | -A | -K | -k | --non-interactive | --askpass) exec /usr/bin/sudo "$@" ;;
*) exec /usr/bin/sudo -A "$@" ;;
esac
