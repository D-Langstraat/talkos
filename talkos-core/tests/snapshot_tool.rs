//! The part that runs as administrator, against a pretend system in a
//! folder, with a pretend Timeshift. Nothing here touches the real one.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output};

const TOOL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../packaging/snapshot.sh");

/// Makes, lists and deletes the way Timeshift does, as far as it is used.
const TIMESHIFT: &str = r#"#!/bin/bash
all=$ROOT/timeshift/snapshots
echo "$*" >> "$ROOT/../asked"
case $1 in
--list)
    n=0
    for one in "$all"/*/; do
        [ -d "$one" ] || continue
        c=$(sed -nE 's/.*"comments" : "(.*)".*/\1/p' "$one/info.json")
        echo "$n    >  $(basename "$one")  O     $c"
        n=$((n + 1))
    done
    ;;
--create)
    [ -e "$ROOT/../broken" ] && { echo "E: the disk is broken"; exit 1; }
    printf '  1.20%% complete (00:01:00 remaining)\r 55.0%% complete (00:00:02 remaining)\r'
    n=$(($(cat "$ROOT/../clock" 2>/dev/null || echo 10) + 1))
    echo $n > "$ROOT/../clock"
    one=$all/$(date +%Y-%m-%d)_00-00-$n
    mkdir -p "$one/localhost"
    for part in usr etc home boot; do
        [ ! -e "$ROOT/$part" ] || cp -a "$ROOT/$part" "$one/localhost/"
    done
    rm -rf "$one"/localhost/home/*/*
    printf '%s\n' '/home/*/**' '/timeshift/*' > "$one/exclude.list"
    echo "{ \"comments\" : \"$4\" }" > "$one/info.json"
    ;;
--delete)
    grep -qsx "$3" "$ROOT/../stuck" && exit 1
    rm -r "${all:?}/$3"
    ;;
esac
"#;

struct Pretend {
    dir: tempfile::TempDir,
}

impl Pretend {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let new = Self { dir };
        for folder in ["root/usr/bin", "root/etc", "root/home/sam", "bin"] {
            fs::create_dir_all(new.at(folder)).unwrap();
        }
        new.write("root/usr/bin/tool", "old");
        new.write("root/etc/hosts", "old");
        new.write("root/home/sam/letter", "dear");
        new.write("waiting", "Inst cowsay [3.03] (3.04)\n");
        new.program("timeshift", TIMESHIFT);
        new.program("findmnt", "#!/bin/bash\necho 1234-abcd\n");
        new.program("plymouth", "#!/bin/bash\n");
        new.program(
            "apt-get",
            "#!/bin/bash\ncat \"$ROOT/../waiting\" 2>/dev/null\n",
        );
        new.program(
            "df",
            "#!/bin/bash\necho x\necho \"x x x $(cat \"$ROOT/../free\" 2>/dev/null || echo 99000000) x\"\n",
        );
        new
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.at(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.at(name)).unwrap_or_default()
    }

    fn program(&self, name: &str, text: &str) {
        let at = self.at(&format!("bin/{name}"));
        fs::write(&at, text).unwrap();
        fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        let path = std::env::var("PATH").unwrap();
        Command::new("bash")
            .arg(TOOL)
            .args(args)
            .env("PATH", format!("{}:{path}", self.at("bin").display()))
            .env("ROOT", self.at("root"))
            .env("TALKOS_ROOT", self.at("root"))
            .env("TALKOS_STATE", self.at("state"))
            .env("TALKOS_TIMESHIFT", self.at("set"))
            .env("TALKOS_MOUNTS", self.at("mounts"))
            .output()
            .unwrap()
    }

    fn snapshots(&self) -> Vec<String> {
        let all = fs::read_dir(self.at("root/timeshift/snapshots"));
        let all = all.into_iter().flatten().flatten();
        let mut names: Vec<_> = all
            .map(|one| one.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn said(output: &Output) -> String {
    let both = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&both).into_owned()
}

#[test]
fn one_is_made_and_the_oldest_of_its_own_go() {
    let p = Pretend::new();
    let made = p.run(&["make", "asked"]);
    // For whoever watches: how far it is.
    let shown = String::from_utf8_lossy(&made.stderr).into_owned();
    assert!(
        shown.contains("\r1%") && shown.contains("\r55%"),
        "{shown:?}"
    );
    assert!(made.status.success(), "{}", said(&made));
    assert!(p.read("set/timeshift.json").contains("1234-abcd"));
    // A new one is good enough for a while.
    let again = p.run(&["make", "updates", "1000"]);
    assert!(said(&again).contains("already"), "{}", said(&again));
    assert_eq!(p.snapshots().len(), 1);
    for _ in 0..5 {
        assert!(p.run(&["make", "updates"]).status.success());
    }
    // The three newest, and the one that was asked for.
    let names = p.snapshots();
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names[0].ends_with("11"), "{names:?}");
    assert_eq!(p.read("state/list").lines().count(), 4);
    assert!(p.read("state/list").contains(" asked for\n"));
}

#[test]
fn someones_own_settings_and_snapshots_stay() {
    let p = Pretend::new();
    fs::create_dir_all(p.at("set")).unwrap();
    let own = "{ \"backup_device_uuid\" : \"their-own\" }";
    p.write("set/timeshift.json", own);
    fs::create_dir_all(p.at("root/timeshift/snapshots/2020-01-01_00-00-00")).unwrap();
    p.write(
        "root/timeshift/snapshots/2020-01-01_00-00-00/info.json",
        "{ \"comments\" : \"mine\" }",
    );
    assert!(p.run(&["make", "asked"]).status.success());
    assert_eq!(p.read("set/timeshift.json"), own);
    assert!(!p.run(&["forget", "2020-01-01_00-00-00"]).status.success());
    assert!(p.run(&["forget", "all"]).status.success());
    assert_eq!(p.snapshots(), ["2020-01-01_00-00-00"]);
}

#[test]
fn without_room_or_with_a_broken_disk_it_says_so_and_stops() {
    let p = Pretend::new();
    p.write("free", "1000");
    let out = p.run(&["make", "updates"]);
    assert!(!out.status.success());
    assert!(said(&out).contains("enough room"), "{}", said(&out));
    p.write("free", "99000000");
    p.write("broken", "");
    let out = p.run(&["make", "updates"]);
    assert!(!out.status.success());
    assert!(said(&out).contains("disk is broken"), "{}", said(&out));
}

#[test]
fn no_snapshot_for_an_update_that_brings_nothing() {
    let p = Pretend::new();
    p.write("waiting", "");
    let out = p.run(&["make", "updates", "1"]);
    assert!(out.status.success());
    assert!(said(&out).contains("Nothing is new"), "{}", said(&out));
    assert!(p.snapshots().is_empty());
    // Asked for by itself, it's made all the same.
    assert!(p.run(&["make", "asked"]).status.success());
    assert_eq!(p.snapshots().len(), 1);
}

#[test]
fn before_updates_only_when_switched_on_and_something_waits() {
    let p = Pretend::new();
    p.write("waiting", "Inst cowsay [3.03] (3.04)\n");
    assert!(p.run(&["before-updates"]).status.success());
    assert!(p.snapshots().is_empty());
    assert!(p.run(&["on"]).status.success());
    p.write("waiting", "");
    assert!(p.run(&["before-updates"]).status.success());
    assert!(p.snapshots().is_empty());
    p.write("waiting", "Inst cowsay [3.03] (3.04)\n");
    // No snapshot, no update. The reason waits for the next hello.
    p.write("free", "1000");
    assert!(!p.run(&["before-updates"]).status.success());
    assert!(p.read("state/problem").contains("enough room"));
    p.write("free", "99000000");
    assert!(p.run(&["before-updates"]).status.success());
    assert_eq!(p.snapshots().len(), 1);
    assert!(!p.at("state/problem").exists());
    assert!(p.run(&["off"]).status.success());
    assert!(!p.at("state/on").exists());
}

#[test]
fn the_system_goes_back_and_the_home_folders_stay() {
    let p = Pretend::new();
    assert!(p.run(&["make", "updates"]).status.success());
    let old = p.snapshots()[0].clone();
    p.write("root/usr/bin/tool", "newer and broken");
    p.write("root/usr/bin/extra", "new");
    fs::remove_file(p.at("root/etc/hosts")).unwrap();
    p.write("root/home/sam/letter", "dear you");
    p.write("root/home/sam/photo", "sea");
    // Two who came later, and one hasn't put anything in there yet.
    fs::create_dir_all(p.at("root/home/ana")).unwrap();
    p.write("root/home/ana/list", "tea");
    fs::create_dir_all(p.at("root/home/ben")).unwrap();

    let out = p.run(&["back", &old]);
    assert!(out.status.success(), "{}", said(&out));
    // Nothing has happened yet, and there is a way back from going back.
    assert_eq!(p.read("root/usr/bin/tool"), "newer and broken");
    assert_eq!(p.snapshots().len(), 2);
    assert!(p.at("root/system-update").is_symlink());

    assert!(p.run(&["go-back"]).status.success());
    assert_eq!(p.read("root/usr/bin/tool"), "old");
    assert_eq!(p.read("root/etc/hosts"), "old");
    assert!(!p.at("root/usr/bin/extra").exists());
    assert_eq!(p.read("root/home/sam/letter"), "dear you");
    assert_eq!(p.read("root/home/sam/photo"), "sea");
    assert_eq!(p.read("root/home/ana/list"), "tea");
    assert!(p.at("root/home/ben").is_dir());
    assert_eq!(p.snapshots().len(), 2);
    assert_eq!(p.read("state/went"), format!("{old} done\n"));
    assert!(!p.at("root/system-update").is_symlink());

    // Called again, it does nothing at all.
    p.write("root/usr/bin/tool", "newer");
    assert!(p.run(&["go-back"]).status.success());
    assert_eq!(p.read("root/usr/bin/tool"), "newer");
}

/// A drive for photos that got a place in the system after the snapshot was
/// made. Going back would have taken everything on it.
#[test]
fn a_drive_that_came_later_keeps_all_that_is_on_it() {
    let p = Pretend::new();
    p.write("mounts", "/dev/sda2 / ext4 rw 0 0\n");
    fs::create_dir_all(p.at("root/boot")).unwrap();
    p.write("root/boot/kernel", "old");
    assert!(p.run(&["make", "asked"]).status.success());
    let old = p.snapshots()[0].clone();
    for folder in ["root/photos/2026", "root/my data [old]", "root/away"] {
        fs::create_dir_all(p.at(folder)).unwrap();
    }
    p.write("root/photos/2026/sea", "blue");
    p.write("root/my data [old]/letter", "dear");
    p.write("root/boot/kernel", "newer and broken");
    p.write("root/boot/extra", "new");
    let mounts = "/dev/sda2 / ext4 rw 0 0\n/dev/sda1 /boot ext4 rw 0 0\n\
        /dev/sdb1 /photos ext4 rw 0 0\n/dev/sdc1 /my\\040data\\040[old] ext4 rw 0 0\n";
    p.write("mounts", mounts);
    // Known to the system, and just not there.
    p.write(
        "root/etc/fstab",
        "# drives\nUUID=77 /away ext4 nofail 0 2\n",
    );

    assert!(p.run(&["back", &old]).status.success());
    assert!(p.run(&["go-back"]).status.success());
    assert_eq!(p.read("root/photos/2026/sea"), "blue");
    assert_eq!(p.read("root/my data [old]/letter"), "dear");
    assert!(p.at("root/away").is_dir());
    // This one is a drive of its own too, and part of the system.
    assert_eq!(p.read("root/boot/kernel"), "old");
    assert!(!p.at("root/boot/extra").exists());
}

#[test]
fn it_never_goes_back_to_something_that_isnt_whole() {
    let p = Pretend::new();
    assert!(p.run(&["make", "updates"]).status.success());
    let name = p.snapshots()[0].clone();
    for wrong in ["", "all", "../../etc", "2020-01-01_00-00-00"] {
        assert!(!p.run(&["back", wrong]).status.success(), "{wrong}");
    }
    assert!(!p.at("root/system-update").is_symlink());
    assert!(p.run(&["back", &name]).status.success());
    // Gone meanwhile: the system stays as it is, and the next start is an
    // ordinary one.
    fs::remove_dir_all(p.at(&format!("root/timeshift/snapshots/{name}/localhost/usr"))).unwrap();
    assert!(!p.run(&["go-back"]).status.success());
    assert_eq!(p.read("root/usr/bin/tool"), "old");
    assert!(!p.at("root/system-update").is_symlink());
    // Someone else's wish at the next start is none of its business.
    symlink("/var/lib/other", p.at("root/system-update")).unwrap();
    assert!(p.run(&["go-back"]).status.success());
    assert!(p.at("root/system-update").is_symlink());
}

#[test]
fn one_that_stays_is_named() {
    let p = Pretend::new();
    for _ in 0..3 {
        assert!(p.run(&["make", "asked"]).status.success());
    }
    let first = p.snapshots()[0].clone();
    p.write("stuck", &format!("{first}\n"));
    let out = p.run(&["forget", "all"]);
    assert!(!out.status.success(), "the last one went, the first didn't");
    assert!(said(&out).contains(&format!("I couldn't remove {first}.")));
    assert_eq!(p.snapshots(), [first]);
}

/// Going back to those isn't built, so nobody is told that they are safe.
#[test]
fn btrfs_snapshots_from_before_are_refused_at_once() {
    let p = Pretend::new();
    fs::create_dir_all(p.at("set")).unwrap();
    let own = "{ \"backup_device_uuid\" : \"their-own\", \"btrfs_mode\" : \"true\" }";
    p.write("set/timeshift.json", own);
    for order in [&["make", "asked"][..], &["on"]] {
        let out = p.run(order);
        assert!(!out.status.success());
        assert!(said(&out).contains("RSYNC"), "{}", said(&out));
    }
    assert!(p.snapshots().is_empty() && !p.at("state/on").exists());
    assert_eq!(p.read("set/timeshift.json"), own);
}
