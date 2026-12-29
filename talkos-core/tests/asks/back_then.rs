//! How this computer was on another day, and going back there. Everybody in
//! here is made up.

use std::collections::BTreeMap;

use chrono::{Days, Local};
use talkos_core::core::day_by_day::Area;
use talkos_core::core::system_record::SystemRecord;

use super::super::{setup, Setup};

const SIZE: &str = "org/gnome/desktop/interface/text-scaling-factor";
const LIGHT: &str = "org/gnome/settings-daemon/plugins/color/night-light-enabled";

/// Ten days ago the letters were small, five days ago somebody made them big.
fn with_a_past() -> Setup {
    let s = setup(&[]);
    let home = s.home.clone();
    let system = SystemRecord::at(
        home.join("../data/system.db"),
        home.join("../system"),
        &home,
    );
    let ago = |days: u64| {
        let day = Local::now().checked_sub_days(Days::new(days)).unwrap();
        day.timestamp_millis()
    };
    let note = |size: &str, light: &str, days: u64| {
        let picture: BTreeMap<String, String> = [(SIZE, size), (LIGHT, light)]
            .map(|(a, b)| (a.into(), b.into()))
            .into();
        system
            .note(Area::Settings, &picture, ago(days), &|_| None)
            .unwrap();
    };
    note("1.0", "true", 10);
    note("1.0", "true", 6);
    note("1.25", "false", 5);
    s.setting("org.gnome.desktop.interface text-scaling-factor", "1.25");
    s.setting(
        "org.gnome.settings-daemon.plugins.color night-light-enabled",
        "false",
    );
    s
}

fn day(ago: u64) -> String {
    let day = Local::now().checked_sub_days(Days::new(ago)).unwrap();
    day.format("%B %-d").to_string()
}

#[test]
fn one_setting_on_another_day() {
    let mut s = with_a_past();
    let reply = s.order(&format!("what was my text size on {}?", day(8)));
    assert!(reply.text.contains("was 100%"), "{reply:?}");
    assert!(reply.text.contains("Now it's 125%"), "{reply:?}");
    let back = reply.choices[0].say.clone();
    let reply = s.order(&back);
    assert!(reply.text.contains("is 100% again"), "{reply:?}");
    let now = "org.gnome.desktop.interface text-scaling-factor";
    assert!(s.now(now).starts_with('1') && !s.now(now).contains("25"));
    s.order("undo that");
    assert_eq!(s.now(now), "1.25");
    // Before the record there is nothing to tell, and it says so.
    let reply = s.order(&format!("what was my text size on {}?", day(20)));
    assert!(reply.text.contains("I don't know"), "{reply:?}");
}

#[test]
fn all_of_them_go_back_after_a_yes() {
    let mut s = with_a_past();
    let reply = s.order(&format!("what were my settings on {}?", day(8)));
    let list = reply.details.clone().unwrap();
    assert!(reply.text.contains("2 settings"), "{reply:?}");
    assert!(list.contains("Text size: 100% then, 125% now"), "{list}");
    let ask = format!("put my settings back like on {}", day(8));
    let size = "org.gnome.desktop.interface text-scaling-factor";
    let reply = s.order(&ask);
    assert!(reply.asks, "{reply:?}");
    s.say("no");
    assert_eq!(s.now(size), "1.25");
    s.order(&ask);
    let reply = s.say("yes");
    assert!(
        reply.text.contains("2 settings are like they were"),
        "{reply:?}"
    );
    assert_eq!(s.now(size), "1.0");
    let undone = s.order("undo that");
    assert!(undone.text.contains("Your settings are"), "{undone:?}");
    assert_eq!(s.now(size), "1.25");
}

#[test]
fn who_changed_it() {
    let mut s = with_a_past();
    let reply = s.order("who changed my text size?");
    assert!(reply.text.contains("I didn't do it"), "{reply:?}");
    assert!(s.order("make the text bigger").ok);
    let reply = s.order("who changed my text size?");
    assert!(reply.text.contains("You asked me for that"), "{reply:?}");
    let reply = s.order("who changed my cursor size?");
    assert!(reply.text.contains("Nobody changed"), "{reply:?}");
}

#[test]
fn how_warm_it_is_and_usually_is() {
    let mut s = setup(&[]);
    let reply = s.order("how hot is my computer?");
    assert!(reply.text.contains("Nothing in this computer"), "{reply:?}");
    let sensor = s.home.join("../system/sys/class/hwmon/hwmon0");
    std::fs::create_dir_all(&sensor).unwrap();
    std::fs::write(sensor.join("name"), "k10temp\n").unwrap();
    std::fs::write(sensor.join("temp1_input"), "61500\n").unwrap();
    let reply = s.order("how hot is my computer?");
    assert!(
        reply.text.contains("The processor is at 62 °C"),
        "{reply:?}"
    );
    let reply = s.order("how is my computer doing?");
    let parts = reply.details.unwrap();
    assert!(parts.contains("Heat: 62 °C"), "{parts}");
    assert!(parts.contains("Backup: there never was one"), "{parts}");
}
