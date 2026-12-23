# A stick that starts into TalkOS

`build-image.sh` makes one file, an image for a USB stick or a virtual machine. It starts Ubuntu from Ubuntu's own packages, signs in by itself and shows the bare screen. The Super key opens TalkOS.

```bash
sudo apt install mmdebstrap squashfs-tools xorriso mtools grub-pc-bin grub-efi-amd64-bin ubuntu-keyring
packaging/build-deb.sh
sudo packaging/image/build-image.sh target/talkos_*.deb
```

It takes about 12 GB of free space and a while, most of it for downloads.

What to know:

- It runs from the stick and changes nothing on the computer. Everything is gone after a restart.
- It isn't signed, so Secure Boot has to be off.
- There is no model on it. TalkOS does without one for everything but open conversation and unusual errors.
- There is no installer yet. To keep TalkOS on a computer, install Ubuntu and then the package.

This is a first proof that the pieces fit: started in an emulator, not yet on a real computer. In a very slow emulator the sign-in screen can come up over the desktop, because GNOME takes longer to start than its sign-in service waits. Pick TalkOS there, or leave `splash` out of the start line.
