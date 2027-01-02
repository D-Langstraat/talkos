// ============================================================================
// File: talkos-core/src/core/desktop/pieces.rs
// Module: Pieces of the Desktop
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows, hides and moves the pieces of the desktop: the dock, the top bar,
// the clock in a corner and the icons.
//
//   - There is one desktop, and everyone puts it together their own way. So
//     each piece is a setting of its own, and changing one never touches
//     another. "Hide everything" is only a short way to ask for several.
//   - How: a wish becomes a list of steps, and each step is one setting of
//     GNOME, of its dock or of our own extension.
//   - Every change comes back with the command that undoes it.
//   - All commands go through a function that the caller hands in, so the
//     tests need no desktop.
// ============================================================================

use crate::core::exec::plan::quote;
use crate::core::exec::runner::Outcome;

/// The settings of our own extension for GNOME.
const OURS: &str = "org.talkos.desktop";
/// The settings of the dock. Ubuntu's dock uses the same ones.
const DOCK: &str = "org.gnome.shell.extensions.dash-to-dock";
/// The settings of GNOME's shell itself.
const SHELL: &str = "org.gnome.shell";
/// Ubuntu's own extension for icons on the desktop.
pub const SHOWS_ICONS: &str = "ding@rastersoft.com";

/// A side of the screen where the dock can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Bottom,
    Top,
}

impl Side {
    /// Returns the word for the side.
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Top => "top",
        }
    }
}

/// One change to the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    Dock(bool),
    /// At a side, and in sight. There it stays, wherever the window goes.
    DockAt(Side),
    /// Always across from the window of TalkOS.
    DockOpposite,
    /// The icons in the middle of the dock, or at its start.
    Centered(bool),
    /// The dock along the whole side, or as long as its icons.
    Long(bool),
    TopBar(bool),
    Clock(bool),
    /// "top-left" and so on, and in sight.
    ClockAt(&'static str),
    /// Back in the middle of the top bar.
    ClockHome,
    /// No clock anywhere.
    NoClock,
    Icons(bool),
    /// Nothing around the windows but a clock.
    HideAll,
    /// Bars, dock and icons in sight. Colors, wallpaper and keys stay.
    ShowAll,
    /// The way TalkOS comes: its window across the top, a short dock below and
    /// the clock in the corner.
    Ours,
}

/// One thing to do for a wish.
enum Step {
    /// Schema, key and new value.
    Set(&'static str, &'static str, String),
    /// As the system has it.
    Unset(&'static str, &'static str),
    /// The icons on the desktop, shown or hidden. An extension draws them, so
    /// this is not one setting.
    Icons(bool),
}

/// How the desktop is put together now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    /// None when there is no dock to speak of.
    pub dock: Option<(bool, Side)>,
    /// It goes along to the side across from the window.
    pub opposite: bool,
    /// The icons are in the middle of it.
    pub centered: bool,
    /// It goes along the whole side.
    pub long: bool,
    pub top_bar: bool,
    /// One in a corner.
    pub clock: bool,
    /// The top bar's own clock was taken along or away.
    pub clock_moved: bool,
    pub corner: String,
    /// None when the extension that shows them is not there.
    pub icons: Option<bool>,
    pub dark: bool,
}

/// What came of a wish.
#[derive(Debug, Default)]
pub struct Done {
    /// The commands that put back exactly what was changed, in order.
    pub undo: Vec<String>,
    pub failed: Vec<String>,
}

/// Something that runs a command quietly and gives what came of it.
pub type Run<'a> = &'a dyn Fn(&str) -> Outcome;

// ============================================================================
// Public API: How It Is Now
// ============================================================================

/// Returns the value of a setting as gsettings writes it, or None if there is
/// no such setting.
fn read(run: Run<'_>, schema: &str, key: &str) -> Option<String> {
    let outcome = run(&format!("gsettings get {schema} {key}"));
    outcome.success().then(|| outcome.stdout.trim().to_string())
}

/// Returns whether the icons on the desktop are shown, or None if the extension
/// for them isn't there.
fn icons_are_on(run: Run<'_>) -> Option<bool> {
    let on = read(run, SHELL, "enabled-extensions")?;
    let off = read(run, SHELL, "disabled-extensions").unwrap_or_default();
    // Ubuntu switches its own on without the first list.
    let there = run(&format!(
        "test -d /usr/share/gnome-shell/extensions/{SHOWS_ICONS} \
         || test -d ~/.local/share/gnome-shell/extensions/{SHOWS_ICONS}"
    ))
    .success();
    let ubuntu = run("test \"${GNOME_SHELL_SESSION_MODE:-$XDG_SESSION_DESKTOP}\" = ubuntu");
    there.then(|| !off.contains(SHOWS_ICONS) && (on.contains(SHOWS_ICONS) || ubuntu.success()))
}

