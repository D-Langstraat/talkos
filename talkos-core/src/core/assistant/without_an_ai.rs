// ============================================================================
// File: talkos-core/src/core/assistant/without_an_ai.rs
// Module: Without an AI (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers when no AI is here now, or only one that can talk and has no tools.
//
//   - Why so careful: then nobody understands a sentence, and nothing
//     pretends to.
//   - Orders: what is an order of Paco's own from the first to the last word
//     is known. A look is shown at once, and what changes something waits on
//     a button.
//   - The rest is talk for the model there is, or one honest sentence with
//     buttons for what comes nearest.
// ============================================================================

use super::brain::{Carries, Question};
use super::engine::{comes_from, Assistant, OnProgress, Pending, Session};
use super::intent::Intent;
use super::reading;
use super::reply::{Choice, Progress, Reply};
use super::understand::exactly;
use super::with_tools::doubts;
use super::{abilities, bash_or_talk, my_data, said_at, shape, temper};
use crate::core::ai_router::LlmChatMessage;
use crate::core::desktop::preferences;
use crate::t;

/// At most this many buttons stand under an answer that didn't work out.
const MOST_BUTTONS: usize = 3;

impl Assistant {
    /// Answers `text` without a model that could call tools.
    ///
    /// Tried in this order: a whole order, a command for a program that isn't
    /// here, a question about a picture, what is known about the person or
    /// TalkOS, and then plain talk if there is a model.
    pub(super) fn without_an_ai(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        // Taken out now, because each way below may ask a question of its own.
        // It is put back at the end when nothing came of the talk.
        let open = session.pending.take();
        if let Some(looks) = self.whole_order(text) {
            if looks {
                return self.as_settled(session, text, progress);
            }
            session.pending = Some(Pending::Offered(text.trim().to_string()));
            return Reply::ask(t!("without_an_ai.should_i", order = text.trim()), "yes");
        }
        if let bash_or_talk::Read::Without { script, program } =
            bash_or_talk::read_here(text, &(self.parts.apps)())
        {
            return self.no_such_program(session, &script, &program);
        }
        if let Some(reply) = self.looks_again(session, text, progress) {
            return reply;
        }
        // What they told him themselves, and what is written about TalkOS and him.
        if let Some(answer) = self.learned.recall(text) {
            return Reply::say(answer);
        }
        if let Some(answer) = self.canon_answer(text) {
            self.data_subject = my_data::is_about(text);
            return Reply::say(self.with_where_it_runs(answer)).for_anyone();
        }
        let talk = match self.brain.has_a_model() {
            true => self.plain_talk(session, text, progress),
            false => Reply::sorry(t!("without_an_ai.nobody")),
        };
        if !talk.ok && !talk.asks && open.is_some() {
            // Their yes still means what it was asked for.
            session.pending = open;
        }
        match talk.ok || talk.asks {
            true => talk,
            false => self.with_the_nearest(text, talk),
        }
    }

    /// Whether this is an order of his own with no word left over, and then
    /// whether it only shows something.
    ///
    /// None means that it is no such order. Some(true) means that it only shows
    /// something, Some(false) that it changes something.
    fn whole_order(&self, text: &str) -> Option<bool> {
        if preferences::word_for_word(text).is_some() {
            return Some(false);
        }
        let reading = reading::of(text)?;
        if self.left_of_it(text) > 0 || !self.knows(text) || self.plays_nothing_there(text) {
            return None;
        }
        let shows = matches!(exactly(text), Some(Intent::Open(_)));
        Some(reading.looks || shows)
    }

    /// Returns whether `text` is exactly what a row of the menu says, letter by
    /// letter.
    pub(super) fn is_in_the_menu(&self, text: &str) -> bool {
        let rows = self.menu().tabs.into_iter().flat_map(|tab| tab.sections);
        let rows = rows.flat_map(|part| part.rows);
        rows.flat_map(|row| row.choices)
            .any(|choice| choice.say == text)
    }

    /// How many words of an order nothing in it makes use of. "Painting
    /// shouldn't mute anything" has one in it, and is none.
    ///
    /// Also returns 0 for a text that isn't read as an order at all.
    pub(super) fn left_of_it(&self, text: &str) -> usize {
        let one_of_his = abilities::requests().any(|own| own.eq_ignore_ascii_case(text.trim()));
        if one_of_his || preferences::word_for_word(text).is_some() {
            return 0;
        }
        reading::of(text).map_or(0, |read| reading::left_anywhere(text, &read).len())
    }

