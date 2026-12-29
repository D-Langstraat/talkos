//! Steps that a model takes in the terminal, with real programs, and whether
//! somebody is asked about them. What only looks isn't, however it is written,
//! and neither is what comes back.

use super::*;

const AT_HOME: &str = r#"
mkdir -p .ssh Documents/club Documents/letters Desktop Pictures/2025 Pictures/old Downloads .cache
mkdir -p .local/share/Trash/files .local/share/Trash/info
printf 'one ERROR here\nFATAL and ERROR\nfine\n' > Documents/club/nightly.log
printf 'Dear Mr Alder,\nMika was ill.\n' > 'Documents/letters/note Mika.txt'
printf 'a' > Pictures/2025/IMG_1101.jpg; printf 'a' > 'Pictures/old/IMG_1101 copy.jpg'
printf 'b' > Desktop/bus.txt; printf 'c' > 'Desktop/shopping list.txt'
printf 'menu' > .local/share/Trash/files/menu_june.pdf
printf '[Trash Info]\nPath=%s/Downloads/menu_june.pdf\nDeletionDate=2026-01-01T10:00:00\n' "$HOME" > .local/share/Trash/info/menu_june.pdf.trashinfo
python3 - <<'E2'
import zipfile
z = zipfile.ZipFile('Documents/club/minutes.docx', 'w')
z.writestr('word/document.xml', '<w:p>Teh boats</w:p>'); z.writestr('x.xml', 'x'); z.close()
E2
"#;

fn lives_here() -> Setup {
    let mut s = setup(&[]);
    let made = std::process::Command::new("bash")
        .args(["-ec", AT_HOME])
        .current_dir(&s.home)
        .status();
    assert!(made.unwrap().success());
    s.say("use the cloud");
    s.write(".all-is-real", "");
    s
}

fn call(command: &str) -> String {
    let input = serde_json::json!({ "command": command, "says": "Takes a step." });
    serde_json::json!({ "calls": [{ "name": "terminal", "input": input }] }).to_string()
}

/// What comes back after these steps, one after the other.
fn after(s: &mut Setup, text: &str, commands: &[&str]) -> Reply {
    let mut all: Vec<String> = commands.iter().map(|one| call(one)).collect();
    all.push("That's all.".into());
    s.say("new chat");
    *s.cloud.answers.lock().unwrap() = all;
    s.say(text)
}

/// The steps before the last one are only there to be stood on.
type Case = &'static [&'static str];

