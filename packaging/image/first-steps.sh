#!/bin/bash
# Runs inside the new system while the image is built.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

apt-get install -y /tmp/talkos.deb
rm -f /tmp/talkos.deb /tmp/first-steps.sh

locale-gen en_US.UTF-8
update-locale LANG=en_US.UTF-8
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
# There is no package archive on the stick, so casper needn't look for one.
rm -f /usr/share/initramfs-tools/scripts/casper-bottom/41apt_build_cache_cdrom
update-initramfs -u -k all
apt-get clean
rm -rf /var/lib/apt/lists/*
