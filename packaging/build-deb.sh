#!/bin/bash
# Build the TalkOS package for Ubuntu. Run it from anywhere:
#
#     packaging/build-deb.sh [output folder]
#
# Build on the oldest Ubuntu you want to support: a package built on 24.04
# also runs on 26.04, but not the other way round.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
out=$(realpath -m "${1:-$root/target}")
cd "$root"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' talkos-service/Cargo.toml | head -1)
# A part that comes before the whole version is older than it.
version=${version/-/\~}
arch=$(dpkg --print-architecture)
target=${CARGO_TARGET_DIR:-$root/target}

cargo build --release --locked -p talkos-service -p talkos-overlay

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"

for program in talkos talkosd talkos-overlay; do
    install -D -m 755 -s "$target/release/$program" "$stage/usr/bin/$program"
done
install -D -m 644 packaging/talkos-ollama.service \
    "$stage/usr/lib/systemd/user/talkos-ollama.service"
install -D -m 644 packaging/talkosd.service "$stage/usr/lib/systemd/user/talkosd.service"
for entry in talkos talkos-settings; do
    install -D -m 644 "packaging/$entry.desktop" "$stage/usr/share/applications/$entry.desktop"
done
icons="$stage/usr/share/icons/hicolor"
install -D -m 644 packaging/icons/talkos.svg "$icons/scalable/apps/talkos.svg"
for size in 16 24 32 48 64 128 256; do
    install -D -m 644 "packaging/icons/talkos-$size.png" "$icons/${size}x$size/apps/talkos.png"
done
extension="usr/share/gnome-shell/extensions/desktop@talkos"
for file in extension.js arrivals.js arrow.js desktops.js own.js size.js taco.js ways.js metadata.json stylesheet.css; do
    install -D -m 644 "packaging/desktop@talkos/$file" "$stage/$extension/$file"
done
install -D -m 644 packaging/desktop@talkos/schemas/org.talkos.desktop.gschema.xml \
    "$stage/usr/share/glib-2.0/schemas/org.talkos.desktop.gschema.xml"
# Only what a person hasn't chosen otherwise goes by this.
install -D -m 644 packaging/20_talkos.gschema.override \
    "$stage/usr/share/glib-2.0/schemas/20_talkos.gschema.override"
# Does nothing until someone says yes to it.
for unit in housekeeping snaps clean-up; do
    install -D -m 644 "packaging/talkos-$unit.service" \
        "$stage/usr/lib/systemd/system/talkos-$unit.service"
done
# Snapshots of the system. The service only runs when a start was asked to go
# back, and that link is there to call it.
install -D -m 755 packaging/snapshot.sh "$stage/usr/lib/talkos/snapshot"
install -D -m 755 packaging/backup.sh "$stage/usr/lib/talkos/backup"
install -D -m 644 packaging/talkos-go-back.service \
    "$stage/usr/lib/systemd/system/talkos-go-back.service"
install -d "$stage/usr/lib/systemd/system/system-update.target.wants"
ln -s ../talkos-go-back.service \
    "$stage/usr/lib/systemd/system/system-update.target.wants/talkos-go-back.service"
# Which folders the system keeps him out of. It can do nothing else.
install -D -m 755 -s "$target/release/talkos-lock" "$stage/usr/lib/talkos/lock"
for unit in talkos-lock.socket talkos-lock@.service; do
    install -D -m 644 "packaging/$unit" "$stage/usr/lib/systemd/system/$unit"
done
install -D -m 440 packaging/sudoers "$stage/etc/sudoers.d/talkos"
for file in housekeeping.conf housekeeping.rules ollama.conf; do
    install -D -m 644 "packaging/$file" "$stage/usr/share/talkos/$file"
done
install -D -m 644 packaging/copyright "$stage/usr/share/doc/talkos/copyright"

# TalkOS can read its own code to explain itself and to propose changes.
source="$stage/usr/share/talkos/source"
mkdir -p "$source"
git ls-files -z | xargs -0 cp --parents -t "$source"

install -d "$stage/DEBIAN"
install -m 755 packaging/postinst.sh "$stage/DEBIAN/postinst"
install -m 755 packaging/prerm.sh "$stage/DEBIAN/prerm"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: talkos
Version: $version
Architecture: $arch
Maintainer: The TalkOS authors <noreply@github.com>
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= 2.39), bash, git, rsync, dbus-user-session, libglib2.0-bin, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libx11-6, libxcursor1, libxi6, libxrandr2, fonts-dejavu-core | fonts-ubuntu, zstd
Recommends: at-spi2-core, espeak-ng, gir1.2-atspi-2.0, gjs, playerctl, network-manager, command-not-found, wireplumber, unattended-upgrades, gnome-user-docs, manpages, yelp
Suggests: cargo, timeshift
Section: utils
Priority: optional
Homepage: https://github.com/D-Langstraat/talkos
Description: assistant built into the desktop
 Press a key, say what you want in plain words, and it happens. TalkOS opens
 programs, finds files, changes settings, runs commands after showing them,
 explains errors from the real output, and remembers what you tell it.
 .
 It works on this computer alone. A cloud model can be turned on, and is asked
 only after the user agrees.
CONTROL

mkdir -p "$out"
dpkg-deb --root-owner-group -Zxz --build "$stage" "$out/talkos_${version}_${arch}.deb"
