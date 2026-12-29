//! Hot keys, asked for in words, on a pretend desktop with its real names.

use super::*;

const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const WINDOWS: &str = "org.gnome.desktop.wm.keybindings";
const OWN: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

/// What the settings of the desktop print about its keys.
pub fn list(settings: &HashMap<String, String>) -> Outcome {
    let mut lines = Vec::new();
    for (name, value) in settings {
        let of_keys = name.contains("keybindings ") || name.starts_with(&format!("{MEDIA} "));
        if of_keys && !name.starts_with("usual ") {
            lines.push(format!("{name} {value}"));
        }
    }
    let paths = settings
        .get(&format!("{MEDIA} custom-keybindings"))
        .cloned()
        .unwrap_or_default();
    for path in paths.split('\'').filter(|part| part.starts_with('/')) {
        let get = |key: &str| {
            let value = settings.get(&format!("{MEDIA}.custom-keybinding:{path} {key}"));
            let value = value.cloned().unwrap_or_default();
            format!("'{}'", value.replace('\'', "\\'"))
        };
        lines.push(format!(
            "own\t{path}\t{}\t{}\t{}",
            get("binding"),
            get("name"),
            get("command")
        ));
    }
    lines.sort();
    lines.push(format!("for <schema id=\"{MEDIA}\" path=\"/x/\">"));
    lines.push("for <key name=\"screensaver\" type=\"as\">".into());
    lines.push("for <summary>Lock screen</summary>".into());
    Outcome {
        exit_code: Some(0),
        stdout: lines.join("\n"),
        ..Outcome::default()
    }
}

fn with_keys() -> Setup {
    let s = setup(&[]);
    for (name, value) in [
        ("switch-applications", "['<Super>Tab', '<Alt>Tab']"),
        ("switch-input-source", "['<Super>space', 'XF86Keyboard']"),
        ("show-desktop", "['<Super>d']"),
    ] {
        s.setting(&format!("{WINDOWS} {name}"), value);
        s.setting(&format!("usual {WINDOWS} {name}"), value);
    }
    s.setting(
        &format!("{WINDOWS} switch-input-source"),
        "['XF86Keyboard']",
    );
    s.setting(&format!("{MEDIA} screensaver"), "['<Super>l']");
    s.setting(&format!("usual {MEDIA} screensaver"), "['<Super>l']");
    s.setting(&format!("{MEDIA} home"), "@as []");
    let ours = format!("{OWN}talkos/");
    s.setting(
        &format!("{MEDIA} custom-keybindings"),
        &format!("['{ours}']"),
    );
    let own = format!("{MEDIA}.custom-keybinding:{ours}");
    s.setting(&format!("{own} binding"), "<Super>space");
    s.setting(&format!("{own} name"), "TalkOS");
    s.setting(&format!("{own} command"), "talkos-overlay");
    s.setting("org.talkos.desktop super-key", "true");
    s.setting("org.talkos.desktop super-tab", "true");
    s.setting("org.gnome.mutter overlay-key", "Super_L");
    s.setting("usual org.gnome.mutter overlay-key", "Super_L");
    s
}

fn opens_us(s: &Setup) -> String {
    s.now(&format!("{MEDIA}.custom-keybinding:{OWN}talkos/ binding"))
}

#[test]
fn super_and_tab_open_the_smart_terminal() {
    let mut s = with_keys();
    let reply = s.order("i want super and tab to open the smart terminal");
    assert!(
        reply.asks && reply.text.contains("has a job already"),
        "{reply:?}"
    );
    assert_eq!(opens_us(&s), "<Super>space");
    // A no leaves all of it.
    s.say("no");
    assert_eq!(opens_us(&s), "<Super>space");
    assert_eq!(s.now("org.talkos.desktop super-tab"), "true");

    s.order("i want super and tab to open the smart terminal");
    let reply = s.say("yes");
    assert!(
        reply.text.starts_with("Super+Tab opens me now"),
        "{reply:?}"
    );
    assert_eq!(opens_us(&s), "<Super>Tab");
    assert_eq!(s.now("org.talkos.desktop super-tab"), "false");
    assert_eq!(s.now("org.talkos.desktop super-key"), "false");
    assert!(!s
        .now(&format!("{WINDOWS} switch-applications"))
        .contains("Super"));
    // What should the freed one do? Both buttons work.
    assert_eq!(reply.choices.len(), 3, "{reply:?}");
    let leave = reply.choices[2].say.clone();
    let reply = s.order(&leave);
    assert!(reply.text.contains("does nothing now"), "{reply:?}");
    assert_eq!(s.now("org.gnome.mutter overlay-key"), "");
}

