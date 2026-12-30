//! What this computer tells others about the person who uses it, and one
//! sentence to end that.
//!
//! Only what sends by itself is in here, and only what can really be seen: a
//! switch in a file or in the system. What an app does while someone uses it
//! can't be seen from the outside, and the answer says so. Nothing changes
//! without being asked for, and all of it can be taken back.

use super::engine::{Assistant, OnProgress, Session};
use super::everyday::together;
use super::reply::Reply;
use crate::core::exec::plan::{quote, Plan, Undo};
use crate::core::settings::AiMode;
use crate::t;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const STOP: &str = "stop everything from sending data about me";
const REPORTS_THE_PC: &str = ".config/ubuntu-insights";
const EDITOR: &str = ".config/Code/User/settings.json";
const EDITOR_KEY: &str = "telemetry.telemetryLevel";
/// It's there when someone said yes, and gone when they said no.
const CHROME: &str = ".config/google-chrome/Consent To Send Stats";
const MARK: &str = "// TalkOS";

/// Where Firefox keeps its people: from the shop, the usual way, and the
/// newer place.
const FIREFOX: &[&str] = &[
    "snap/firefox/common/.mozilla/firefox",
    "snap/firefox/common/.config/mozilla/firefox",
    ".mozilla/firefox",
    ".config/mozilla/firefox",
    ".var/app/org.mozilla.firefox/.mozilla/firefox",
];

/// Name, how Firefox comes, and the private side of it. The first three are
/// what it sends. The rest goes along when it is switched off.
const CHOICES: &[(&str, bool, bool)] = &[
    ("datareporting.healthreport.uploadEnabled", true, false),
    ("datareporting.usage.uploadEnabled", true, false),
    ("app.shield.optoutstudies.enabled", true, false),
    ("browser.discovery.enabled", true, false),
    (
        "browser.newtabpage.activity-stream.showSponsored",
        true,
        false,
    ),
    (
        "browser.newtabpage.activity-stream.showSponsoredTopSites",
        true,
        false,
    ),
    // Asks every site not to sell what it knows.
    ("privacy.globalprivacycontrol.enabled", false, true),
];
const SENDS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "What does this computer send out about me?"
    Look,
    Stop,
}

/// One thing that sends by itself.
struct Sender {
    /// "Firefox tells its maker how you use it".
    does: String,
    /// For the list of what is off.
    name: String,
    on: bool,
    off: Vec<String>,
    back: Vec<String>,
    /// Said when it can't be done from here, or takes effect later.
    note: Option<String>,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    // Things people send and track that have nothing to do with this.
    if has(&[
        "package", "parcel", "mail", "email", "emails", "order", "steps", "time", "flight",
        "message", "messages", "file", "files", "music", "song", "songs", "album", "photo",
        "photos", "remind", "picture", "pictures", "letter", "mean", "means", "write",
    ]) {
        return None;
    }
    let computer = has(&[
        "computer", "pc", "laptop", "machine", "system", "os", "ubuntu", "linux", "firefox",
        "browser", "chrome", "app", "apps", "program", "programs", "software", "code",
    ]);
    let him = has(&["you", "your", "youre", "talkos", "paco"]);
    let stops = has(&[
        "stop", "dont", "no", "off", "disable", "block", "prevent", "never", "without", "end",
        "quit",
    ]);
    let asks = [
        "is", "are", "does", "do", "what", "whats", "which", "who", "whos", "how", "why", "can",
        "has",
    ];
    let wish = match asks.contains(&words[0]) && !low.starts_with("can you") {
        true => Wish::Look,
        false if stops => Wish::Stop,
        false => Wish::Look,
    };
    // "Make this computer as private as possible".
    let private = has(&["private", "privacy"])
        && !has(&[
            "window", "tab", "mode", "chat", "open", "start", "folder", "browsing", "about",
            "page", "address",
        ]);
    if private && !him && has(&["make", "keep", "set", "lock", "want", "turn"]) {
        return (computer || has(&["everything", "privacy"]) || said(&["more private"]))
            .then_some(Wish::Stop);
    }
    // "How private is Firefox?"
    if private && !him && computer && asks.contains(&words[0]) && !has(&["my", "i"]) {
        return Some(Wish::Look);
    }
    if him && !computer {
        return None;
    }
    if has(&["telemetry"]) {
        return Some(wish);
    }
    let spies = has(&[
        "spying", "spies", "spy", "tracking", "tracks", "track", "tracked", "watching", "snooping",
    ]);
    let tells = has(&[
        "send",
        "sends",
        "sending",
        "sent",
        "tell",
        "tells",
        "telling",
        "share",
        "shares",
        "sharing",
        "collect",
        "collects",
        "collecting",
        "collected",
        "report",
        "reports",
        "reporting",
        "leak",
        "leaks",
        "leaking",
        "leave",
        "leaves",
        "leaving",
        "go",
        "goes",
        "going",
        "give",
        "gives",
        "giving",
        "transmit",
        "upload",
        "uploads",
        "uploading",
        "phone",
        "phones",
        "phoning",
        "call",
        "calls",
        "calling",
    ]);
    let anybody = has(&[
        "anything",
        "anyone",
        "anybody",
        "someone",
        "somebody",
        "something",
        "everything",
        "everyone",
        "nobody",
        "who",
        "this",
        "it",
        "things",
    ]);
    let home = has(&["home"]) && has(&["phone", "phones", "phoning", "call", "calls", "calling"]);
    let about_them = said(&[
        "about me",
        "on me",
        "my data",
        "my information",
        "my info",
        "usage data",
        "personal data",
        "personal information",
        "what i do",
        "how i use",
        "my usage",
        "private data",
        "data about",
        "data to",
        "out of this computer",
        "data leaves",
        "data leave",
    ]);
    let known = spies && (computer || anybody) && has(&["me", "i", "my", "us", "on", "tracking"])
        || home && (computer || anybody)
        || tells && about_them && (computer || anybody || stops);
    known.then_some(wish)
}