/// Reads how the desktop is put together now. What can't be read counts as the
/// usual.
pub fn now(run: Run<'_>) -> Now {
    let dock = read(run, DOCK, "manualhide").map(|hidden| {
        let side = match read(run, DOCK, "dock-position").as_deref() {
            Some("'RIGHT'") => Side::Right,
            Some("'BOTTOM'") => Side::Bottom,
            Some("'TOP'") => Side::Top,
            _ => Side::Left,
        };
        (hidden != "true", side)
    });
    let ours = |key: &str| read(run, OURS, key).unwrap_or_default();
    Now {
        dock,
        opposite: ours("task-bar") == "'opposite'",
        centered: read(run, DOCK, "always-center-icons").as_deref() == Some("true"),
        long: read(run, DOCK, "extend-height").as_deref() != Some("false"),
        top_bar: ours("hide-top-bar") != "true",
        clock: ours("show-clock") == "true",
        clock_moved: ours("move-clock") == "true",
        corner: ours("clock-corner").trim_matches('\'').replace('-', " "),
        icons: icons_are_on(run),
        dark: read(run, "org.gnome.desktop.interface", "color-scheme").as_deref()
            == Some("'prefer-dark'"),
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the steps for a wish, in the order in which they are done.
fn steps(wish: &Wish) -> Vec<Step> {
    let set = |schema, key, value: &str| Step::Set(schema, key, value.to_string());
    match wish {
        // Switching the dock itself off and on again can hang GNOME, so it
        // stays loaded and only keeps out of sight.
        Wish::Dock(true) => vec![
            set(DOCK, "manualhide", "false"),
            set(DOCK, "dock-fixed", "true"),
        ],
        Wish::Dock(false) => vec![set(DOCK, "manualhide", "true")],
        Wish::DockAt(side) => vec![
            set(OURS, "task-bar", "'placed'"),
            set(
                DOCK,
                "dock-position",
                &format!("'{}'", side.name().to_uppercase()),
            ),
            set(DOCK, "manualhide", "false"),
        ],
        // The extension takes it there.
        Wish::DockOpposite => vec![
            set(OURS, "task-bar", "'opposite'"),
            set(DOCK, "manualhide", "false"),
        ],
        // One as short as its icons has them in the middle anyway.
        Wish::Centered(on) => vec![set(DOCK, "always-center-icons", &on.to_string())],
        Wish::Long(on) => vec![set(DOCK, "extend-height", &on.to_string())],
        Wish::TopBar(shown) => vec![set(OURS, "hide-top-bar", &(!shown).to_string())],
        Wish::Clock(shown) => vec![set(OURS, "show-clock", &shown.to_string())],
        Wish::ClockAt(corner) => vec![
            // One clock that moves, not a second one.
            set(OURS, "move-clock", "true"),
            set(OURS, "clock-corner", &format!("'{corner}'")),
            set(OURS, "show-clock", "true"),
        ],
        Wish::ClockHome => vec![
            set(OURS, "move-clock", "false"),
            set(OURS, "show-clock", "false"),
        ],
        Wish::NoClock => vec![
            set(OURS, "move-clock", "true"),
            set(OURS, "show-clock", "false"),
        ],
        Wish::Icons(shown) => vec![Step::Icons(*shown)],
        Wish::HideAll => vec![
            set(OURS, "hide-top-bar", "true"),
            set(OURS, "show-clock", "true"),
            set(OURS, "skip-overview", "true"),
            // Since GNOME 50. Before that, the extension sees to it.
            set(SHELL, "start-in-overview", "false"),
            set("org.gnome.desktop.interface", "enable-hot-corners", "false"),
            set(DOCK, "manualhide", "true"),
            Step::Icons(false),
        ],
        Wish::ShowAll => vec![
            set(OURS, "hide-top-bar", "false"),
            set(OURS, "show-clock", "false"),
            set(OURS, "move-clock", "false"),
            set(OURS, "skip-overview", "false"),
            set(DOCK, "manualhide", "false"),
            Step::Icons(true),
        ],
        Wish::Ours => {
            let ours = [
                "hide-top-bar",
                "show-clock",
                "move-clock",
                "clock-corner",
                "skip-overview",
                "height-share",
                "width-share",
                "window-place",
                "task-bar",
            ];
            let dock = [
                "manualhide",
                "dock-position",
                "extend-height",
                "always-center-icons",
            ];
            let ours = ours.into_iter().map(|key| Step::Unset(OURS, key));
            ours.chain(dock.into_iter().map(|key| Step::Unset(DOCK, key)))
                .collect()
        }
    }
}

// ============================================================================
// Public API: Changing It
// ============================================================================

/// Carries out a wish, and returns how to undo it and what failed. What this
/// desktop doesn't have is passed over.
pub fn change(wish: &Wish, run: Run<'_>) -> Done {
    let mut done = Done::default();
    let mut steps = steps(wish);
    // GNOME's own two settings go back only if we changed them for "hide
    // everything". This has to be asked before the steps, because one of them
    // clears that mark.
    if *wish == Wish::ShowAll && read(run, OURS, "skip-overview").as_deref() == Some("true") {
        steps.push(Step::Unset(SHELL, "start-in-overview"));
        steps.push(Step::Unset(
            "org.gnome.desktop.interface",
            "enable-hot-corners",
        ));
    }
    // The dock as Ubuntu has it, unless someone chose another place for it.
    if *wish == Wish::ShowAll {
        for (key, value) in [("dock-position", "'LEFT'"), ("extend-height", "true")] {
            // dconf only knows values that somebody set, so an empty answer means that
            // nobody did. TalkOS ships defaults of its own for both keys (see
            // packaging/20_talkos.gschema.override), so the values that Ubuntu has
            // must be written here.
            let kept = run(&format!(
                "dconf read /org/gnome/shell/extensions/dash-to-dock/{key}"
            ));
            if kept.success() && kept.stdout.trim().is_empty() {
                steps.push(Step::Set(DOCK, key, value.to_string()));
            }
        }
    }
    for step in steps {
        let (command, back) = match &step {
            Step::Set(schema, key, value) => {
                let Some(before) = read(run, schema, key) else {
                    continue;
                };
                if before == *value {
                    continue;
                }
                let set = |value: &str| format!("gsettings set {schema} {key} {}", quote(value));
                (set(value), set(&before))
            }
            Step::Unset(schema, key) => {
                let Some(before) = read(run, schema, key) else {
                    continue;
                };
                (
                    format!("gsettings reset {schema} {key}"),
                    format!("gsettings set {schema} {key} {}", quote(&before)),
                )
            }
            Step::Icons(shown) => {
                // Noted, so that removing TalkOS brings them back.
                let switch = |shown: bool| {
                    format!(
                        "{}; gsettings set {OURS} icons-hidden {}",
                        extension_command(SHOWS_ICONS, shown),
                        !shown
                    )
                };
                match icons_are_on(run) {
                    Some(now) if now != *shown => (switch(*shown), switch(now)),
                    _ => continue,
                }
            }
        };
        let outcome = run(&command);
        // A reset may have changed nothing. Then there is nothing to undo.
        if let Step::Unset(schema, key) = &step {
            let now = read(run, schema, key);
            if now.is_some_and(|now| back.ends_with(&format!("{key} {}", quote(&now)))) {
                continue;
            }
        }
        if outcome.success() {
            // Each one goes to the front, because the last change has to be
            // undone first.
            done.undo.insert(0, back);
        } else {
            done.failed.push(outcome.stderr.trim().to_string());
        }
    }
    done
}

/// Returns the command that switches a GNOME extension on or off.
///
/// GNOME goes by two lists, and an extension on the second stays off whatever
/// the first says. The lists also work before GNOME has seen the extension.
///
/// The shell function in it gets the name of a list, and "in" or "out". It
/// takes the extension out of the list, and for "in" it adds it at the end.
pub fn extension_command(name: &str, on: bool) -> String {
    format!(
        "set_list() {{ \
             list=$(gsettings get org.gnome.shell \"$1\") || return 0; \
             case \"$2$list\" in in*\"'{name}'\"*) return 0 ;; esac; \
             rest=$(printf %s \"$list\" | sed \"s/@as //; s/'{name}'//; s/, *,/,/; s/\\[ *, */[/; s/, *\\]/]/\"); \
             if [ \"$2\" = in ]; then \
                 case \"$rest\" in '[]') rest=\"['{name}']\" ;; *) rest=\"${{rest%]}}, '{name}']\" ;; esac; \
             fi; \
             gsettings set org.gnome.shell \"$1\" \"$rest\"; \
         }}; \
         set_list disabled-extensions {}; set_list enabled-extensions {}",
        if on { "out" } else { "in" },
        if on { "in" } else { "out" },
    )
}

// ============================================================================
// Internal Helpers: Older Versions
// ============================================================================

/// What the bare screen of version 0.2 did to the wallpaper, as schema, key and
/// value.
const PLAIN: &[(&str, &str, &str)] = &[
    ("org.gnome.desktop.background", "picture-options", "'none'"),
    ("org.gnome.desktop.background", "primary-color", "'#0e1116'"),
    ("org.gnome.desktop.screensaver", "picture-options", "'none'"),
    (
        "org.gnome.desktop.screensaver",
        "primary-color",
        "'#0e1116'",
    ),
];

/// Values from before TalkOS, by "schema key".
pub type Before = std::collections::BTreeMap<String, String>;

/// Returns what older versions kept about the desktop from before TalkOS. Empty
/// when there is no such file.
pub fn before() -> Before {
    std::fs::read_to_string(crate::core::stores::at("desktop-before.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Returns the commands that bring back a wallpaper that version 0.2 took
/// away, where it is still as that left it. Each pair is the command and the
/// one that undoes it.
pub fn old_wallpaper(before: &Before, run: Run<'_>) -> Vec<(String, String)> {
    PLAIN
        .iter()
        .filter_map(|(schema, key, ours)| {
            let value = before.get(&format!("{schema} {key}"))?;
            let same = read(run, schema, key)? == *ours && value != ours;
            let set = |value: &str| format!("gsettings set {schema} {key} {}", quote(value));
            same.then(|| (set(value), set(ours)))
        })
        .collect()
}

// ============================================================================
// Integration Points: Removing and Updating TalkOS
// ============================================================================

/// Puts everything back to the way it was without TalkOS.
pub fn put_all_back(run: Run<'_>) {
    let ours = |key: &str| read(run, OURS, key).unwrap_or_default() == "true";
    if ours("icons-hidden") {
        run(&extension_command(SHOWS_ICONS, true));
    }
    if ours("skip-overview") {
        run(&format!("gsettings reset {SHELL} start-in-overview"));
        run("gsettings reset org.gnome.desktop.interface enable-hot-corners");
    }
    // Ubuntu itself never hides its dock like this.
    if read(run, DOCK, "manualhide").as_deref() == Some("true") {
        run(&format!("gsettings reset {DOCK} manualhide"));
    }
    for (back, _) in old_wallpaper(&before(), run) {
        run(&back);
    }
    run(&format!("gsettings reset-recursively {OURS}"));
}

/// Up to version 0.2 one switch, `bare`, stood for several pieces. Someone who
/// had it on sees the same screen after the update, now as pieces that can be
/// changed one by one. The old switch itself is left as it was, because the
/// extension that still runs until the next login goes by it.
pub fn carry_over(run: Run<'_>) {
    let ours = |key: &str| read(run, OURS, key).unwrap_or_default();
    if ours("bare") != "true" || ours("carried-over") == "true" {
        return;
    }
    // One that was changed by hand has a value of its own.
    let own = |key: &str| {
        let kept = run(&format!("dconf read /org/talkos/desktop/{key}"));
        kept.success() && !kept.stdout.trim().is_empty()
    };
    let mut keys = vec!["carried-over"];
    for key in [
        "hide-top-bar",
        "show-clock",
        "skip-overview",
        "icons-hidden",
    ] {
        if !own(key) {
            keys.push(key);
        }
    }
    // All in one go. GNOME can lock up when a setting changes while it tidies
    // its memory, so there should be few such moments.
    let lines: String = keys.iter().map(|key| format!("{key}=true\\n")).collect();
    let at_once = run(&format!(
        "printf '[/]\\n{lines}' | dconf load /org/talkos/desktop/"
    ));
    if !at_once.success() {
        for key in keys.iter().rev() {
            run(&format!("gsettings set {OURS} {key} true"));
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// Settings in a map, instead of a desktop.
    struct Fake(RefCell<BTreeMap<String, String>>);

    impl Fake {
        /// Makes a desktop with these settings, as pairs of "schema key" and
        /// value.
        fn new(values: &[(&str, &str)]) -> Self {
            Self(RefCell::new(
                values
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ))
        }

        /// Makes the desktop as Ubuntu has it after TalkOS was installed.
        fn ubuntu() -> Self {
            Self::new(&[
                (
                    "org.gnome.shell.extensions.dash-to-dock manualhide",
                    "false",
                ),
                ("org.gnome.shell.extensions.dash-to-dock dock-fixed", "true"),
                (
                    "org.gnome.shell.extensions.dash-to-dock dock-position",
                    "'LEFT'",
                ),
                ("org.gnome.shell start-in-overview", "true"),
                ("org.gnome.desktop.interface enable-hot-corners", "true"),
                ("org.gnome.desktop.interface color-scheme", "'default'"),
                ("org.talkos.desktop hide-top-bar", "false"),
                ("org.talkos.desktop show-clock", "false"),
                ("org.talkos.desktop move-clock", "false"),
                ("org.talkos.desktop skip-overview", "false"),
                ("org.talkos.desktop clock-corner", "'top-right'"),
                ("org.talkos.desktop icons-hidden", "false"),
                ("org.talkos.desktop bare", "false"),
                ("org.talkos.desktop carried-over", "false"),
            ])
        }

        /// Answers a gsettings command from the map. Every other command fails,
        /// and so does setting something that isn't there.
        fn run(&self, command: &str) -> Outcome {
            let words: Vec<&str> = command.split(' ').collect();
            let answer = |text: Option<String>| Outcome {
                exit_code: Some(if text.is_some() { 0 } else { 1 }),
                stdout: text.unwrap_or_default(),
                ..Outcome::default()
            };
            let mut values = self.0.borrow_mut();
            match words.as_slice() {
                ["gsettings", "get", schema, key] => {
                    answer(values.get(&format!("{schema} {key}")).cloned())
                }
                ["gsettings", "set", schema, key, value @ ..] => {
                    let value = value.join(" ").replace("'\\''", "\u{1}");
                    let value = value.trim_matches(['\'', '"']).replace('\u{1}', "'");
                    let value = match value.parse::<bool>() {
                        Ok(_) => value,
                        Err(_) => format!("'{}'", value.trim_matches('\'')),
                    };
                    answer(values.insert(format!("{schema} {key}"), value))
                }
                _ => answer(None),
            }
        }
    }

    /// Checks that one piece can change and change back without the others.
    #[test]
    fn one_piece_never_touches_another() {
        let fake = Fake::ubuntu();
        let run = |c: &str| fake.run(c);
        let before = now(&run);
        change(&Wish::TopBar(false), &run);
        assert_eq!(
            now(&run),
            Now {
                top_bar: false,
                ..before.clone()
            }
        );
        change(&Wish::DockAt(Side::Bottom), &run);
        change(&Wish::TopBar(true), &run);
        assert_eq!(
            now(&run),
            Now {
                dock: Some((true, Side::Bottom)),
                ..before
            }
        );
    }

    /// Checks that the undo commands bring back exactly what was there.
    #[test]
    fn hiding_all_goes_back_to_exactly_what_was() {
        let fake = Fake::ubuntu();
        let run = |c: &str| fake.run(c);
        // Someone without a top bar and with the dock on the right.
        change(&Wish::TopBar(false), &run);
        change(&Wish::DockAt(Side::Right), &run);
        let before = fake.0.borrow().clone();
        let done = change(&Wish::HideAll, &run);
        assert!(done.failed.is_empty());
        assert_ne!(*fake.0.borrow(), before);
        for command in &done.undo {
            assert!(run(command).success(), "{command}");
        }
        assert_eq!(*fake.0.borrow(), before);
    }

    /// Checks that a hidden dock is shown when it is moved, and nothing else.
    #[test]
    fn a_hidden_dock_that_is_moved_comes_into_sight() {
        let fake = Fake::ubuntu();
        let run = |c: &str| fake.run(c);
        change(&Wish::HideAll, &run);
        assert_eq!(now(&run).dock, Some((false, Side::Left)));
        change(&Wish::DockAt(Side::Bottom), &run);
        assert_eq!(now(&run).dock, Some((true, Side::Bottom)));
        // The rest stays as hidden as it was.
        assert!(!now(&run).top_bar);
    }

    /// Checks that the old single switch is taken over, and only once.
    #[test]
    fn an_update_leaves_the_screen_as_it_was() {
        let fake = Fake::ubuntu();
        let run = |c: &str| fake.run(c);
        carry_over(&run);
        assert!(now(&run).top_bar, "never bare, so nothing changes");
        run("gsettings set org.talkos.desktop bare true");
        carry_over(&run);
        assert!(!now(&run).top_bar);
        assert!(now(&run).clock);
        // Only once: what is changed later stays changed.
        change(&Wish::TopBar(true), &run);
        carry_over(&run);
        assert!(now(&run).top_bar);
    }
}

// END OF FILE
