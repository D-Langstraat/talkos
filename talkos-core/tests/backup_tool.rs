//! The part that copies someone's files to another drive, with a made-up
//! home and a folder for a drive.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const TOOL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../packaging/backup.sh");

struct Pretend {
    dir: tempfile::TempDir,
}

impl Pretend {
    fn new() -> Self {
        let new = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["drives/Blue Stick", "run"] {
            fs::create_dir_all(new.at(folder)).unwrap();
        }
        for (name, text) in [
            ("Documents/letter.txt", "dear"),
            ("Documents/two words.txt", "two"),
            (".ssh/config", "host"),
            (".ssh/id_ed25519", "a key"),
            (".local/share/talkos/memory.db", "what was said"),
            (".config/talkos/cloud.key", "a key"),
            (".mozilla/firefox/x/logins.json", "passwords"),
            (".mozilla/firefox/x/places.sqlite", "bookmarks"),
            (".cache/big", "gone tomorrow"),
        ] {
            new.write(&format!("home/{name}"), text);
        }
        new
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.at(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn drive(&self) -> String {
        self.at("drives/Blue Stick").display().to_string()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new("bash")
            .arg(TOOL)
            .args(arguments)
            .env("TALKOS_HOME", self.at("home"))
            .env("TALKOS_DATA_DIR", self.at("home/.local/share/talkos"))
            .env("TALKOS_DRIVES", self.at("drives"))
            .env("TALKOS_SAME_DRIVE", "1")
            .env("XDG_RUNTIME_DIR", self.at("run"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.at("bin").display()),
            )
            .output()
            .unwrap()
    }

    fn look(&self) -> String {
        String::from_utf8(self.run(&["look"]).stdout).unwrap()
    }

    /// Where this computer has its backup on the drive.
    fn base(&self) -> PathBuf {
        let look = self.look();
        let own = look.lines().find_map(|l| l.strip_prefix("own=")).unwrap();
        self.at("drives/Blue Stick").join(own)
    }
}

#[test]
fn the_files_go_along_and_what_opens_doors_stays() {
    let p = Pretend::new();
    assert!(p.look().contains("drive=new\t"), "{}", p.look());
    let made = p.run(&["make", &p.drive()]);
    assert!(made.status.success(), "{made:?}");
    let files = p.base().join("Files");
    for name in [
        "Documents/letter.txt",
        "Documents/two words.txt",
        ".ssh/config",
        ".mozilla/firefox/x/places.sqlite",
    ] {
        assert!(files.join(name).is_file(), "{name}");
    }
    for name in [
        ".ssh/id_ed25519",
        ".local/share/talkos",
        ".config/talkos/cloud.key",
        ".mozilla/firefox/x/logins.json",
        ".cache",
    ] {
        assert!(!files.join(name).exists(), "{name}");
    }
    let look = p.look();
    assert!(look.contains("drive=has\t") && look.contains("done=20"));
    assert!(look.contains("skipped=0") && !look.contains("working"));
}

#[test]
fn what_changed_or_went_stays_beside_it() {
    let p = Pretend::new();
    p.run(&["make", &p.drive()]);
    p.write("home/Documents/letter.txt", "dear all");
    fs::remove_file(p.at("home/Documents/two words.txt")).unwrap();
    assert!(p.run(&["make", &p.drive()]).status.success());
    let base = p.base();
    let now = fs::read_to_string(base.join("Files/Documents/letter.txt")).unwrap();
    assert_eq!(now, "dear all");
    assert!(!base.join("Files/Documents/two words.txt").exists());
    let older: Vec<_> = fs::read_dir(base.join("Older"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(older.len(), 1);
    let older = older[0].path().join("Documents");
    assert_eq!(
        fs::read_to_string(older.join("letter.txt")).unwrap(),
        "dear"
    );
    assert!(older.join("two words.txt").is_file());

    // What is too old goes, and nothing else that someone put there.
    fs::create_dir_all(base.join("Older/2020-01-01 10.00/x")).unwrap();
    fs::create_dir_all(base.join("Older/mine")).unwrap();
    p.run(&["make", &p.drive()]);
    assert!(!base.join("Older/2020-01-01 10.00").exists());
    assert!(base.join("Older/mine").exists() && older.exists());
}

#[test]
fn coming_back_writes_over_nothing() {
    let p = Pretend::new();
    let none = p.run(&["return", &p.drive()]);
    assert!(!none.status.success());
    p.run(&["make", &p.drive()]);
    p.write("home/Documents/letter.txt", "newer than that");
    fs::remove_file(p.at("home/Documents/two words.txt")).unwrap();
    let back = p.run(&["return", &p.drive()]);
    assert_eq!(String::from_utf8_lossy(&back.stdout).trim(), "back=1");
    let kept = fs::read_to_string(p.at("home/Documents/letter.txt")).unwrap();
    assert_eq!(kept, "newer than that");
    assert!(p.at("home/Documents/two words.txt").is_file());
}

/// Says that there is room only for as many older ones.
const FULL: &str = r#"#!/bin/bash
n=$(ls "$(dirname "$0")"/../drives/*/*/*/Older 2>/dev/null | wc -l)
echo header; echo "x 1 1 $((n > 1 ? 1000 : 900000)) 1%"
"#;

#[test]
fn older_ones_make_room_the_oldest_first() {
    use std::os::unix::fs::PermissionsExt;
    let p = Pretend::new();
    p.run(&["make", &p.drive()]);
    let older = p.base().join("Older");
    fs::remove_dir_all(&older).unwrap();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    for (day, much) in [("00.01", 210), ("00.02", 10)] {
        let name = older.join(format!("{today} {day}"));
        fs::create_dir_all(&name).unwrap();
        fs::write(name.join("film"), vec![1; much << 20]).unwrap();
    }
    p.write("bin/df", FULL);
    let everyone = fs::Permissions::from_mode(0o755);
    fs::set_permissions(p.at("bin/df"), everyone).unwrap();
    let made = p.run(&["make", &p.drive()]);
    assert!(made.status.success(), "{made:?}");
    assert!(!older.join(format!("{today} 00.01")).exists());
    assert!(older.join(format!("{today} 00.02")).exists());
}

/// The real one, on a drive that doesn't take a name with a colon.
const PICKY: &str = r#"#!/bin/bash
case "$*" in
*--out-format*) printf '%s\n' Documents/ 'Documents/at 10:30.txt' ;;
*--delete*) /usr/bin/rsync --exclude='*:*' "$@"; exit 23 ;;
*) exec /usr/bin/rsync "$@" ;;
esac
"#;

#[test]
fn what_couldnt_be_copied_has_a_name() {
    use std::os::unix::fs::PermissionsExt;
    let p = Pretend::new();
    p.write("home/Documents/at 10:30.txt", "x");
    p.write("bin/rsync", PICKY);
    let everyone = fs::Permissions::from_mode(0o755);
    fs::set_permissions(p.at("bin/rsync"), everyone).unwrap();
    assert!(p.run(&["make", &p.drive()]).status.success());
    let look = p.look();
    assert!(look.contains("skipped=1"), "{look}");
    assert!(look.contains("missed=Documents/at 10:30.txt"), "{look}");
    assert!(p.base().join("Files/Documents/letter.txt").is_file());
}

/// A home that isn't there, like an encrypted one that didn't open, must not
/// empty the backup.
#[test]
fn an_empty_home_takes_nothing_away() {
    let p = Pretend::new();
    p.run(&["make", &p.drive()]);
    let files = p.base().join("Files");
    fs::remove_dir_all(p.at("home")).unwrap();
    fs::create_dir_all(p.at("home")).unwrap();
    // The second time there is a note about the first.
    for _ in 0..2 {
        assert!(!p.run(&["make", &p.drive()]).status.success());
    }
    assert!(files.join("Documents/letter.txt").is_file());
}

#[test]
fn it_says_why_and_still_knows_the_last_one() {
    let p = Pretend::new();
    p.run(&["make", &p.drive()]);
    let gone = p.at("drives/Red").display().to_string();
    let failed = p.run(&["make", &gone]);
    assert!(!failed.status.success());
    let look = p.look();
    assert!(look.contains("failed=The drive isn't there."), "{look}");
    assert!(look.contains("done=20"), "{look}");
    p.run(&["make", &p.drive()]);
    assert!(!p.look().contains("failed="));
}

/// A stick of somebody else can have a folder of that name too.
#[test]
fn only_the_drive_from_the_last_time_counts() {
    let p = Pretend::new();
    p.write("home/note.txt", "mine");
    p.write("drives/Blue Stick/.id", "77-A");
    p.run(&["make", &p.drive()]);
    assert!(p.look().contains("drive=last\t"), "{}", p.look());
    // The same folder, and another drive.
    p.write("drives/Blue Stick/.id", "88-B");
    let look = p.look();
    assert!(
        look.contains("drive=has\t") && look.contains("id=77-A"),
        "{look}"
    );
}

/// The one that is running is the one that everybody hears about.
#[test]
fn a_second_one_at_the_same_time_says_nothing_about_the_first() {
    let p = Pretend::new();
    p.write("home/.local/share/talkos/backup", "done=now\n");
    let lock = fs::read_dir(p.at("run")).unwrap().count();
    assert_eq!(lock, 0);
    let user = Command::new("id").arg("-un").output().unwrap().stdout;
    let user = String::from_utf8(user).unwrap();
    let lock = p.at(&format!("run/talkos-backup-{}", user.trim()));
    let mut other = Command::new("flock")
        .arg(&lock)
        .args(["sleep", "20"])
        .spawn()
        .unwrap();
    while !lock.exists() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    let out = p.run(&["make", &p.drive()]);
    let _ = other.kill();
    let _ = other.wait();
    assert!(!out.status.success());
    let kept = fs::read_to_string(p.at("home/.local/share/talkos/backup")).unwrap();
    assert_eq!(kept, "done=now\n");
    assert!(!p.at("drives/Blue Stick/TalkOS backup").exists());
}