    /// Puts buttons for the orders that come nearest to `text` in front of the
    /// buttons of `reply`. If there are none at all, it offers help and a model
    /// instead.
    pub(super) fn with_the_nearest(&self, text: &str, mut reply: Reply) -> Reply {
        let near = abilities::about(text).into_iter().map(|can| can.say);
        let near = near.filter(|say| self.knows(say)).take(MOST_BUTTONS);
        let near: Vec<Choice> = near.map(|say| Choice::new(say, say)).collect();
        reply.choices.splice(0..0, near);
        if reply.choices.is_empty() {
            reply = reply
                .choice(t!("engine.what_can_you_do_2"), "help")
                .choice(t!("engine.get_a_model"), "get a model");
        }
        reply.choices.truncate(MOST_BUTTONS);
        reply
    }

    /// Talk with a model that has no tools. It can do nothing and look nothing
    /// up, and it is told so.
    ///
    /// An answer that claims to have done or looked up something is asked for
    /// once more. If the second one claims it too, the person is told that this
    /// model only talks.
    fn plain_talk(&mut self, session: &mut Session, text: &str, progress: OnProgress) -> Reply {
        progress(Progress::Doing(t!("tools.thinking").into()));
        let system = self.how_to_talk();
        let now = said_at::by_the_clock("%A, %B %-d, %Y, %-I:%M %p");
        let now = chrono::Local::now().format(&now).to_string();
        let mut extra = t!("tools.it_is", now = now);
        if let Some(canon) = self.canon_for(text) {
            extra.push_str(&t!("tools.canon", facts = canon));
        }
        let theirs = self.learned.for_prompt(text);
        let known = match theirs.is_empty() {
            true => String::new(),
            false => t!("tools.about_them", facts = theirs),
        };
        let here = [extra.as_str(), &known].concat();
        let mut messages = self.with_what_was_said(&system, &here, text, true);
        // The cloud gets none of what is theirs.
        let out = (!self.brain.keeps_it_here())
            .then(|| self.with_what_was_said(&system, &extra, text, false));
        // The question is kept as it was really sent, in the list of what was
        // said.
        let put = messages.last().map(|last| last.content.clone());
        if let Some(turn) = self.turns.last_mut().filter(|turn| turn.role == "user") {
            turn.sent = put;
        }
        let mut out = out;
        let mut reply = self.ask_plainly(session, &messages, &out, progress);
        // The model hears why its answer can't stand, in both versions of the
        // talk.
        if let Some(doubt) = doubts(&reply.text, &[]).filter(|_| reply.ok) {
            for all in std::iter::once(&mut messages).chain(&mut out) {
                all.push(LlmChatMessage::new("assistant", reply.text.clone()));
                all.push(LlmChatMessage::new("user", doubt));
            }
            reply = self.ask_plainly(session, &messages, &out, progress);
            if reply.ok && doubts(&reply.text, &[]).is_some() {
                return Reply::sorry(t!("without_an_ai.only_talks"));
            }
        }
        reply.anyones = theirs.is_empty() || !comes_from(&reply.text, &theirs, text);
        reply
    }

    /// Asks the model once and returns its answer. `messages` is the talk for a
    /// model on this computer, `out` the version for the cloud, without what is
    /// known about the person.
    fn ask_plainly(
        &mut self,
        session: &mut Session,
        messages: &[LlmChatMessage],
        out: &Option<Vec<LlmChatMessage>>,
        progress: OnProgress,
    ) -> Reply {
        let question = Question {
            messages: messages.to_vec(),
            out: out.clone(),
            ..Question::with(Carries::OnlyTheirWords)
        };
        self.finish_answer(session, question, false, false, progress)
    }

    /// Returns the instructions for a model that only talks: who Paco is, that it
    /// has no tools, and how the person likes to be talked to.
    pub(super) fn how_to_talk(&self) -> String {
        let temper = self.parts.memory.load_character_settings();
        let brief = match self.learned.brief() {
            Some(true) => t!("tools.briefly"),
            Some(false) => t!("tools.in_full"),
            None => "",
        };
        [
            self.persona().as_str(),
            t!("without_an_ai.no_tools"),
            &shape::as_they_like(&self.settings.paco),
            &temper::for_the_model(&temper.unwrap_or_default()),
            brief,
        ]
        .join("\n")
    }
}

// END OF FILE
