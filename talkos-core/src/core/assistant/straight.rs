//! What they say goes straight to the AI.
//!
//! It has the whole chat, the skills and a terminal at hand, so nothing guesses
//! before it what somebody could have meant. Only what leaves nothing to guess
//! is taken here: a phrase they taught him, Bash, a plain sum, a button, a key,
//! and the yes or no to a question that is open. What it wants to do then goes
//! through the same checks as anything else.
//!
//! Once there was a long row of rules in front of it. That made sense for a
//! small model that couldn't be trusted with an order, and it was fast. But
//! every rule only knew the words its author had thought of, and took what it
//! half understood away from the one who would have got all of it. The rules
//! that knew something, like how a setting is called and what it can be, are
//! skills and facts now. The ones that guessed have no use here.

use super::bash_or_talk::{self, Read};
use super::browser;
use super::engine::{pick, Assistant, OnProgress, Pending, Session};
use super::front::{is_a_plain_sum, only_asks_all_along, takes_from_before, whether_he_can};
use super::intent::Intent;
use super::private_chat;
use super::reply::{Choice, Reply};
use super::understand::exactly;
use super::with_tools::does_something;
use super::yes_or_no::{confirmation, heard, Heard};
use crate::core::paths;
use crate::core::settings::CARE;

/// "What's the secret of a good talk" is about no chat.
const WORDS_FOR_A_PRIVATE_CHAT: usize = 7;

impl Assistant {
    /// The next line of theirs may be a press on this. Only an order of his own
    /// can stand on a button, and what waited for a yes is left alone then.
    pub fn puts_on_a_button(&self, session: &mut Session, order: &str) -> bool {
        let known = self.knows(order);
        if known {
            session.pending = None;
            session.choices = vec![Choice::new(order, order)];
            session.in_exact_words = true;
        }
        known
    }

    /// The file or the page on a button of his. Somebody else chose that name,
    /// so nobody reads it for what it says: it is opened, and that is all.
    pub(super) fn what_the_button_opens(&mut self, session: &Session, text: &str) -> Option<Reply> {
        let order = self.on_a_button.clone()?;
        if order != text.trim() || session.pending.is_some() {
            return None;
        }
        let target = order.strip_prefix("open ")?;
        let path = self.parts.home.join(paths::expand_home(target));
        if target.starts_with(['/', '~']) && path.exists() {
            return Some(self.launch_target(target, &path.to_string_lossy()));
        }
        let is_a_page = target.starts_with("https://") || target.starts_with("http://");
        if !is_a_page || target.contains(char::is_whitespace) {
            return None;
        }
        Some(match browser::understand(&order) {
            Some(to) => self.browse(&to),
            None => self.launch_target(target, target),
        })
    }

    /// Nobody is there who could make something of it, and it isn't one of
    /// their own phrases.
    pub fn would_need_an_ai(&self, session: &Session, text: &str) -> bool {
        !self.has_tools()
            && self.nobody_knows_it(session, text)
            && self.their_words_for(text).is_none()
    }

    /// Words of his own, from a button, the menu, a tool or a phrase of theirs.
    pub(super) fn is_of_his_own(&self) -> bool {
        self.settled || self.pressed || self.by_menu || self.by_a_press || self.in_a_shortcut
    }

    /// Whether somebody has to understand this, and no rule can do it.
    pub(super) fn is_for_the_ai(&self, session: &Session, text: &str) -> bool {
        !self.is_of_his_own() && self.nobody_knows_it(session, text)
    }

    fn nobody_knows_it(&self, session: &Session, text: &str) -> bool {
        // The hello asked for it.
        if self.first_words && self.first_name(text).is_some() {
            return false;
        }
        // What he brought up himself has an answer that only he can place.
        if self.answers_what_came_up(text) {
            return false;
        }
        // Neither does a button of the hello, or a yes to what it offered.
        if (self.in_the_hello.get()).is_some_and(|offer| offer.answered(text).is_some()) {
            return false;
        }
        // It doesn't have to be reached for them to get away from it, to close
        // anything else that is open, or to begin a chat that knows nothing of
        // this one.
        let said = text.trim().trim_end_matches(['.', '!']);
        let closes = CARE.iter().any(|care| care.say.eq_ignore_ascii_case(said));
        if closes || matches!(exactly(text), Some(Intent::SetMode(_) | Intent::NewChat)) {
            return false;
        }
        if session.pending.is_some() {
            return self.leaves_it_open(session, text);
        }
        if pick(text, &session.choices).is_some() || is_a_plain_sum(text) {
            return false;
        }
        // Whoever reads along out there doesn't hear that they would rather not.
        let few = text.split_whitespace().count() <= WORDS_FOR_A_PRIVATE_CHAT;
        if few && private_chat::understand(text).is_some()
            || super::goes_along::understand(text).is_some()
            || super::old_talk::may_it_go(text).is_some()
        {
            return false;
        }
        if self.their_words_for(text).is_some() {
            return false;
        }
        match bash_or_talk::read_here(text, &(self.parts.apps)()) {
            Read::Bash { .. } => false,
            Read::Talk => !(bash_or_talk::is_one_word(text) && bash_or_talk::runs_alone(text)),
            Read::Without { .. } | Read::About { .. } => true,
        }
    }

