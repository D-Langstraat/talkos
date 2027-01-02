// ============================================================================
// File: talkos-core/src/core/assistant/desktops.rs
// Module: Desktops (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows the desktops as one thing: how many, what each is called, what is on
// it and which one they look at.
//
//   - Always fresh: it's read from the desktop at the moment it's needed,
//     and every answer and every deed goes by that.
//   - Numbers: a desktop keeps its number wherever it stands, and may have
//     a name.
//   - How it fits in: `desktop_words` reads the sentence into a Deed, and
//     this file carries it out. Making, naming, moving and closing one goes
//     through TalkOS's part of the desktop, a shell extension.
//   - Safe: no window ever closes by it. What was on a desktop that closes
//     moves over to the one beside it.
//   - Limits: an older extension that still runs until the next sign-in can
//     list desktops and open things there, and not change them.
// ============================================================================

use super::desktop_words::{self, Deed, Half, Spot, Which};
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::reply::{Choice, Reply};
use super::so_now::{Desktop, Open, Space};
use super::windows::call;
use crate::core::desktop::apps::{self, Found};
use crate::core::exec::plan::quote;
use crate::t;

/// What was found, or what to say instead.
type Said<T> = Result<T, Box<Reply>>;

/// How long "it" can be the desktop that was talked about, in questions.
const STILL_THAT_ONE: usize = 2;

// ============================================================================
// Internal Helpers: Talking to the Desktop
// ============================================================================

/// Returns `said` as one quoted text for the desktop, so that a name like "3"
/// or "'x'" stays what it is.
///
/// There are two layers of quotes: the inner one for the desktop and the outer
/// one for Bash.
fn as_text(said: &str) -> String {
    let inside = said.replace('\\', r"\\").replace('\'', r"\'");
    quote(&format!("'{inside}'"))
}

/// Returns the command that changes a desktop.
///
/// `what` is the kind of change, like "rename" or "close", `which` the number
/// of the desktop, and `value` what the change needs, or nothing. `go` says
/// whether to show that desktop afterwards.
fn change(what: &str, which: u32, value: &str, go: bool) -> String {
    let which = as_text(&which.to_string());
    call(
        "Desktops",
        &format!(" {what} {which} {} {go}", as_text(value)),
    )
}

/// Returns the word for the place on the screen that an app gets. `nth` counts
/// the apps from 0, and matters only when two share the screen.
fn side_of(half: Half, nth: usize) -> &'static str {
    match half {
        Half::Left => "left",
        Half::Right => "right",
        Half::Whole => "maximize",
        Half::Split if nth == 0 => "left",
        Half::Split => "right",
    }
}

/// Returns the last number in an answer of the desktop, or 0 without one. The
/// answer looks like "(uint32 3,)", so the 32 in the name of the type is left
/// out.
fn number_in(out: &str) -> u32 {
    let mut numbers = out.rsplit(|c: char| !c.is_ascii_digit());
    let last = numbers.find(|n| !n.is_empty() && *n != "32");
    last.and_then(|n| n.parse().ok()).unwrap_or(0)
}

// ============================================================================
// Integration Points: What the Desktop Told
// ============================================================================

impl Desktop {
    /// Returns all that are in use, from left to right. The empty one that always
    /// waits at the end isn't.
    pub(super) fn in_use(&self) -> impl Iterator<Item = &Space> {
        self.spaces.iter().filter(|space| !space.spare)
    }

    /// Returns the desktop with this number, or None.
    fn space(&self, number: u32) -> Option<&Space> {
        self.spaces.iter().find(|space| space.number == number)
    }

