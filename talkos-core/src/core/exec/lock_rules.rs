// ============================================================================
// File: talkos-core/src/core/exec/lock_rules.rs
// Module: Lock Rules (AppArmor profile)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The text of the rules that lock.rs has the kernel hold, written for
// AppArmor, the part of Ubuntu's kernel that limits single programs.
//
//   - There are three profiles: one for commands that a model wrote, one for
//     Paco himself while he works in one program, and one for what he looks
//     up with a command of his own.
//   - Words with an "@", such as @NAME, @OWN_HOME and @FOLDERS, are filled in
//     by lock.rs before the text is used.
//   - The lines inside the text that begin with "#" are comments of the
//     profile itself.
// ============================================================================

/// The rules as AppArmor reads them, with the "@" words still in them.
pub(super) const RULES: &str = r#"# A command that a model wrote runs under this. Everything a person may do,
# except the folders that are closed to it, and the ways around that.
abi <abi/4.0>,
include <tunables/global>
profile @NAME flags=(attach_disconnected,mediate_deleted) {
  file,
  capability,
  network,
  unix,
  # On the desktop's own line only what is on this list. Many programs there
  # would open, copy or start something for whoever asks.
  dbus bus=system,
  dbus (send, receive) bus=session peer=(name=org.freedesktop.DBus),
  dbus (send, receive) bus=session peer=(name=org.freedesktop.systemd1),
  dbus (send, receive) bus=session peer=(name=ca.desrt.dconf),
  dbus (send, receive) bus=session peer=(name=org.freedesktop.Notifications),
  dbus receive bus=session,
  signal,
  ptrace,
  mount,
  umount,
  userns,
  mqueue,
  io_uring,
  /** ix,
  /{usr/,}bin/systemctl cx -> systemctl,
  /{usr/,}bin/{apt,apt-get,dpkg} cx -> packages,

  audit deny /{media,run/media,mnt}/**/TalkOS\ backup/** mrwlkx,
  # The folders with a rule of their own, and those above them.
  @FOLDERS

  audit deny mount,
  audit deny umount,
  audit deny pivot_root,
  audit deny change_profile,
  audit deny userns,
  audit deny ptrace (trace, read, tracedby) peer=unconfined,

  # The disk itself, under every file.
  audit deny /dev/{sd,hd,vd,xvd,nvme,mmcblk,dm-,md,loop,nbd,zd}* rwk,
  audit deny /dev/mapper/** rwk,
  audit deny /dev/{mem,kmem,port} rw,
  audit deny /proc/kcore r,
  audit deny capability mac_admin,
  audit deny capability mac_override,
  audit deny capability sys_module,
  audit deny /sys/kernel/security/** w,
  audit deny /etc/apparmor.d/** w,

  # What Paco knows and was told, and what he may do.
  audit deny "@OWN_HOME/.local/share/talkos{,/,/**}" mrwlkx,
  audit deny "@OWN_HOME/.config/talkos{,/,/**}" wlk,

  # Somebody else who runs it: the starter of services, the clock, the next login.
  audit deny dbus send interface=org.freedesktop.systemd1.Manager member={StartTransientUnit,SetEnvironment,UnsetAndSetEnvironment},
  audit deny dbus send interface=org.freedesktop.systemd1.Manager member={LinkUnitFiles,EnableUnitFiles,EnableUnitFilesWithFlags},
  audit deny /run/user/*/systemd/** rw,
  audit deny /run/user/*/at-spi/** rw,
  audit deny /run/user/*/talkos* rw,
  audit deny /run/talkos-lock.sock rw,
  # Services that do anything for whoever may talk to them.
  audit deny /run/{docker,podman,containerd,libvirt,lxd,incus}{,/**,.sock} rw,
  audit deny /run/user/*/{docker,podman,containerd,libvirt}{,/**,.sock} rw,
  audit deny /var/{,snap/lxd/common/}lib/{lxd,incus}/** rw,
  audit deny /run/systemd/private rw,
  audit deny /run/systemd/io.systemd.Manager rw,
  audit deny /var/spool/cron/** w,
  audit deny /etc/systemd/** w,
  audit deny /usr/{bin,sbin,lib,lib32,lib64,libexec,local/lib/systemd,share/dbus-1}/** w,
  audit deny /run/systemd/system/** w,
  audit deny /etc/{crontab,cron.d/**,cron.*/**,anacrontab,rc.local,init.d/**,environment,bash.bashrc} w,
  audit deny /etc/{udev,dbus-1,polkit-1,xdg,apt/apt.conf.d,update-motd.d,NetworkManager/dispatcher.d}/** w,
  audit deny /etc/profile.d/** w,
  audit deny /etc/ld.so.* w,
  audit deny "@OWN_HOME/.{bashrc,profile,bash_profile,bash_login,bash_logout,bash_aliases,zshrc,xprofile,pam_environment}" w,
  audit deny "@OWN_HOME/.config/{autostart,systemd,environment.d}/{,**}" w,
  audit deny "@OWN_HOME/.local/share/{systemd,dbus-1,applications}/{,**}" w,
  audit deny "@OWN_HOME/.local/share/gnome-shell/extensions/**" w,

  # What installs programs also sets up what they need to start, and tells the
  # system where their parts are. The folders stay closed all the same.
  profile packages flags=(attach_disconnected,mediate_deleted) {
    file,
    capability,
    network,
    unix,
    dbus,
    signal,
    ptrace,
    /** ix,
  @FOLDERS
    audit deny "@OWN_HOME/.local/share/talkos{,/,/**}" mrwlkx,
    audit deny "@OWN_HOME/.config/talkos{,/,/**}" wlk,
    audit deny /{media,run/media,mnt}/**/TalkOS\ backup/** mrwlkx,
    audit deny mount,
    audit deny umount,
    audit deny pivot_root,
    audit deny change_profile,
    audit deny userns,
    audit deny ptrace (trace, read, tracedby) peer=unconfined,
    audit deny /dev/{sd,hd,vd,xvd,nvme,mmcblk,dm-,md,loop,nbd,zd}* rwk,
    audit deny /dev/mapper/** rwk,
    audit deny /dev/{mem,kmem,port} rw,
    audit deny /proc/kcore r,
    audit deny capability mac_override,
    audit deny capability sys_module,
    audit deny /run/talkos-lock.sock rw,
    audit deny /run/user/*/talkos* rw,
  }

  # The tool for services may talk to their keeper, and only this tool.
  # What it starts itself, like a pager, is back under the rules above.
  profile systemctl flags=(attach_disconnected,mediate_deleted) {
    /{,**} rwlk,
    /** m,
    capability,
    network,
    unix,
    dbus bus=system,
    dbus bus=session peer=(name=org.freedesktop.DBus),
    dbus bus=session peer=(name=org.freedesktop.systemd1),
    dbus receive bus=session,
    audit deny dbus send interface=org.freedesktop.systemd1.Manager member={StartTransientUnit,LinkUnitFiles,EnableUnitFiles,EnableUnitFilesWithFlags,SetEnvironment,UnsetAndSetEnvironment},
    audit deny /run/user/*/systemd/** rw,
    # As the administrator it has a line of its own that nobody could read
    # along on. It is told to take the one above.
    audit deny /run/systemd/{private,io.systemd.Manager} rw,
    audit deny /{etc,run,usr/lib,usr/local/lib}/systemd/** w,
    audit deny "@OWN_HOME/.config/systemd/{,**}" w,
    signal,
    ptrace,
    /** px -> @NAME,
  @FOLDERS
    audit deny "@OWN_HOME/.local/share/talkos{,/,/**}" mrwlkx,
    audit deny "@OWN_HOME/.config/talkos{,/,/**}" wlk,
    audit deny /run/talkos-lock.sock rw,
    audit deny change_profile,
    audit deny capability mac_admin,
    audit deny capability mac_override,
  }
}

# Paco himself, while he is at work in one program. What he starts for somebody
# is outside again, unless he says otherwise.
profile @SELF flags=(attach_disconnected,mediate_deleted) {
  /{,**} rwlk,
  /** m,
  capability,
  network,
  unix,
  dbus,
  signal,
  ptrace,
  change_profile,
  /** ux,

  @CLOSED
}

# What he looks up with a command of his own.
profile @LOOKS flags=(attach_disconnected,mediate_deleted) {
  file,
  capability,
  network,
  unix,
  dbus,
  signal,
  ptrace,
  userns,
  mount,
  umount,
  /** ix,

  @CLOSED
}
"#;

// END OF FILE