/// The value that counts: the last line about it.
fn choice_in(text: &str, name: &str) -> Option<bool> {
    let start = format!("user_pref(\"{name}\",");
    let line = text
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with(&start))?;
    let value = line.trim_start().strip_prefix(&start)?;
    let value = value.split(')').next()?.trim();
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// One person in Firefox.
struct Profile(PathBuf);

impl Profile {
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }

    /// What counts from the next start, in the order of `CHOICES`.
    fn chosen(&self) -> Vec<bool> {
        let (now, next) = (self.read("prefs.js"), self.read("user.js"));
        CHOICES
            .iter()
            .map(|(name, usual, _)| {
                choice_in(&next, name)
                    .or_else(|| choice_in(&now, name))
                    .unwrap_or(*usual)
            })
            .collect()
    }

    /// Firefox reads that file when it starts, and keeps the values itself
    /// from then on. So the lines can go again after that, and what someone
    /// changes in Firefox later stays.
    fn choose(&self, values: &[bool]) -> String {
        let lines: Vec<String> = CHOICES
            .iter()
            .zip(values)
            .map(|((name, ..), value)| quote(&format!("user_pref(\"{name}\", {value}); {MARK}")))
            .collect();
        let file = self.0.join("user.js");
        let lines = lines.join(" ");
        format!(
            "printf '%s\\n' {lines} >> {}",
            quote(&file.to_string_lossy())
        )
    }

    /// Take my lines out once Firefox has them.
    fn tidy(&self) {
        let next = self.read("user.js");
        if !next.contains(MARK) {
            return;
        }
        let now = self.read("prefs.js");
        let taken = CHOICES.iter().all(|(name, usual, _)| {
            choice_in(&next, name).is_none_or(|v| v == choice_in(&now, name).unwrap_or(*usual))
        });
        if !taken {
            return;
        }
        let file = self.0.join("user.js");
        let rest: String = next
            .lines()
            .filter(|line| !line.ends_with(MARK))
            .map(|line| [line, "\n"].concat())
            .collect();
        let _ = match rest.trim().is_empty() {
            true => fs::remove_file(file),
            false => crate::core::keep::write(&file, rest),
        };
    }
}