    /// Returns what to call the desktop with this number: "School", or
    /// "desktop 3" if it has no name.
    pub(super) fn called(&self, number: u32) -> String {
        match self.space(number).map(|space| space.name.as_str()) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => t!("desktops.by_number", number = number),
        }
    }

    /// Returns the windows on one desktop, without those that are shown on all
    /// of them.
    fn windows_on(&self, number: u32) -> impl Iterator<Item = &Open> {
        let there = move |w: &&Open| w.desktop == number && !w.everywhere;
        self.windows.iter().filter(there)
    }

    /// Returns what is on a desktop as a list for a sentence: "Smart Terminal,
    /// Firefox, Files". Each app is named once.
    pub(super) fn what_is_on(&self, space: &Space) -> String {
        let mut names: Vec<String> = Vec::new();
        if space.home {
            names.push(t!("desktops.me").to_string());
        }
        for window in self.windows_on(space.number) {
            if !window.app.is_empty() && !names.contains(&window.app) {
                names.push(window.app.clone());
            }
        }
        match names.is_empty() {
            true => t!("desktops.nothing").to_string(),
            false => names.join(", "),
        }
    }

    /// Returns a button with one line that says all of one desktop. A press on it
    /// does what `to_do` says, such as "go to" or "close".
    fn line(&self, space: &Space, to_do: &str) -> Choice {
        let what = self.what_is_on(space);
        let number = t!("desktops.by_number", number = space.number);
        // Never a number in front, which would look like that of the button.
        let name = match space.name.is_empty() {
            true => capital(&number),
            false => t!(
                "desktops.name_and_number",
                name = space.name,
                number = number
            ),
        };
        let label = match space.number == self.here {
            true => t!("desktops.line_here", name = name, what = what),
            false => t!("desktops.line", name = name, what = what),
        };
        Choice::new(label, format!("{to_do} desktop {}", space.number))
    }

    /// Returns an answer with one button for each desktop in use. For anything
    /// but "go to" it is a question.
    fn lines(&self, says: String, to_do: &str) -> Reply {
        let mut reply = match to_do {
            "go to" => Reply::say(says),
            _ => Reply::ask_back(says),
        };
        reply.choices = self.in_use().map(|space| self.line(space, to_do)).collect();
        reply
    }

    /// Returns the number of the desktop `step` places further to the right, or to
    /// the left if `step` is below 0. It goes by the place where they stand. None
    /// at the end of the row.
    fn beside(&self, number: u32, step: i64) -> Option<u32> {
        let all: Vec<u32> = self.in_use().map(|space| space.number).collect();
        let at = all.iter().position(|n| *n == number)? as i64;
        usize::try_from(at + step)
            .ok()
            .and_then(|at| all.get(at).copied())
    }
}