    /// They say something else than yes or no to a step that waits for one.
    fn leaves_it_open(&self, session: &Session, text: &str) -> bool {
        let waits_for_a_yes = matches!(
            session.pending,
            Some(
                Pending::Job(_)
                    | Pending::Plan(_)
                    | Pending::Offered(_)
                    | Pending::OfferedWhole(_)
                    | Pending::Then(..)
                    | Pending::First(..)
            )
        );
        let answers = confirmation(text).is_some() || pick(text, &session.choices).is_some();
        waits_for_a_yes && !answers && self.says_more(session, text)
    }

    /// "Yes, that's fine" is all of an answer. "No, the blue one" and "only if
    /// it's safe" say more, for whoever can make something of it.
    fn says_more(&self, session: &Session, text: &str) -> bool {
        match heard(text, &session.question) {
            Heard::Yes | Heard::Always => false,
            Heard::No | Heard::Unclear => self.has_tools(),
            Heard::Other => true,
        }
    }

    /// What a phrase of theirs stands for.
    pub(super) fn their_words_for(&self, text: &str) -> Option<String> {
        let taught = self.learned.wants_word_for_word(text);
        // Learned from a press once, when nothing better was on offer.
        let taught = taught.filter(|way| !super::meant::names_another_thing(text, way));
        let taught = taught.or_else(|| self.what_they_told_me(text));
        taught.filter(|way| self.knows(way))
    }

    pub(super) fn straight_to_the_ai(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        session.pending = None;
        self.was_read = Some(text.to_string());
        // A question changes nothing. Whoever answers may see more in it than
        // its first word says, and then it is put to them.
        self.may_do = !only_asks_all_along(text) && !whether_he_can(text);
        self.insists = false;
        let before = self.what_came_before(text);
        let failed = self.failed_here;
        let knew = self.learned.list();
        let reply = match self.with_words {
            true => self.looks_again(session, text, progress),
            false => None,
        };
        let reply = reply.unwrap_or_else(|| {
            let about = self.about(text);
            self.converse_about(session, text, about, progress)
        });
        (self.may_do, self.insists) = (false, false);
        // The model here is gone or stuck. What the rules know works without.
        if !reply.ok && self.failed_here.is_some() && self.failed_here != failed {
            return self.answer(session, text, progress);
        }
        self.learns_from(text, &before, &reply);
        self.keeps_in_passing(session, text, &knew, reply)
    }

    /// One line, one order, and it worked: the next time these very words go
    /// without a question to anybody.
    fn learns_from(&mut self, text: &str, before: &str, reply: &Reply) {
        let mut did = reply.used.iter().filter(|one| does_something(&one.name));
        let (Some(only), None) = (did.next(), did.next()) else {
            return;
        };
        // A folder fills in blanks, so it says itself which order that was.
        let order = match super::blanks::ALL.contains(&only.name.as_str()) {
            true => self.in_an_order.clone().filter(|order| {
                let folder = self.folder_for(order);
                folder == Some(only.name.as_str())
            }),
            false => {
                let order = only.input["order"].as_str().map(str::to_string);
                order.or_else(|| super::by_name::as_an_order(&only.input))
            }
        };
        let Some(order) = order else {
            return;
        };
        let order = order.trim();
        // What others wrote may have been behind it.
        let read = reply.used.iter().any(super::others_words::was_brought);
        if !reply.ok || !only.went_well || !self.knows(order) || read {
            return;
        }
        // "And in London" means something else after another line.
        if !super::asking::leans_on_the_last(text) && !takes_from_before(order, text, before, 0) {
            self.note_what_it_meant(text, order, reply);
        }
    }
}