fn profiles(home: &Path) -> Vec<Profile> {
    let mut found = Vec::new();
    for place in FIREFOX {
        for entry in fs::read_dir(home.join(place)).into_iter().flatten() {
            let Ok(entry) = entry else { continue };
            if entry.path().join("prefs.js").is_file() {
                found.push(Profile(entry.path()));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn firefox(home: &Path) -> Option<Sender> {
    let profiles = profiles(home);
    if profiles.is_empty() {
        return None;
    }
    let private: Vec<bool> = CHOICES.iter().map(|c| c.2).collect();
    let (mut on, mut off, mut back) = (false, Vec::new(), Vec::new());
    for profile in &profiles {
        let chosen = profile.chosen();
        if chosen[..SENDS].iter().any(|c| *c) {
            on = true;
            off.push(profile.choose(&private));
            back.push(profile.choose(&chosen));
        }
    }
    Some(Sender {
        does: t!("sends.firefox_does").into(),
        name: t!("sends.firefox").into(),
        on,
        off,
        back,
        note: Some(t!("sends.from_the_next_start").into()),
    })
}

/// A weekly report about the parts and programs of this computer. It only
/// goes out when someone said yes, when Ubuntu was set up.
fn reports(home: &Path) -> Option<Sender> {
    let mut on = Vec::new();
    let mut known = false;
    for entry in fs::read_dir(home.join(REPORTS_THE_PC))
        .into_iter()
        .flatten()
    {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(source) = name.strip_suffix("-consent.toml") else {
            continue;
        };
        known = true;
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        let yes = text.lines().any(|line| {
            let mut sides = line.split('=').map(str::trim);
            sides.next() == Some("consent_state") && sides.next() == Some("true")
        });
        if yes {
            on.push(quote(source));
        }
    }
    let set = |to: &str| match on.is_empty() {
        true => Vec::new(),
        false => vec![format!(
            "ubuntu-insights consent {} --state={to}",
            on.join(" ")
        )],
    };
    known.then(|| Sender {
        does: t!("sends.reports_do").into(),
        name: t!("sends.reports").into(),
        on: !on.is_empty(),
        off: set("false"),
        back: set("true"),
        note: None,
    })
}

fn editor(home: &Path) -> Option<Sender> {
    let file = home.join(EDITOR);
    if !home.join(".config/Code").is_dir() {
        return None;
    }
    let text = fs::read_to_string(&file).unwrap_or_default();
    // A line behind "//" is only a note there and sets nothing.
    let text: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    let text = text.join("\n");
    let place = quote(&file.to_string_lossy());
    let key = format!("\"{EDITOR_KEY}\"");
    let level = text.split_once(&key).and_then(|(_, after)| {
        let after = after.trim_start().strip_prefix(':')?.trim_start();
        after.strip_prefix('"')?.split('"').next()
    });
    let set = |to: &str| {
        let any = "[[:space:]]*";
        format!("sed -i '/^{any}\\/\\//!s/{key}{any}:{any}\"[a-zA-Z]*\"/{key}: \"{to}\"/' {place}")
    };
    // Looked at once more, so that nobody says "off" when it isn't.
    let is_off = format!(
        "grep -v '^[[:space:]]*//' {place} | grep -Eq '{key}[[:space:]]*:[[:space:]]*\"off\"'"
    );
    let empty = text
        .trim()
        .trim_matches(['{', '}'])
        .trim_matches(char::is_whitespace)
        .is_empty();
    let (off, back) = match level {
        Some(level) => (vec![set("off")], vec![set(level)]),
        None if empty => (
            vec![
                format!("mkdir -p {}", quote(&file.parent()?.to_string_lossy())),
                format!(
                    "printf '%s\\n' {} > {place}",
                    quote(&format!("{{\n    {key}: \"off\"\n}}"))
                ),
            ],
            vec![set("all")],
        ),
        None => (
            vec![format!(
                "sed -i '0,/{{/s//{{\\n    {key}: \"off\",/' {place}"
            )],
            vec![set("all")],
        ),
    };
    let on = level != Some("off");
    let off = [off, vec![is_off]].concat();
    Some(Sender {
        does: t!("sends.editor_does").into(),
        name: t!("sends.editor").into(),
        on,
        off,
        back,
        note: None,
    })
}

fn chrome(home: &Path) -> Option<Sender> {
    let folder = home.join(CHROME);
    if !folder.parent()?.is_dir() {
        return None;
    }
    Some(Sender {
        does: t!("sends.chrome_does").into(),
        name: t!("sends.chrome").into(),
        on: folder.is_file(),
        off: Vec::new(),
        back: Vec::new(),
        note: Some(t!("sends.chrome_by_hand").into()),
    })
}

impl Assistant {
    /// Everything that is on this computer and could send by itself.
    fn senders(&self) -> Vec<Sender> {
        let home = &self.parts.home;
        let mut all: Vec<Sender> = [firefox(home), chrome(home), editor(home), reports(home)]
            .into_iter()
            .flatten()
            .collect();
        let asked = self.look_up(
            "echo crash=$(systemctl is-enabled whoopsie.path 2>/dev/null); \
             echo list=$(grep -c '^PARTICIPATE=\"yes\"' /etc/popularity-contest.conf 2>/dev/null); \
             echo desk=$(gsettings get org.gnome.desktop.privacy send-software-usage-stats 2>/dev/null)",
        );
        let answer = |name: &str| {
            let of = |line: &&str| line.starts_with(name) && line[name.len()..].starts_with('=');
            let line = asked.stdout.lines().find(of)?;
            Some(line[name.len() + 1..].trim().to_string()).filter(|v| !v.is_empty())
        };
        if let Some(state) = answer("crash") {
            all.push(Sender {
                does: t!("sends.crashes_do").into(),
                name: t!("sends.crashes").into(),
                on: state == "enabled",
                off: vec!["sudo systemctl disable --now whoopsie.path whoopsie.service".into()],
                back: vec!["sudo systemctl enable --now whoopsie.path".into()],
                note: None,
            });
        }
        if let Some(yes) = answer("list") {
            let set = |from: &str, to: &str| {
                vec![format!(
                    "sudo sed -i 's/^PARTICIPATE=\"{from}\"/PARTICIPATE=\"{to}\"/' \
                     /etc/popularity-contest.conf"
                )]
            };
            all.push(Sender {
                does: t!("sends.packages_do").into(),
                name: t!("sends.packages").into(),
                on: yes != "0",
                off: set("yes", "no"),
                back: set("no", "yes"),
                note: None,
            });
        }
        if let Some(yes) = answer("desk") {
            let set = |to: &str| {
                vec![format!(
                    "gsettings set org.gnome.desktop.privacy send-software-usage-stats {to}"
                )]
            };
            all.push(Sender {
                does: t!("sends.desktop_does").into(),
                name: t!("sends.desktop").into(),
                on: yes == "true",
                off: set("false"),
                back: set("true"),
                note: None,
            });
        }
        all
    }

    pub(super) fn what_is_sent(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        let all = self.senders();
        let on: Vec<&Sender> = all.iter().filter(|s| s.on).collect();
        let can = on.iter().any(|s| !s.off.is_empty());
        if wish == Wish::Stop && can {
            return self.stop_sending(session, &on, progress);
        }
        let off: Vec<String> = all
            .iter()
            .filter(|s| !s.on)
            .map(|s| s.name.clone())
            .collect();
        let mut more = Vec::new();
        for one in &on {
            if let (Some(note), true) = (&one.note, one.off.is_empty()) {
                more.push(note.clone());
            }
        }
        if !off.is_empty() {
            more.push(t!("sends.is_off", names = together(&off)));
        }
        if self.settings.voice.cloud || self.settings.ai.mode != AiMode::Local {
            more.push(t!("sends.i_use_the_cloud").into());
        }
        more.extend(self.doors_from_outside());
        more.push(t!("sends.what_i_cant_see").into());
        let does: Vec<String> = on.iter().map(|s| s.does.clone()).collect();
        let text = match does.len() {
            0 => t!("sends.nothing").to_string(),
            count => t!("sends.some", count = count, what = together(&does)),
        };
        let reply = Reply::say(text).details(more.join("\n\n"));
        match can {
            true => reply.choice(t!("sends.switch_it_off"), STOP),
            false => reply,
        }
    }

    fn stop_sending(
        &mut self,
        session: &mut Session,
        on: &[&Sender],
        progress: OnProgress,
    ) -> Reply {
        let doing: Vec<&&Sender> = on.iter().filter(|s| !s.off.is_empty()).collect();
        let names: Vec<String> = doing.iter().map(|s| s.name.clone()).collect();
        let mut done = t!("sends.now_off", names = together(&names));
        for one in on {
            if let Some(note) = &one.note {
                done.push(' ');
                done.push_str(note);
            }
        }
        // What needs a password comes last, so a no there leaves the rest done.
        let (admin, own): (Vec<_>, Vec<_>) = doing
            .iter()
            .flat_map(|s| s.off.clone())
            .partition(|c| c.starts_with("sudo "));
        let mut plan = Plan::new(
            t!("sends.switch_off", names = together(&names)),
            [own, admin].concat(),
        );
        plan.undo = Some(Undo {
            done,
            commands: doing.iter().flat_map(|s| s.back.clone()).collect(),
        });
        self.propose(session, plan, progress)
    }

    /// Ways in for someone else, for "is someone watching me?".
    fn doors_from_outside(&self) -> Vec<String> {
        let asked = self.look_up(
            "echo login=$(systemctl is-active ssh.service 2>/dev/null); \
             echo screen=$(gsettings get org.gnome.desktop.remote-desktop.rdp enable 2>/dev/null)",
        );
        let mut open = Vec::new();
        if asked.stdout.contains("login=active") {
            open.push(t!("sends.remote_login").to_string());
        }
        if asked.stdout.contains("screen=true") {
            open.push(t!("sends.remote_screen").to_string());
        }
        open
    }

    /// Quiet work: my lines go once Firefox has taken them.
    pub(super) fn tidy_after_firefox(&self) {
        for profile in profiles(&self.parts.home) {
            profile.tidy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: &str = include_str!("../../../tests/people/sends.tsv");
    const UNSEEN: &str = include_str!("../../../tests/people/sends_unseen.tsv");

    fn wanted(name: &str) -> Option<Wish> {
        match name {
            "look" => Some(Wish::Look),
            "stop" => Some(Wish::Stop),
            _ => None,
        }
    }

    fn lines(all: &str) -> impl Iterator<Item = (&str, &str)> {
        all.lines().filter_map(|line| line.split_once('\t'))
    }

    #[test]
    fn it_is_asked_in_many_ways() {
        for (wish, text) in lines(SEEN) {
            assert_eq!(understand(text), wanted(wish), "{text}");
        }
    }

    /// Only the number is looked at.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all: Vec<_> = lines(UNSEEN).collect();
        let right = all
            .iter()
            .filter(|(wish, text)| understand(text) == wanted(wish))
            .count();
        println!("{right} of {}", all.len());
        assert!(right * 10 >= all.len() * 6, "{right} of {}", all.len());
    }

    #[test]
    fn firefox_keeps_what_someone_chooses_later() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".mozilla/firefox/a.default");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("prefs.js"),
            "user_pref(\"browser.startup.page\", 3);\n",
        )
        .unwrap();
        let theirs = "user_pref(\"browser.tabs.warnOnClose\", true);\n";
        fs::write(folder.join("user.js"), theirs).unwrap();
        let sender = firefox(home.path()).unwrap();
        assert!(sender.on);
        let run = |command: &str| {
            let done = std::process::Command::new("bash")
                .args(["-c", command])
                .status();
            assert!(done.unwrap().success());
        };
        run(&sender.off[0]);
        assert!(!firefox(home.path()).unwrap().on);
        // Not taken before Firefox has started.
        let profile = &profiles(home.path())[0];
        profile.tidy();
        assert!(profile.read("user.js").contains(MARK));
        let private: String = CHOICES
            .iter()
            .filter(|c| c.1 != c.2)
            .map(|c| format!("user_pref(\"{}\", {});\n", c.0, c.2))
            .collect();
        fs::write(folder.join("prefs.js"), private).unwrap();
        profile.tidy();
        assert_eq!(profile.read("user.js"), theirs);
        assert!(!firefox(home.path()).unwrap().on);
        // And back, as it was.
        run(&sender.back[0]);
        assert!(firefox(home.path()).unwrap().on);
    }

    #[test]
    fn the_editor_keeps_its_other_settings() {
        let home = tempfile::tempdir().unwrap();
        assert!(editor(home.path()).is_none());
        let file = home.path().join(EDITOR);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let run = |commands: &[String]| {
            for command in commands {
                let done = std::process::Command::new("bash")
                    .args(["-c", command])
                    .status();
                assert!(done.unwrap().success(), "{command}");
            }
        };
        for before in [
            "",
            "{}\n",
            "{\n    // big letters\n    \"editor.fontSize\": 20\n}\n",
            "{\n    \"telemetry.telemetryLevel\": \"error\",\n    \"a\": {}\n}\n",
            "{\n    \"telemetry.telemetryLevel\" : \"all\"\n}\n",
            "{\n    // \"telemetry.telemetryLevel\": \"off\",\n    \"a\": 1\n}\n",
        ] {
            fs::write(&file, before).unwrap();
            let sender = editor(home.path()).unwrap();
            assert!(sender.on, "{before}");
            run(&sender.off);
            let text = fs::read_to_string(&file).unwrap();
            assert!(!editor(home.path()).unwrap().on, "{text}");
            assert_eq!(text.contains("fontSize"), before.contains("fontSize"));
            run(&sender.back);
            assert!(editor(home.path()).unwrap().on);
        }
    }
}
