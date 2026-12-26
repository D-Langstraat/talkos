#!/bin/bash
# Build a USB stick image that starts straight into TalkOS.
#
#   sudo packaging/image/build-image.sh talkos_0.5.10_amd64.deb [talkos.iso]
#
# It is Ubuntu from Ubuntu's own archive, a small set of apps, and the TalkOS
# package with a bare screen from the first start. Nothing is installed on the
# computer it runs on, and everything is gone after a restart, which makes it
# a demo that resets itself. There is no installer in it yet.
#
# Put it on a stick with Startup Disk Creator, or start it in a virtual
# machine. It isn't signed, so Secure Boot has to be off.
#
# Needs: mmdebstrap squashfs-tools xorriso mtools grub-pc-bin
#        grub-efi-amd64-bin ubuntu-keyring, and about 12 GB of free space.
# RELEASE   the Ubuntu release (resolute, which is 26.04)
# MIRROR    where its packages come from
# KERNEL    linux-image-generic, or linux-image-virtual for a virtual machine
# FIRMWARE  "no" leaves out the drivers' own files, about 600 MB
# WORK      a folder with room for it
set -euo pipefail

deb=$(realpath "${1:?Which TalkOS package? See packaging/build-deb.sh}")
iso=$(realpath -m "${2:-talkos.iso}")
release=${RELEASE:-resolute}
mirror=${MIRROR:-http://archive.ubuntu.com/ubuntu}
here=$(dirname "$(realpath "$0")")

[ "$(id -u)" = 0 ] || { echo "Building a system needs administrator rights: use sudo." >&2; exit 1; }
for tool in mmdebstrap mksquashfs xorriso mformat grub-mkrescue; do
    command -v "$tool" >/dev/null || { echo "$tool is missing. The list is at the top of this file." >&2; exit 1; }
done

work=$(mktemp -d "${WORK:-/var/tmp}/talkos-image.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

packages=$(sed 's/#.*//' "$here/packages.list" | xargs | tr ' ' ',')
packages+=",${KERNEL:-linux-image-generic}"
if [ "${FIRMWARE:-yes}" = no ]; then packages+=",linux-firmware-minimal"; else packages+=",linux-firmware"; fi

echo "== Ubuntu $release and the apps"
mmdebstrap --variant=apt --components=main,restricted,universe \
    --aptopt='APT::Install-Recommends "false"' \
    --include="$packages" \
    --customize-hook="upload $deb /tmp/talkos.deb" \
    --customize-hook="sync-in $here/files /" \
    --customize-hook="upload $here/first-steps.sh /tmp/first-steps.sh" \
    --customize-hook='chroot "$1" bash /tmp/first-steps.sh' \
    "$release" "$work/root" \
    "deb $mirror $release main restricted universe" \
    "deb $mirror $release-updates main restricted universe" \
    "deb $mirror $release-security main restricted universe"

echo "== The disc"
disc="$work/disc"
mkdir -p "$disc/casper" "$disc/boot/grub" "$disc/.disk"
mv "$(ls -v "$work"/root/boot/vmlinuz-* | tail -1)" "$disc/casper/vmlinuz"
mv "$(ls -v "$work"/root/boot/initrd.img-* | tail -1)" "$disc/casper/initrd"
echo "TalkOS, based on Ubuntu $release" > "$disc/.disk/info"
cp "$here/grub.cfg" "$disc/boot/grub/grub.cfg"
du -sx --block-size=1 "$work/root" | cut -f1 > "$disc/casper/filesystem.size"
mksquashfs "$work/root" "$disc/casper/filesystem.squashfs" \
    -comp zstd -Xcompression-level "${LEVEL:-15}" -noappend -no-progress -wildcards \
    -e 'proc/*' 'sys/*' 'dev/*' 'run/*' 'tmp/*'
(cd "$disc" && find . -type f ! -name md5sum.txt -print0 | xargs -0 md5sum > md5sum.txt)
grub-mkrescue -o "$iso" "$disc" -volid TalkOS
echo "== $iso, $(du -h "$iso" | cut -f1)"