/// The setting for whether web pages have a desktop of their own.
const WEB_APART: &str = "org.talkos.desktop web-apart";
/// The setting for whether an empty desktop waits at the end.
const SPARE: &str = "org.talkos.desktop spare-desktop";

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Answers something about the desktops, or returns None when `text` is about
    /// something else.
    ///
    /// `session` keeps a question that is still open, and `progress` hears about
    /// an app that starts.
    pub(super) fn desktops(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if !self.parts.desktop.has_preferences() {
            return None;
        }
        let recent = |at: usize| self.asked_so_far.saturating_sub(at) <= STILL_THAT_ONE;
        let last = self.desktop_talk.filter(|(_, at)| recent(*at));
        let there = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
        let goes_there = [
            "go there",
            "take me there",
            "switch to it",
            "go to it",
            "bring me there",
        ];
        if let (Some((number, _)), true) = (last, goes_there.contains(&there.as_str())) {
            return Some(self.go_to_desktop(number));
        }
        let about = there.split_whitespace().any(desktop_words::is_space);
        if self.desktop_names.is_none() && (about || there.split_whitespace().count() <= 8) {
            // Right after signing in the desktop may not answer yet, and then
            // the next sentence asks again.
            self.desktops_now();
        }
        // A name like "Desktop" says nothing by itself: every one is one.
        let mut names = self.desktop_names.clone().unwrap_or_default();
        names.retain(|name| !desktop_words::is_space(&name.to_lowercase()));
        // "My usual desktop" is turned into "desktop 2" first, so that the
        // reader of sentences only has to know numbers and names.
        let meant = match desktop_words::what_it_is_for(text) {
            Some((role, from, to)) => self.desktops_now().and_then(|now| {
                let one = now
                    .spaces
                    .iter()
                    .find(|space| now.own && space.role == role)?;
                let (before, after) = (text.get(..from)?, text.get(to..)?);
                Some(format!("{before}desktop {}{after}", one.number))
            }),
            None => None,
        };
        let text = meant.as_deref().unwrap_or(text);
        let deed = desktop_words::understand(text, &names).filter(|deed| {
            let that = last.is_some() && !self.desktop_in_passing;
            that || !desktop_words::leans_on_the_last(deed)
        })?;
        if let Deed::Follow(yes) = deed {
            return Some(self.go_along(yes));
        }
        let now = self.desktops_now()?;
        // An app that opens somewhere, when nothing here is called that.
        if let Deed::Open { what, .. } = &deed {
            if what
                .iter()
                .any(|one| self.opens_by_name(&now, one).is_none())
            {
                return None;
            }
        }
        self.desktop_in_passing = false;
        // An older part of me still runs until they sign in again.
        let any = matches!(
            deed,
            Deed::List | Deed::WhatIsOn(_) | Deed::WhereIs(_) | Deed::Open { .. } | Deed::Piece(..)
        );
        if !any && !now.keeps_numbers {
            return Some(Reply::sorry(t!("desktops.needs_the_new_part")));
        }
        Some(match self.with_desktops(session, &now, deed, progress) {
            Ok(reply) => reply,
            Err(instead) => *instead,
        })
    }

    /// Reads the desktops fresh, and keeps their names for the next sentence. None
    /// if the desktop doesn't answer.
    pub(super) fn desktops_now(&mut self) -> Option<Desktop> {
        let now = self.desktop_now()?;
        let names = now.spaces.iter().map(|space| space.name.clone());
        self.desktop_names = Some(names.filter(|name| !name.is_empty()).collect());
        Some(now)
    }

    /// Carries out one understood wish on the desktops as they are `now`. The
    /// error is not a failure of the program but the answer to give instead.
    pub(super) fn with_desktops(
        &mut self,
        session: &mut Session,
        now: &Desktop,
        deed: Deed,
        progress: OnProgress,
    ) -> Said<Reply> {
        Ok(match deed {
            Deed::List => {
                let count = now.in_use().count();
                now.lines(t!("desktops.these", count = count), "go to")
            }
            Deed::WhatIsOn(which) => {
                let number = self.which_desktop(now, &which, "go to")?;
                let space = now
                    .space(number)
                    .ok_or_else(|| Box::new(self.none_like_that(now)))?;
                let (name, what) = (now.called(number), now.what_is_on(space));
                self.desktop_talk = Some((number, self.asked_so_far));
                Reply::say(t!("desktops.on_it", name = name, what = what))
            }
            Deed::WhereIs(app) => self.where_an_app_is(now, &app),
            Deed::Make {
                spot,
                name,
                count,
                go,
            } => self.make_desktops(now, spot, name, count, go)?,
            Deed::Rename(which, name) => {
                let number = self.which_desktop(now, &which, "rename")?;
                match name {
                    Some(name) => self.name_desktop(now, number, &name),
                    None => {
                        let ask = t!("desktops.what_name", name = now.called(number));
                        session.pending = Some(Pending::DesktopName(number));
                        Reply::ask_back(ask)
                    }
                }
            }
            Deed::Close(which) => {
                let number = self.which_desktop(now, &which, "close")?;
                self.close_desktop(now, number)
            }
            Deed::CloseTheEmpty => self.close_empty_desktops(now),
            Deed::Move(which, spot) => {
                let number = self.which_desktop(now, &which, "go to")?;
                self.move_desktop(now, number, spot)?
            }
            Deed::Swap(one, two) => {
                let one = self.which_desktop(now, &one, "go to")?;
                let two = self.which_desktop(now, &two, "go to")?;
                let back = change("swap", one, &two.to_string(), false);
                match self.change_desktops("swap", one, &two.to_string(), false) {
                    0 => self.none_like_that(now),
                    _ => self.desktops_changed(t!("desktops.swapped").to_string(), vec![back]),
                }
            }
            Deed::Go(which) => {
                let number = self.which_desktop(now, &which, "go to")?;
                self.go_to_desktop(number)
            }
            Deed::Open { what, on, half, go } => {
                self.open_on_a_desktop(session, now, &what, &on, (half, go), progress)?
            }
            Deed::Piece(piece, hides) => {
                let (label, say) = match hides {
                    true => (t!("desktops.hide_on_all"), format!("hide the {piece}")),
                    false => (t!("desktops.show_on_all"), format!("show the {piece}")),
                };
                let mut reply = Reply::sorry(t!("desktops.same_on_all", piece = piece));
                reply.asks = true;
                reply.choice(label, say)
            }
            Deed::Follow(yes) => self.go_along(yes),
            Deed::Spare(yes) => self.one_ready(now, yes),
            Deed::For(which, role) => self.is_for(now, which.as_ref(), role)?,
        })
    }

    /// Sets what a desktop is for: which one web pages open on, which one has
    /// everything else, and which one is his.
    ///
    /// `role` is "web", "work" or "paco". Without `which`, the web gets no desktop
    /// of its own. This works only while TalkOS has a desktop to itself.
    fn is_for(&mut self, now: &Desktop, which: Option<&Which>, role: &str) -> Said<Reply> {
        if !now.own {
            return Err(Box::new(
                Reply::sorry(t!("own_desktop.only_with_one"))
                    .choice(t!("own_desktop.take_one"), super::own_desktop::TAKE),
            ));
        }
        let before = now.spaces.iter().find(|space| space.role == role);
        let which = match which {
            None => return Ok(self.web_apart(false)),
            Some(Which::New) if role == "web" => return Ok(self.web_apart(true)),
            Some(which) => which,
        };
        let number = self.which_desktop(now, which, "go to")?;
        if self.change_desktops("for", number, role, false) == 0 {
            return Err(Box::new(self.none_like_that(now)));
        }
        let back = match before {
            Some(space) => change("for", space.number, role, false),
            None => change("for", number, "none", false),
        };
        let name = now.called(number);
        let says = match role {
            "web" => t!("own_desktop.web_is_on", name = name),
            "paco" => t!("own_desktop.mine_is", name = name),
            _ => t!("own_desktop.the_rest_is_on", name = name),
        };
        Ok(self.desktops_changed(says, vec![back]))
    }

    /// Puts the web on a desktop of its own, or on the usual one beside their work.
    fn web_apart(&mut self, apart: bool) -> Reply {
        let set = |apart: bool| format!("gsettings set {WEB_APART} {apart}");
        let says = match apart {
            true => t!("own_desktop.web_has_one"),
            false => t!("own_desktop.web_with_the_rest"),
        };
        let was = self.look_up(&format!("gsettings get {WEB_APART}"));
        if was.stdout.trim() == apart.to_string() {
            return Reply::say(says);
        }
        if !self.run_quietly(&set(apart)).success() {
            return Reply::sorry(t!("desktops.needs_the_new_part"));
        }
        self.desktop_names = None;
        self.desktops_changed(says.to_string(), vec![set(!apart)])
    }

    /// Switches the empty desktop at the end on or off, the one that Ubuntu keeps.
    /// This works only while TalkOS has a desktop to itself.
    fn one_ready(&mut self, now: &Desktop, yes: bool) -> Reply {
        if !now.own {
            // As a window among others, all of that is Ubuntu's.
            return Reply::sorry(t!("own_desktop.only_with_one"))
                .choice(t!("own_desktop.take_one"), super::own_desktop::TAKE);
        }
        let set = |yes: bool| format!("gsettings set {SPARE} {yes}");
        let says = match yes {
            true => t!("desktops.one_is_ready"),
            false => t!("desktops.only_the_real"),
        };
        let was = self.look_up(&format!("gsettings get {SPARE}"));
        if was.stdout.trim() == yes.to_string() {
            return Reply::say(says);
        }
        if !self.run_quietly(&set(yes)).success() {
            return Reply::sorry(t!("desktops.needs_the_new_part"));
        }
        self.desktops_changed(says.to_string(), vec![set(!yes)])
    }

    /// Asks the desktop for a change. Returns the number of the desktop that it
    /// was about, or 0 if it didn't work. The parameters are those of `change`.
    fn change_desktops(&self, what: &str, which: u32, value: &str, go: bool) -> u32 {
        let outcome = self.run_quietly(&change(what, which, value, go));
        match outcome.success() {
            true => number_in(&outcome.stdout),
            false => 0,
        }
    }

    /// Answers with `says` and writes down the commands that take the change
    /// back.
    fn desktops_changed(&mut self, says: String, undo: Vec<String>) -> Reply {
        self.remember_change(&says, t!("desktops.about").into(), Vec::new(), undo)
    }

    /// Returns the answer for a desktop that isn't there, with those that are.
    fn none_like_that(&self, now: &Desktop) -> Reply {
        let mut reply = now.lines(t!("desktops.no_such_one").to_string(), "go to");
        reply.ok = false;
        reply
    }

    /// Shows the desktop with this number, and remembers it as the one that was
    /// talked about.
    pub(super) fn go_to_desktop(&mut self, number: u32) -> Reply {
        self.desktop_talk = Some((number, self.asked_so_far));
        self.place(super::place::Place::WorkspaceNumber(number))
    }

    /// Returns the number of the desktop that is meant. If there is none or it
    /// isn't clear, the error holds what to say.
    ///
    /// `to_do` is what a press on one of the offered desktops will do.
    fn which_desktop(&self, now: &Desktop, which: &Which, to_do: &str) -> Said<u32> {
        let last = self.desktop_talk.map(|(number, _)| number);
        let all: Vec<u32> = now.in_use().map(|space| space.number).collect();
        let found = match which {
            Which::Number(n) => Some(*n),
            Which::Named(name) => {
                let own = |space: &&Space| space.name.eq_ignore_ascii_case(name);
                now.spaces.iter().find(own).map(|space| space.number)
            }
            Which::Here => Some(now.here),
            Which::Next => now.beside(now.here, 1),
            Which::Previous => now.beside(now.here, -1),
            Which::Other => match all[..] {
                [one, two] => Some(if one == now.here { two } else { one }),
                _ => now.beside(now.here, -1).or(now.beside(now.here, 1)),
            },
            Which::First => all.first().copied(),
            Which::Last => all.last().copied(),
            Which::Yours => {
                let home = now.spaces.iter().find(|space| space.home);
                Some(home.map_or(now.here, |space| space.number))
            }
            Which::That | Which::New => last,
            Which::Unsaid if all.len() == 1 => all.first().copied(),
            Which::Unsaid => {
                return Err(Box::new(
                    now.lines(t!("desktops.which_one").to_string(), to_do),
                ));
            }
        };
        found
            .filter(|n| now.space(*n).is_some())
            .ok_or_else(|| Box::new(self.none_like_that(now)))
    }

    /// Answers on which desktops the app called `said` has a window, with a
    /// button to go to the first.
    fn where_an_app_is(&mut self, now: &Desktop, said: &str) -> Reply {
        let app = match apps::find(&(self.parts.apps)(), said) {
            Found::One(app) => app.name,
            _ => said.to_string(),
        };
        let same = |w: &&Open| w.app.eq_ignore_ascii_case(&app);
        let mut on: Vec<u32> = now.windows.iter().filter(same).map(|w| w.desktop).collect();
        on.sort_unstable();
        on.dedup();
        match on[..] {
            [] => Reply::say(t!("so_now.not_open", app = app)),
            [one] if one == now.here => Reply::say(t!("desktops.app_is_here", app = app)),
            _ => {
                let names: Vec<String> = on.iter().map(|n| now.called(*n)).collect();
                self.desktop_talk = Some((on[0], self.asked_so_far));
                let names = names.join(", ");
                Reply::say(t!("desktops.app_is_on", app = app, name = names))
                    .choice(t!("desktops.go_there"), format!("go to desktop {}", on[0]))
            }
        }
    }

    /// Returns the words that the desktop knows for a place, like "after 2". If the
    /// place names a desktop that isn't there, the error holds what to say.
    fn place_of(&self, now: &Desktop, spot: &Spot) -> Said<String> {
        let number = |which: &Which| match which {
            Which::Unsaid => Ok(now.here),
            which => self.which_desktop(now, which, "go to"),
        };
        Ok(match spot {
            Spot::Start => "start".into(),
            Spot::End => "end".into(),
            Spot::LeftOf(which) => format!("before {}", number(which)?),
            Spot::RightOf(which) => format!("after {}", number(which)?),
            Spot::Between(one, two) => {
                let at = |n: u32| now.spaces.iter().position(|space| space.number == n);
                let (one, two) = (number(one)?, number(two)?);
                let left = if at(one) < at(two) { one } else { two };
                format!("after {left}")
            }
        })
    }

    /// Makes `count` new desktops at `spot`, with or without a name, and
    /// answers where they are. A name that is taken already makes none.
    fn make_desktops(
        &mut self,
        now: &Desktop,
        spot: Spot,
        name: Option<String>,
        count: u32,
        go: Option<bool>,
    ) -> Said<Reply> {
        let taken = |name: &String| {
            let same = |space: &Space| space.name.eq_ignore_ascii_case(name);
            now.spaces.iter().any(same)
        };
        if let Some(name) = name.as_ref().filter(|name| taken(name)) {
            return Err(Box::new(Reply::sorry(t!(
                "desktops.has_that_name",
                name = name
            ))));
        }
        let place = self.place_of(now, &spot)?;
        let go = go.unwrap_or(self.settings.window.goes_to_new);
        let called = name.clone().unwrap_or_default();
        let made: Vec<u32> = (0..count.max(1))
            .map(|_| self.make_one(&place, &called, go))
            .filter(|number| *number > 0)
            .collect();
        let Some(first) = made.first().copied() else {
            return Err(Box::new(Reply::sorry(t!("desktops.not_made"))));
        };
        self.desktop_talk = Some((first, self.asked_so_far));
        if let Some(name) = &name {
            self.desktop_names
                .get_or_insert_default()
                .push(name.clone());
        }
        let undo = made.iter().rev().map(|n| change("close", *n, "", false));
        let undo = undo.collect();
        let says = match (&name, &made[..]) {
            (Some(name), _) => t!("desktops.made_called", name = name),
            (None, [_]) => {
                let place = match spot {
                    Spot::Start => t!("desktops.at_the_start").to_string(),
                    Spot::End => t!("desktops.at_the_end").to_string(),
                    Spot::LeftOf(Which::Here) => t!("desktops.to_the_left").to_string(),
                    Spot::RightOf(Which::Here) => t!("desktops.to_the_right").to_string(),
                    Spot::LeftOf(_) => t!("desktops.left_of_that").to_string(),
                    Spot::RightOf(_) => t!("desktops.right_of_that").to_string(),
                    Spot::Between(..) => t!("desktops.in_between").to_string(),
                };
                t!("desktops.made", place = place, number = first)
            }
            (None, all) => {
                let all: Vec<String> = all.iter().map(u32::to_string).collect();
                t!("desktops.made_some", numbers = all.join(", "))
            }
        };
        let reply = self.desktops_changed(says, undo);
        let reply = reply.choice_if(
            !go,
            t!("desktops.go_there"),
            format!("go to desktop {first}"),
        );
        Ok(reply.choice_if(
            name.is_none() && made.len() == 1,
            t!("desktops.rename"),
            format!("rename desktop {first}"),
        ))
    }

    /// Makes one desktop and returns its number, or 0 if that didn't work.
    fn make_one(&self, place: &str, name: &str, go: bool) -> u32 {
        let command = call(
            "Desktops",
            &format!(" make {} {} {go}", as_text(place), as_text(name)),
        );
        let outcome = self.run_quietly(&command);
        match outcome.success() {
            true => number_in(&outcome.stdout),
            false => 0,
        }
    }

    /// Names a desktop after they were asked what to call it. `said` is their
    /// answer, and small words like "call it" in front are left out.
    pub(super) fn name_desktop_as_said(&mut self, number: u32, said: &str) -> Reply {
        let said = said.trim().trim_matches(['"', '.', '\'']);
        let said = ["call it ", "name it ", "to "]
            .iter()
            .find_map(|start| {
                let head = said.get(..start.len())?;
                head.eq_ignore_ascii_case(start)
                    .then(|| &said[start.len()..])
            })
            .unwrap_or(said);
        if said.is_empty() || said.chars().count() > 40 || said.contains('\n') {
            return Reply::sorry(t!("desktops.too_long"));
        }
        match self.desktops_now() {
            Some(now) => self.name_desktop(&now, number, said),
            None => Reply::sorry(t!("desktops.needs_the_new_part")),
        }
    }

    /// Gives the desktop with this number a new name. Two can't have the same
    /// one.
    fn name_desktop(&mut self, now: &Desktop, number: u32, name: &str) -> Reply {
        let same = |space: &&Space| space.name.eq_ignore_ascii_case(name);
        if now
            .spaces
            .iter()
            .find(same)
            .is_some_and(|space| space.number != number)
        {
            return Reply::sorry(t!("desktops.has_that_name", name = name));
        }
        let before = now.space(number).map_or("", |space| space.name.as_str());
        // "Desktop 3" is what it's called without a name.
        let plain = name.eq_ignore_ascii_case(&t!("desktops.by_number", number = number));
        let new = if plain { "" } else { name };
        if self.change_desktops("rename", number, new, false) == 0 {
            return self.none_like_that(now);
        }
        self.desktop_talk = Some((number, self.asked_so_far));
        self.desktop_names.get_or_insert_default().push(name.into());
        let says = t!("desktops.renamed", number = number, name = name);
        self.desktops_changed(says, vec![change("rename", number, before, false)])
    }

    /// Closes a desktop and says where its windows went. The last one that is
    /// left can't be closed. To undo it, a new one is made in the same place
    /// and the windows are sent back.
    fn close_desktop(&mut self, now: &Desktop, number: u32) -> Reply {
        let moved: Vec<u64> = now.windows_on(number).map(|w| w.id).collect();
        let beside = now.beside(number, -1).or_else(|| now.beside(number, 1));
        let Some(beside) = beside else {
            return Reply::sorry(t!("desktops.the_only_one"));
        };
        let after = match now.beside(number, -1) {
            Some(left) => format!("after {left}"),
            None => "start".into(),
        };
        let name = now.called(number);
        if self.change_desktops("close", number, "", false) == 0 {
            return self.none_like_that(now);
        }
        let own = now.space(number).map_or("", |space| space.name.as_str());
        let again = format!(" make {} {} false", as_text(&after), as_text(own));
        let mut undo = vec![call("Desktops", &again)];
        // A new one gets the first number that is free, and with a gap that
        // isn't the one it had.
        let others: Vec<u32> = now.in_use().map(|space| space.number).collect();
        let comes_back_as = (1..)
            .find(|n| *n == number || !others.contains(n))
            .unwrap_or(number);
        undo.extend(
            moved
                .iter()
                .map(|id| call("Send", &format!(" {id} {comes_back_as}"))),
        );
        let beside = now.called(beside);
        let name = capital(&name);
        let says = match moved.len() {
            0 => t!("desktops.closed", name = name),
            count => t!(
                "desktops.closed_with",
                count = count,
                name = name,
                beside = beside
            ),
        };
        self.desktops_changed(says, undo)
    }

    /// Closes every desktop without a window, except the one they look at and
    /// the one of TalkOS.
    fn close_empty_desktops(&mut self, now: &Desktop) -> Reply {
        let empty: Vec<&Space> = now
            .in_use()
            .filter(|space| space.number != now.here && !space.home)
            .filter(|space| now.windows_on(space.number).next().is_none())
            .collect();
        let mut undo = Vec::new();
        for space in &empty {
            let after = match now.beside(space.number, -1) {
                Some(left) => format!("after {left}"),
                None => "start".into(),
            };
            if self.change_desktops("close", space.number, "", false) > 0 {
                let again = format!(" make {} {} false", as_text(&after), as_text(&space.name));
                undo.push(call("Desktops", &again));
            }
        }
        match undo.len() {
            0 => Reply::say(t!("desktops.none_empty")),
            count => self.desktops_changed(t!("desktops.closed_empty", count = count), undo),
        }
    }

    /// Moves a desktop to another place in the row, or says that it can't go
    /// further.
    fn move_desktop(&mut self, now: &Desktop, number: u32, spot: Spot) -> Said<Reply> {
        // "To the left" is one further to the left than it is now.
        let own = |which: &Which| self.which_desktop(now, which, "go to").ok() == Some(number);
        let beside = |step: i64| now.beside(number, step);
        let place = match &spot {
            Spot::LeftOf(which) if own(which) => beside(-1).map(|n| format!("before {n}")),
            Spot::RightOf(which) if own(which) => beside(1).map(|n| format!("after {n}")),
            spot => Some(self.place_of(now, spot)?),
        };
        let Some(place) = place else {
            return Err(Box::new(Reply::say(t!("desktops.no_further"))));
        };
        let was = match beside(-1) {
            Some(left) => format!("after {left}"),
            None => "start".into(),
        };
        if self.change_desktops("move", number, &place, false) == 0 {
            return Err(Box::new(self.none_like_that(now)));
        }
        self.desktop_talk = Some((number, self.asked_so_far));
        let undo = vec![change("move", number, &was, false)];
        Ok(self.desktops_changed(t!("desktops.moved").to_string(), undo))
    }

    /// Returns the name of the app, or of the folder, that is called this. None if
    /// there is neither.
    fn opens_by_name(&self, now: &Desktop, said: &str) -> Option<String> {
        let open = now
            .windows
            .iter()
            .find(|w| w.app.eq_ignore_ascii_case(said));
        if let Some(window) = open {
            return Some(window.app.clone());
        }
        if ["browser", "web browser", "internet"].contains(&said) {
            return Some("the browser".to_string());
        }
        match apps::find(&(self.parts.apps)(), said) {
            Found::One(app) => Some(app.name),
            _ => {
                let bare = said.trim_end_matches(" folder");
                self.folder(bare).map(|_| format!("my {bare} folder"))
            }
        }
    }

    /// Opens each thing in `what` on the desktop that `on` names, on a half of
    /// the screen if they said so.
    ///
    /// What is open already is moved there. `go` says whether to show that
    /// desktop, and without it their setting decides. If something can't be
    /// opened, the answer about that comes back as the error.
    fn open_on_a_desktop(
        &mut self,
        session: &mut Session,
        now: &Desktop,
        what: &[String],
        on: &Which,
        (half, go): (Option<Half>, Option<bool>),
        progress: OnProgress,
    ) -> Said<Reply> {
        let number = match on {
            // The one that waits at the end is as new as any.
            Which::New => match now.spaces.iter().find(|space| space.spare) {
                Some(spare) => spare.number,
                None => self.make_one("end", "", false),
            },
            on => match self.which_desktop(now, on, "go to") {
                Ok(number) => number,
                // "Desktop 3" with two in use is the empty one that waits.
                Err(no) => match (on, now.spaces.iter().find(|space| space.spare)) {
                    (Which::Number(_), Some(spare)) => spare.number,
                    _ => return Err(no),
                },
            },
        };
        // A browser opens on its own desktop, and the answer says why.
        if let [one] = what {
            let name = match self.opens_by_name(now, one) {
                Some(name) if name == "the browser" => {
                    self.usual_browser(&(self.parts.apps)()).map(|app| app.name)
                }
                name => name,
            };
            let says = name.and_then(|name| {
                let says = self.stays_off_his(&name, |_| Some(number))?;
                Some((name, says))
            });
            if let Some((name, says)) = says {
                let mut reply = self.do_the_order(session, &format!("open {name}"), progress);
                if reply.ok {
                    reply.text = [&reply.text, " ", &says].concat();
                }
                return Ok(reply);
            }
        }
        let follows = go.unwrap_or(!self.settings.window.stays_when_opening);
        // They said what they want in full, and this is the way to it.
        if follows && number != now.here {
            self.go_to_desktop(number);
        }
        let mut undo = Vec::new();
        let mut names = Vec::new();
        // Whether something is still on its way when the answer is given.
        let mut late = false;
        for (nth, one) in what.iter().enumerate() {
            let name = self.opens_by_name(now, one).unwrap_or_else(|| one.clone());
            let open = now.windows.iter().find(|w| w.app == name);
            let id = match open {
                Some(window) => {
                    if window.desktop != number {
                        self.run_quietly(&call("Send", &format!(" {} {number}", window.id)));
                        let back = format!(" {} {}", window.id, window.desktop);
                        undo.push(call("Send", &back));
                    } else if follows {
                        self.act_on(window.id, "show");
                    }
                    Some(window.id)
                }
                None => {
                    let before: Vec<u64> = self.windows().iter().map(|w| w.id).collect();
                    // Said before it starts, so a window that takes its time
                    // still comes to the right place.
                    let how = half.map_or("-", |half| side_of(half, nth));
                    let app = match name.starts_with("the ") || name.starts_with("my ") {
                        true => "",
                        false => name.as_str(),
                    };
                    let wish = as_text(&[&number.to_string(), how, app].join(" "));
                    self.run_quietly(&call("Send", &format!(" 0 {wish}")));
                    self.on_its_way = false;
                    self.opens_elsewhere = !follows && number != now.here;
                    let reply = self.do_the_order(session, &format!("open {name}"), progress);
                    self.opens_elsewhere = false;
                    let on_its_way = std::mem::take(&mut self.on_its_way);
                    late |= on_its_way;
                    if !reply.ok && !on_its_way {
                        if follows && number != now.here {
                            self.go_to_desktop(now.here);
                        }
                        return Err(Box::new(reply));
                    }
                    let new = self.windows().into_iter().find(|w| !before.contains(&w.id));
                    if let Some(window) = &new {
                        self.run_quietly(&call("Send", &format!(" {} {number}", window.id)));
                    }
                    new.map(|window| window.id)
                }
            };
            if let (Some(id), Some(half)) = (id, half) {
                self.act_on(id, side_of(half, nth));
            }
            let bare = name.trim_start_matches("my ").trim_start_matches("the ");
            names.push(capital(bare));
        }
        self.desktop_talk = Some((number, self.asked_so_far));
        self.desktop_in_passing = true;
        let names = match &names[..] {
            [first @ .., last] if !first.is_empty() => {
                t!("so_now.and", first = first.join(", "), last = last)
            }
            _ => names.join(""),
        };
        let there = now.called(number);
        let says = match late {
            true => t!(
                "desktops.opens_on_soon",
                count = what.len(),
                app = names,
                name = there
            ),
            false => t!(
                "desktops.opened_on",
                count = what.len(),
                app = names,
                name = there
            ),
        };
        let reply = match undo.is_empty() {
            true => Reply::say(says),
            false => self.desktops_changed(says, undo),
        };
        Ok(match (follows, number == now.here) {
            (_, true) => reply,
            (true, _) => reply.choice(
                t!("desktops.go_back"),
                format!("go to desktop {}", now.here),
            ),
            (false, _) => reply.choice(t!("desktops.go_there"), format!("go to desktop {number}")),
        })
    }

    /// Saves whether they come along when something opens on another desktop, and
    /// says so.
    fn go_along(&mut self, yes: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.window.stays_when_opening = !yes;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.run_quietly(&format!(
            "gsettings set org.talkos.desktop own-goes-along {yes}"
        ));
        Reply::say(match yes {
            true => t!("desktops.ill_take_you_there"),
            false => t!("desktops.youll_stay_here"),
        })
    }
}

/// Returns `name` with its first letter as a capital.
fn capital(name: &str) -> String {
    let mut chars = name.chars();
    let first = chars.next().unwrap_or_default();
    first.to_uppercase().chain(chars).collect()
}

// END OF FILE
