//! Looking at the screen, when asked and only then.
//!
//! It is off until the user turns it on. What helps most costs least: first
//! which windows are open, then the text of the one in front, read the way a
//! screen reader gets it. No picture is taken. What was read answers one
//! question and is not kept; for a cloud model it counts as the user's own,
//! so that asks first.

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::explain::Evidence;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::t;

const LOOK: &str = include_str!("look.js");
const ACCESS: &str = "org.gnome.desktop.interface toolkit-accessibility";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sight {
    /// Look, and answer this.
    Look(String),
    Allow(bool),
}

pub(super) fn understand(text: &str) -> Option<Sight> {
    let said = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("what is", "what's");
    let said = said.trim().trim_end_matches(['?', '.', '!']);
    let screen = said.contains("my screen") || said.contains("the screen");
    if [
        "look at my screen when i ask",
        "you can look at my screen",
        "you can see my screen",
        "you may look at my screen",
        "let paco see my screen",
        "turn on screen reading",
        "turn screen reading on",
        "turn on screen sight",
    ]
    .contains(&said)
    {
        return Some(Sight::Allow(true));
    }
    if [
        "don't look at my screen",
        "stop looking at my screen",
        "never look at my screen",
        "turn off screen reading",
        "turn screen reading off",
        "turn off screen sight",
    ]
    .contains(&said)
    {
        return Some(Sight::Allow(false));
    }
    let asks = [
        "what am i looking at",
        "what's this window",
        "what does this window",
        "what does this say",
        "what does it say on",
        "what's on my screen",
        "what's on the screen",
        "explain this window",
        "explain this page",
        "explain what i'm looking at",
        "explain what i'm seeing",
        "explain what's on",
        "read this window",
        "read this page",
        "read my screen",
        "read the screen",
        "look at this window",
        "look at this page",
        "look at my screen",
        "look at the screen",
        "summarize this page",
        "summarize this window",
        "sum up this page",
        "sum up this window",
        "help me with this window",
        "help me with this page",
        "can you see my screen",
        "can you see the screen",
    ];
    let looks = asks.iter().any(|a| said.starts_with(a))
        || (screen
            && ["what", "why", "how", "explain", "help"]
                .iter()
                .any(|w| said.starts_with(w))
            && (said.contains("on my screen") || said.contains("on the screen")));
    looks.then(|| Sight::Look(text.trim().to_string()))
}

impl Assistant {
    pub(super) fn sight(
        &mut self,
        session: &mut Session,
        wish: Sight,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            Sight::Allow(on) => self.allow_looking(on),
            Sight::Look(ask) if self.settings.screen.look => self.look(session, &ask, progress),
            Sight::Look(ask) => {
                session.pending = Some(Pending::Look(ask));
                Reply {
                    asks: true,
                    ..Reply::say(t!("look.i_cant_see_your_screen_unless"))
                }
                .choice(t!("look.let_you_look_when_i_ask"), "yes")
                .choice(t!("look.just_this_once"), "just this once")
                .choice(t!("look.no"), "no")
            }
        }
    }

    fn allow_looking(&mut self, on: bool) -> Reply {
        let mut settings = self.settings.clone();
        // Apps only hand out their text while this is on. It goes off again
        // unless it was already on, for someone who needs a screen reader.
        if self.parts.desktop.has_preferences() {
            let is_on = self
                .look_up(&format!("gsettings get {ACCESS}"))
                .stdout
                .trim()
                == "true";
            if on && !is_on {
                settings.screen.access_was_off = self
                    .run_quietly(&format!("gsettings set {ACCESS} true"))
                    .success();
            } else if !on && settings.screen.access_was_off {
                self.run_quietly(&format!("gsettings set {ACCESS} false"));
                settings.screen.access_was_off = false;
            }
        }
        settings.screen.look = on;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("look.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(if on {
            t!("look.ill_look_when_you_ask_and")
        } else {
            t!("look.im_not_looking_my_eyes_stay")
        })
    }

    /// Yes to looking: from now on, or just for this question.
    pub(super) fn look_after_yes(
        &mut self,
        session: &mut Session,
        ask: &str,
        progress: OnProgress,
    ) -> Reply {
        let allowed = self.allow_looking(true);
        if !allowed.ok {
            return allowed;
        }
        self.look(session, ask, progress)
    }

    /// Apps hand out their text only while that is on, so it is on for this
    /// one look and off again right after.
    pub(super) fn look_once(
        &mut self,
        session: &mut Session,
        ask: &str,
        progress: OnProgress,
    ) -> Reply {
        let off = self.parts.desktop.has_preferences()
            && self
                .look_up(&format!("gsettings get {ACCESS}"))
                .stdout
                .trim()
                == "false";
        if off {
            self.run_quietly(&format!("gsettings set {ACCESS} true"));
        }
        let mut reply = self.look(session, ask, progress);
        if off {
            self.run_quietly(&format!("gsettings set {ACCESS} false"));
            if !reply.ok && session.results.is_empty() {
                reply.text.push(' ');
                reply.text.push_str(t!("look.not_in_one_look"));
            }
        }
        reply
    }

    pub(super) fn look(&mut self, session: &mut Session, ask: &str, progress: OnProgress) -> Reply {
        progress(super::Progress::Doing(
            t!("look.looking_at_your_screen").into(),
        ));
        let open = self.windows();
        let Some(front) = open.iter().find(|w| w.is_showing()) else {
            return Reply::say(t!("look.i_see_no_open_windows_its"));
        };
        let read = self
            .look_up(&format!("gjs -c {} {}", quote(LOOK), quote(&front.title)))
            .stdout
            .trim()
            .to_string();
        if read.is_empty() {
            session.results.clear();
            return Reply::sorry(t!(
                "look.youre_in_but_it_doesnt_share",
                label = front.label()
            ));
        }
        let others: Vec<String> = open
            .iter()
            .filter(|w| w.id != front.id)
            .map(|w| w.label())
            .collect();
        let mut evidence = vec![Evidence::new(
            format!("your screen: {}", front.label()),
            read,
        )];
        if !others.is_empty() {
            evidence.push(Evidence::new("other open windows", others.join("\n")));
        }
        // The title of a window is written by whoever made the page, so it
        // stays with what was read and never gets into the question.
        let ask = format!("The user is looking at the window that is shown first, and asks: {ask}");
        self.explain_evidence(session, &ask, evidence, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_only_when_that_is_the_question() {
        for ask in [
            "what's on my screen?",
            "What am I looking at",
            "look at my screen and tell me what to click",
            "explain this page",
            "why is there an error on my screen",
        ] {
            assert_eq!(understand(ask), Some(Sight::Look(ask.into())), "{ask}");
        }
        for ask in [
            "i want the screen bigger",
            "turn off the screen",
            "what's the time",
            "make the screen warmer",
            "lock my screen",
            "how do i record my screen",
        ] {
            assert_eq!(understand(ask), None, "{ask}");
        }
        assert_eq!(
            understand("don't look at my screen"),
            Some(Sight::Allow(false))
        );
    }
}
