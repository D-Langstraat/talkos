#!/bin/bash
# ============================================================================
# File: packaging/image/first-steps.sh
# Module: First Steps of the Image (runs inside the new system)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# Runs inside the new system while the image is built. build-image.sh copies
# it there and starts it with chroot, so "/" is the new system here and not
# the computer that builds it.
#
# It installs the TalkOS package, sets the language and the services, gives
# the stick its user, and cleans up what is not needed on a stick.
# ============================================================================

set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

# apt takes a package file when it is given as a path, and gets what the package
# needs along with it.
apt-get install -y /tmp/talkos.deb
rm -f /tmp/talkos.deb /tmp/first-steps.sh

locale-gen en_US.UTF-8
update-locale LANG=en_US.UTF-8
# Reads the override files in again, so that the defaults for the stick count.
glib-compile-schemas /usr/share/glib-2.0/schemas
systemctl enable gdm3 NetworkManager systemd-resolved

# The user of the stick, made by casper at every start.
cat > /etc/casper.conf <<CASPER
export USERNAME="talkos"
export USERFULLNAME="TalkOS"
export HOST="talkos"
export BUILD_SYSTEM="Ubuntu"
export FLAVOUR="talkos"
CASPER
echo talkos > /etc/hostname
# TalkOS is based on Ubuntu and isn't Ubuntu, so its logo doesn't show while
# starting. These are two empty pictures.
for logo in watermark bgrt-fallback; do
    base64 -d > "/usr/share/plymouth/themes/spinner/$logo.png" <<< "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGNgAAIAAAUAAXpeqz8AAAAASUVORK5CYII="
done

# There is no package archive on the stick, so casper needn't look for one.
rm -f /usr/share/initramfs-tools/scripts/casper-bottom/41apt_build_cache_cdrom
update-initramfs -u -k all
apt-get clean
rm -rf /var/lib/apt/lists/*

# END OF FILE
