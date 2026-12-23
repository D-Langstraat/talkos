#!/bin/sh
# Shown by sudo when TalkOS runs a command that needs administrator rights.
# The password goes straight to sudo; TalkOS never sees it.
exec zenity --password --title="TalkOS needs your password" 2>/dev/null
