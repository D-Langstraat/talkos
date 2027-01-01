// ============================================================================
// File: talkos-core/src/core/assistant/programs.rs
// Module: Programs (the folder for installing, removing and updating)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Get rid of vlc", "update yourself": the AI names the program, and this file
// puts the same commands to the person as the sentences do.
//
//   - Nothing runs at once: each of these is shown first and waits for a yes,
//     and then for the password.
//   - A program goes by two names. What people call it stands in the menu of
//     the desktop, and the command needs the name of its package. For one that
//     is to go, the computer is asked which package its entry belongs to.
//   - Update is for Paco or for everything. Paco's own update is the newest
//     file in the share folder or in the downloads, see installers.rs.
//   - Looked at: what came of it is seen after the yes, where every command is
//     looked at.
// ============================================================================

use super::at_sign_in;
use super::blanks::{self, needed, one_of, text, Did, Takes, PROGRAMS};
use super::engine::{Assistant, Session};
use super::everyday::{self, Everyday};
use super::installers;
use super::intent::Intent;
use super::recipes;
use super::understand::exactly;
use super::upkeep::Upkeep;
use super::with_tools::{Found, Ran};
use crate::core::desktop::apps::{self, Found as App};
use crate::core::exec::plan::quote;
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const SHOW: &str = "show what starts by itself";
const DO: &[&str] = &["install", "remove", "update", SHOW];

/// What an update can be for.
const PACO: &[&str] = &["paco", "talkos", "yourself", "you", "taco"];
const EVERYTHING: &[&str] = &[
    "everything",
    "all",
    "ubuntu",
    "system",
    "the system",
    "computer",
    "programs",
    "all programs",
    "apps",
];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let what = Takes::Words(|| t!("folders.programs_what"));
    blanks::inputs(&[("do", Takes::OneOf(DO)), ("what", what)], &["do"])
}

/// Whether an order in words is one of the things of this folder.
pub(super) fn is_its(order: &str) -> bool {
    let of_a_package = match exactly(order) {
        Some(Intent::Recipe { command, .. }) => ["sudo apt-get install ", "sudo apt-get remove "]
            .iter()
            .any(|start| command.starts_with(start)),
        _ => false,
    };
    let updates = matches!(
        everyday::understand(order),
        Some(Everyday::Upkeep(Upkeep::Update))
    );
    of_a_package
        || updates
        || installers::understand(order).is_some()
        || at_sign_in::asks_what_starts(&order.to_lowercase())
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "programs".
    pub(super) fn in_programs(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.programs_by_blanks(session, input))
    }

    fn programs_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(PROGRAMS, input, "do", DO)?, "do")?;
        if to_do == SHOW {
            let reply = self.what_starts();
            let all = reply.details.unwrap_or_default();
            let says = [reply.text.as_str(), &all].join("\n");
            return Ok(Found::facts(says.trim()));
        }
        let what = text(input, "what");
        let low = what.clone().unwrap_or_default().to_lowercase();
        let quietly = &mut |_| {};
        let order = [to_do, " ", &low].concat();
        // Each of them asks by itself, so a question of theirs is answered with
        // that one and not with two.
        if let Some(waits) = self.waits_for_a_yes(order.trim()) {
            return waits;
        }
        match to_do {
            "update" if PACO.contains(&low.as_str()) => {
                let wish = installers::Wish::for_us();
                let reply = self.installers(session, &wish, "", quietly);
                self.hands_on(session, reply)
            }
            "update" if low.is_empty() => Err(blanks::missing("what")),
            "update" if EVERYTHING.contains(&low.as_str()) => {
                let reply = self.upkeep(session, Upkeep::Update, quietly);
                self.hands_on(session, reply)
            }
            "update" => Err(blanks::only_can("update", &["Paco", "everything"])),
            "install" => {
                let what = needed(what, "what")?;
                self.installs(session, &what)
            }
            _ => {
                let what = needed(what, "what")?;
                self.removes(session, &what)
            }
        }
    }

    // -- install ------------------------------------------------------------------

    fn installs(&mut self, session: &mut Session, what: &str) -> Did {
        let quietly = &mut |_| {};
        let low = what.to_lowercase();
        // A file that they have: "paint.deb", "the deb in my downloads".
        let is_a_file = low.ends_with(".deb") || low.ends_with(".bin") || low.contains('/');
        if is_a_file || low.split_whitespace().any(|word| word == "deb") {
            let name = is_a_file.then(|| what.to_string());
            let wish = installers::Wish::for_a_file(name);
            let reply = self.installers(session, &wish, "", quietly);
            return self.hands_on(session, reply);
        }
        // "A web browser" has no package, and firefox has.
        let package = apps::package_for(&low).map_or(low.replace(' ', "-"), str::to_string);
        self.puts_a_package(session, what, &package, false)
    }

    // -- remove -------------------------------------------------------------------

    fn removes(&mut self, session: &mut Session, what: &str) -> Did {
        let all = (self.parts.apps)();
        let low = what.to_lowercase();
        let is_installed = |this: &Self, package: &str| {
            let state = "dpkg-query -W -f='${db:Status-Status}'";
            let seen = this.look_up(&[state, " ", &quote(package)].concat());
            seen.stdout.trim() == "installed"
        };
        let package = match is_installed(self, &low.replace(' ', "-")) {
            true => Some(low.replace(' ', "-")),
            false => match apps::find(&all, what) {
                // Some have a menu entry that no package knows. Then the name that
                // they said is the best there is, and they see the command.
                App::One(app) => self.package_of(&app.id).or(Some(low.replace(' ', "-"))),
                _ => None,
            },
        };
        match package {
            Some(package) => self.puts_a_package(session, what, &package, true),
            None => {
                let names: Vec<String> = all.iter().map(|app| app.name.clone()).collect();
                Err(blanks::not_there(what, &names))
            }
        }
    }

    /// The package that an entry of the menu came with.
    fn package_of(&self, id: &str) -> Option<String> {
        let entry = ["*/applications/", id, ".desktop"].concat();
        let seen = self.look_up(&["dpkg-query -S ", &quote(&entry)].concat());
        let (package, _) = seen.stdout.lines().next()?.split_once(": ")?;
        // "vlc:amd64" is vlc.
        let name = package.split(':').next()?;
        Some(name.to_string())
    }

    /// Puts the command to them, the way "install vlc" does.
    fn puts_a_package(
        &mut self,
        session: &mut Session,
        what: &str,
        package: &str,
        removes: bool,
    ) -> Did {
        let Some((summary, command)) = recipes::for_package(package, removes) else {
            let says = t!("engine.i_cant_find_on_this_computer", missing = what);
            return Err(blanks::Stop::Why(says));
        };
        let recipe = Intent::Recipe { summary, command };
        let reply = self.act(session, recipe, &mut |_| {});
        self.hands_on(session, reply)
    }
}

// END OF FILE