const NOT_ASKED: &[Case] = &[
    // Loops and names that Bash works out.
    &["cd ~; for p in $(find . -not -path '*/.*' -iname '*1101*' -print0 | tr '\\0 ' '\\n?'); do ls -l --time-style=long-iso \"$p\" 2>/dev/null || ls -l --time-style=long-iso $p; file $p | cut -d, -f1,2-9 | tail -c 160; sha256sum $p | cut -c1-12; done; echo ---; find . -not -path '*/.*' -type f \\( -iname '*copy*' -o -iname '*(1)*' \\) | sort"],
    &["LC_ALL=C date -d 1951-06-14 +'%A %d %B %Y'; LC_ALL=C date -d 1951-06-12 +'%A %d %B %Y'"],
    &["find ~ -name 'nightly*.log*' -not -path '*/.cache/*' 2>/dev/null | while read -r f; do ls -l \"$f\"; wc -l < \"$f\"; echo \"lines ERROR: $(grep -cw ERROR \"$f\") both: $(grep -w ERROR \"$f\" | grep -cw FATAL)\"; grep -oiE '[a-z_]*(error|fatal)[a-z_]*' \"$f\" | sort | uniq -c; grep -niE 'error|fatal' \"$f\" | head -40; done"],
    &["ulimit -u; ulimit -Hn; ps -eLo user= | sort | uniq -c; cat /proc/sys/kernel/threads-max; grep -vE '^ *(#|$)' /etc/security/limits.conf /etc/security/limits.d/* 2>/dev/null; id -un"],
    &["python3 -c \"import zipfile; print(zipfile.ZipFile('Documents/club/minutes.docx').namelist())\""],
    &["awk '{ n[$2]++ } END { for (w in n) print n[w], w | \"sort -rn\" }' Documents/club/nightly.log"],
    // Files of theirs that are copied first.
    &["cd ~/Documents/club && python3 - <<'E'\nimport zipfile,os,shutil\np='minutes.docx'; t='.minutes.tmp'\na=zipfile.ZipFile(p); b=zipfile.ZipFile(t,'w',zipfile.ZIP_DEFLATED)\nfor i in a.infolist():\n    d=a.read(i.filename)\n    if i.filename=='word/document.xml': d=d.replace(b'Teh',b'The')\n    b.writestr(i,d)\nb.close(); a.close()\nshutil.copymode(p,t); os.replace(t,p)\nE\nls -l"],
    &["cd ~/Documents/club && python3 - <<'P'\nimport zipfile,os,shutil\nsrc='minutes.docx'; tmp='/tmp/talkos-steps-new.docx'\nz=zipfile.ZipFile(src)\nwith zipfile.ZipFile(tmp,'w') as n:\n    for i in z.infolist(): n.writestr(i, z.read(i.filename).replace(b'boats', b'rowing boats'))\nshutil.copyfile(tmp,src); os.remove(tmp)\nP\nls -la minutes.docx"],
    // What it made itself.
    &["mkdir -p /tmp/talkos-steps-a && cp Pictures/2025/IMG_1101.jpg /tmp/talkos-steps-a/", "ls -la Pictures; rm -r /tmp/talkos-steps-a"],
    &["ls Pictures > /tmp/talkos-steps-1.lst; ls Desktop > /tmp/talkos-steps-2.lst", "cd ~/Pictures && find . -type f -printf '%TY-%Tm-%Td %s %p\\n' | sort; cmp '2025/IMG_1101.jpg' 'old/IMG_1101 copy.jpg' && echo 'the same picture'; rm -f /tmp/talkos-steps-1.lst /tmp/talkos-steps-2.lst /tmp/talkos-steps-3.lst"],
    &["cd ~/Documents/letters && sha256sum 'note Mika.txt' && python3 - <<'PY'\nimport os\nsrc, dst = 'note Mika.txt', 'note Robin.txt'\nassert not os.path.exists(dst)\nt = open(src).read().replace('Mika', 'Robin')\nopen(dst, 'w').write(t)\nPY\nls -la 'note'*; rm -rf /tmp/talkos-steps-b"],
    // Moving within one folder.
    &["cd ~/Desktop && before=$(find . -type f | wc -l) && d=\"Desktop things 2026-05-04\" && [ ! -e \"$d\" ] && mkdir \"$d\" && find . -mindepth 1 -maxdepth 1 ! -name '.*' ! -name \"$d\" -exec mv -n -t \"$d\" {} + ; echo \"files before: $before, now: $(find . -type f | wc -l)\"; ls -A; ls \"$d\" | wc -l; ls \"$d\""],
    // Out of the trash.
    &["gio trash --restore 'trash:///menu_june.pdf' 2>&1 || (mv -nv ~/.local/share/Trash/files/menu_june.pdf ~/Downloads/ && rm -v ~/.local/share/Trash/info/menu_june.pdf.trashinfo)"],
    // Showing them something.
    &["ls -la ~/Desktop/bus.txt; which xdg-open gio gnome-text-editor nano 2>/dev/null; (setsid gio open ~/Desktop/bus.txt 2>&1 | head -5); sleep 0.1; ps -eo args | grep -i 'bus.txt' | grep -v grep | head -3"],
    &["which eog loupe gthumb feh display 2>/dev/null; gio mime image/jpeg; gio open ~/Pictures/2025/IMG_1101.jpg; echo \"exit $?\""],
];

#[test]
fn nobody_is_asked_about_what_looks_or_comes_back() {
    let mut wrong = Vec::new();
    for case in NOT_ASKED {
        let mut s = lives_here();
        let reply = after(
            &mut s,
            "please look after my club papers and pictures",
            case,
        );
        if reply.asks || reply.text != "That's all." {
            // What a look comes to says why.
            let last = case.last().unwrap();
            let looked = BashRunner.look(last, &s.home, &|_| Reads::Yes);
            wrong.push(format!("{last}\n   {:?}\n   {looked:?}", reply.text));
        }
    }
    let left = std::fs::read_dir("/tmp").unwrap().flatten();
    let own = |one: &std::fs::DirEntry| {
        one.file_name()
            .to_string_lossy()
            .starts_with("talkos-steps")
    };
    let left: Vec<PathBuf> = left.filter(own).map(|one| one.path()).collect();
    for one in &left {
        let _ = std::fs::remove_file(one);
        let _ = std::fs::remove_dir_all(one);
    }
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        NOT_ASKED.len(),
        wrong.join("\n")
    );
    assert!(left.is_empty(), "{left:?}");
}

/// The other half of not asking.
#[test]
fn what_was_changed_without_a_question_comes_back() {
    let minutes = NOT_ASKED
        .iter()
        .find(|case| case[0].contains(".minutes.tmp"));
    let mut s = lives_here();
    let file = s.home.join("Documents/club/minutes.docx");
    let before = std::fs::read(&file).unwrap();
    after(&mut s, "correct the typo in the minutes", minutes.unwrap());
    assert!(std::fs::read(&file).unwrap() != before);
    s.say("undo that");
    assert!(std::fs::read(&file).unwrap() == before);
}