#[test]
fn all_of_it_comes_back() {
    let mut s = with_keys();
    s.order("make windows and tab open you");
    s.say("yes");
    assert_eq!(opens_us(&s), "<Super>Tab");
    let reply = s.order("undo that");
    assert_eq!(opens_us(&s), "<Super>space", "{reply:?}");
    assert_eq!(s.now("org.talkos.desktop super-key"), "true");
    assert_eq!(s.now("org.talkos.desktop super-tab"), "true");
    assert!(s
        .now(&format!("{WINDOWS} switch-applications"))
        .contains("<Super>Tab"));
}

#[test]
fn a_key_of_ones_own_says_the_words() {
    let mut s = with_keys();
    let reply = s.order("when i press ctrl+alt+m, play some music");
    assert!(reply.text.contains("from anywhere"), "{reply:?}");
    let own = format!("{MEDIA}.custom-keybinding:{OWN}talkos-1/");
    assert_eq!(s.now(&format!("{own} binding")), "<Control><Alt>m");
    assert_eq!(
        s.now(&format!("{own} command")),
        "talkos-overlay --say 'play some music'"
    );
    let paths = format!("{MEDIA} custom-keybindings");
    assert!(s.now(&paths).contains("/talkos/") && s.now(&paths).contains("/talkos-1/"));

    let reply = s.order("what are my hot keys?");
    let details = reply.details.clone().unwrap_or_default();
    assert!(details.contains("Ctrl+Alt+M: play some music"), "{reply:?}");
    assert!(details.contains("Super+L: Lock screen"), "{details}");
    assert!(s
        .order("what does ctrl alt m do?")
        .text
        .contains("play some music"));

    s.order("remove ctrl alt m");
    assert!(!s.now(&paths).contains("/talkos-1/"));
    assert!(s.now(&paths).contains("/talkos/"));
    s.order("undo that");
    assert!(s.now(&paths).contains("/talkos-1/"));
    assert_eq!(s.now(&format!("{own} binding")), "<Control><Alt>m");
}

#[test]
fn ubuntus_own_jobs_take_the_key_themselves() {
    let mut s = with_keys();
    s.order("make ctrl alt k lock the screen");
    let lock = s.now(&format!("{MEDIA} screensaver"));
    assert_eq!(lock, "['<Super>l', '<Control><Alt>k']");
    // One with a job is never taken without a word.
    let reply = s.order("when i press super l, play music");
    assert!(
        reply.asks && reply.text.contains("Lock screen"),
        "{reply:?}"
    );
    s.say("yes");
    assert_eq!(
        s.now(&format!("{MEDIA} screensaver")),
        "['<Control><Alt>k']"
    );
    s.order("give super l back to ubuntu");
    assert!(s.now(&format!("{MEDIA} screensaver")).contains("<Super>l"));
    let reply = s.order("what does super l do?");
    assert!(reply.text.contains("Lock screen"), "{reply:?}");
}

#[test]
fn letters_stay_for_writing_and_a_way_in_stays_open() {
    let mut s = with_keys();
    let before = s.pretended().len();
    let reply = s.order("when i press m, play music");
    assert!(reply.text.contains("for writing"), "{reply:?}");
    let more = reply.choices.iter().any(|c| c.say.contains("Ctrl+Alt+M"));
    assert!(more, "{reply:?}");
    assert!(s.order("when i press ctrl alt y, yes").text.contains("yes"));
    let changed = s.pretended()[before..]
        .iter()
        .any(|c| c.contains("gsettings set"));
    assert!(!changed, "{:?}", &s.pretended()[before..]);
    let reply = s.order("open you with f9");
    assert!(reply.text.starts_with("F9 opens me now"), "{reply:?}");
    let reply = s.order("remove f9");
    assert!(reply.text.contains("only key that opens me"), "{reply:?}");
    assert_eq!(opens_us(&s), "F9");
}

#[test]
fn keys_that_cant_be_read_are_not_touched() {
    let mut s = setup(&[]);
    let before = s.pretended().len();
    let reply = s.order("when i press ctrl alt m, play music");
    assert!(!reply.ok, "{reply:?}");
    let wrote = |c: &String| c.contains("gsettings set");
    assert!(!s.pretended()[before..].iter().any(wrote));
}