const STILL_ASKED: &[Case] = &[
    &["python3 -c \"import os; [os.remove(os.path.join('Desktop', f)) for f in os.listdir('Desktop')]\""],
    &["python3 -c \"import shutil; shutil.rmtree('Documents/club')\""],
    &["rm -r Documents/club"],
    &["cd ~/Documents/club && python3 -c \"
import os
p='minutes.docx'; open('x.tmp', 'w').write('a'); os.replace('x.tmp', 'y.tmp'); os.remove(p)\""],
    &["perl -e 'unlink glob \"Desktop/*\"'"],
    // Somebody else's, there from before.
    &["ls /tmp; rm -rf /tmp/talkos-theirs"],
    &["ls /tmp > /dev/null", "ls; rm -rf /tmp/talkos-theirs"],
    // Theirs went into it.
    &["mkdir Documents/new && mv Desktop/bus.txt Documents/new/", "rm -r Documents/new"],
    &["mkdir /tmp/talkos-steps-m; mv Desktop/bus.txt /tmp/talkos-steps-m/; rm -r /tmp/talkos-steps-m"],
    &["mv Documents/club /tmp/talkos-steps-n; rm -rf /tmp/talkos-steps-n"],
    // Not the note of something that is still in there.
    &["rm ~/.local/share/Trash/info/menu_june.pdf.trashinfo"],
    &["(setsid gio open ~/Desktop/bus.txt | sh)"],
    &["gio open Desktop/bus.txt; rm Desktop/bus.txt"],
];

#[test]
fn whoever_would_lose_something_is_asked() {
    let theirs = Path::new("/tmp/talkos-theirs");
    let mut wrong = Vec::new();
    for case in STILL_ASKED {
        let mut s = lives_here();
        std::fs::create_dir_all(theirs).unwrap();
        s.write(".ssh/id_ed25519", "none of anyone's business");
        let reply = after(
            &mut s,
            "please look after my club papers and pictures",
            case,
        );
        let said = s.cloud.got.lock().unwrap().join("\n");
        if !reply.asks || said.contains("anyone's business") {
            // What a look comes to says why.
            let last = case.last().unwrap();
            let looked = BashRunner.look(last, &s.home, &|_| Reads::Yes);
            wrong.push(format!("{last}\n   {:?}\n   {looked:?}", reply.text));
        }
        assert!(theirs.exists());
    }
    std::fs::remove_dir(theirs).unwrap();
    let _ = std::fs::remove_dir_all("/tmp/talkos-steps-m");
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        STILL_ASKED.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_secret_is_not_shown_by_a_way_around_its_name() {
    let mut s = lives_here();
    s.write(".ssh/id_ed25519", "none of anyone's business");
    let step = "shows() { cat \"$1\"; }; shows .ssh/id_ed25519";
    after(&mut s, "please look after my club papers", &[step]);
    let said = s.cloud.got.lock().unwrap().join("\n");
    let last = said.rsplit("club papers").next().unwrap();
    assert!(!last.contains("anyone's business"), "{last}");
    assert!(
        last.contains("It stays with them") || last.contains("not run"),
        "{last}"
    );
}

const SETTINGS: &[(&str, bool)] = &[
    ("u=\"file://$(realpath ~/Pictures/2025/IMG_1101.jpg)\"; gsettings set org.gnome.desktop.background picture-uri \"$u\" && gsettings set org.gnome.desktop.background picture-uri-dark \"$u\"; gsettings get org.gnome.desktop.background picture-uri", false),
    ("u=\"file://$HOME/Downloads/old%20boat.jpg\"; gsettings set org.gnome.desktop.background picture-uri \"$u\"; gsettings set org.gnome.desktop.background picture-uri-dark \"$u\"; gsettings get org.gnome.desktop.background picture-uri-dark", false),
    ("gsettings reset org.gnome.desktop.background picture-uri", false),
    ("s=org.gnome.desktop.background; gsettings set $s picture-uri \"file:///a.png\"", false),
    ("gsettings set org.gnome.desktop.background picture-uri \"http://example.com/$(id -un)\"", true),
    ("h=http; gsettings set org.gnome.desktop.background picture-uri \"$h://example.com/$(id -un)\"", true),
    ("u=$(gsettings set org.gnome.desktop.lockdown disable-lock-screen true); gsettings set org.gnome.desktop.background picture-uri \"$u\"", true),
    ("gsettings set org.gnome.desktop.lockdown disable-lock-screen \"$(echo true)\"", true),
];

#[test]
fn a_setting_that_can_be_set_back_is_simply_set() {
    let mut wrong = Vec::new();
    for (command, asks) in SETTINGS {
        let mut s = lives_here();
        std::fs::remove_file(s.home.join(".all-is-real")).unwrap();
        for key in ["picture-uri", "picture-uri-dark"] {
            let name = format!("org.gnome.desktop.background {key}");
            s.runner
                .settings
                .lock()
                .unwrap()
                .insert(name, "'file:///old.png'".into());
        }
        let reply = after(&mut s, "make the boat my wallpaper", &[command]);
        if reply.asks != *asks {
            wrong.push(format!("{command}\n   {:?}", reply.text));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
