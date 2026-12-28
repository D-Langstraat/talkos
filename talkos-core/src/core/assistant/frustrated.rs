//! What went wrong, written down when it shows.
//!
//! Four plain signs, and no guess at anybody's mood: they say that he got it
//! wrong, they take back what he picked himself, they stop him at something
//! that he picked himself, or they have to say the same thing for the third
//! time. "This printer drives me mad" is about a printer.
//!
//! He puts it right first. Asking what they meant is part of that and happens
//! where corrections are read; nothing here asks a second time. What comes out
//! of it is learned there too. This only keeps the record, so that they can
//! look at it and so that the same mistake shows when it is made twice.

use super::ambiguity::Reason;
use super::engine::Assistant;
use super::manner::telling_words;
use super::meant::{correction, Correction};
use super::menu::{self, Kind, Row, Section};
use super::read_in::date_in_words;
use super::reply::Reply;
use super::righted;
use super::yes_or_no::{confirmation, Confirmation};
use crate::core::exec::journal::redact;
use crate::core::frustrations::{Frustration, Happened, Sign, State};
use crate::core::keys::wipe;
use crate::core::text::shorten;
use crate::t;

pub(super) const PAGE: &str = "what-went-wrong";
const FORGET: &str = "forget frustration ";
const FORGET_ALL: &str = "clear the frustration log";
const ON_THE_PAGE: usize = 100;
/// So often the same wish came to nothing before it counts.
const SAID_IN_VAIN: usize = 2;
/// Behind one of these stands why, when they say it.
const BECAUSE: &[&str] = &[" because ", " since ", " cause ", " 'cause ", " cuz "];

/// Asked for by its name, or by the button of the menu.
pub(super) const ASKS: &[&str] = &[
    "what frustrated me lately",
    "what frustrated me",
    "what has frustrated me lately",
    "frustration log",
    "show the frustration log",
    "show my frustration log",
    "what's in my frustration log",
];

/// The deed that may have gone wrong, kept until the next line has come.
#[derive(Debug, Clone, Default)]
pub(super) struct Shaky {
    /// It was a question, and nothing is done yet.
    asks: bool,
    pub asked: String,
    pub did: String,
    /// The order that he made of it.
    pub took_for: String,
    pub decided: Option<Reason>,
    /// He picked something in it himself, or didn't follow at all.
    pub his_pick: bool,
    /// So many lines in a row came to nothing.
    pub in_vain: usize,
}

/// Their own words for why it bothered them. Nothing when they didn't say.
fn why_in(text: &str) -> Option<&str> {
    let low = text.to_lowercase();
    // The same places in both, or it is left alone.
    if low.len() != text.len() {
        return None;
    }
    let at = BECAUSE
        .iter()
        .filter_map(|word| low.find(word).map(|at| at + word.len()))
        .min()?;
    let why = text.get(at..)?.trim().trim_end_matches(['.', '!']);
    (why.split_whitespace().count() > 1).then_some(why)
}

/// What the next line says about the deed before it.
fn sign_in(text: &str, before: &Shaky) -> Option<Sign> {
    // A no to "Shall I?" is an answer.
    if before.asks && matches!(confirmation(text), Some(Confirmation::No)) {
        return None;
    }
    let read = righted::read(text);
    let says_so = matches!(
        correction(text),
        Some(Correction::NotThat | Correction::Meant(_))
    ) || read.says_so
        || read.against && read.wishes.is_empty();
    if says_so {
        return Some(Sign::ToldHim);
    }
    let words = telling_words(text);
    let akin = telling_words(&before.asked)
        .iter()
        .any(|word| words.contains(word));
    (before.in_vain >= SAID_IN_VAIN && akin).then_some(Sign::SaidAgain)
}

/// Whether he picked something himself. "No, blue" after a plain order that he
/// carried out is a change of mind, and no mistake of his.
fn is_his_pick(decided: Option<Reason>) -> bool {
    !matches!(
        decided,
        None | Some(Reason::Named | Reason::Taught | Reason::ForGood)
    )
}

impl Assistant {
    /// Called with every line of theirs, before it is answered.
    pub(super) fn see_if_it_went_wrong(&mut self, text: &str) {
        // A button of the menu is no word about the last answer.
        let before = self.shaky.clone().filter(|_| !self.by_menu);
        let sign = before.as_ref().and_then(|before| sign_in(text, before));
        if let Some((before, sign)) = before.zip(sign) {
            self.note_it_went_wrong(&before, sign, text);
        } else {
            self.went_wrong = None;
        }
    }

    /// The last deed was just undone.
    pub(super) fn it_was_taken_back(&mut self, text: &str) {
        let before = self.shaky.take().filter(|before| before.his_pick);
        if let Some(before) = before {
            self.note_it_went_wrong(&before, Sign::TakenBack, text);
        }
    }

    /// They pressed Stop while he was at it.
    pub(super) fn it_was_stopped(&mut self) {
        let now = self.shaky.take().filter(|now| now.his_pick);
        if let Some(now) = now {
            self.note_it_went_wrong(&now, Sign::Stopped, "");
        }
    }

    /// What he just did, for the next line to say something about.
    pub(super) fn keep_for_the_next_line(&mut self, text: &str, whole: &str, reply: &Reply) {
        let words = telling_words(text);
        let again = self.shaky.take().filter(|before| {
            let before = telling_words(&before.asked);
            before.iter().any(|word| words.contains(word))
        });
        let in_vain = match reply.missed {
            true => again.map_or(0, |before| before.in_vain) + 1,
            false => 0,
        };
        self.shaky = Some(Shaky {
            asked: text.to_string(),
            did: reply.text.clone(),
            took_for: match whole == text || reply.missed {
                true => String::new(),
                false => whole.to_string(),
            },
            decided: self.decided,
            asks: reply.asks,
            his_pick: is_his_pick(self.decided) || reply.missed,
            in_vain,
        });
    }

    /// Another chat starts, or a private one is over. Nothing said before
    /// goes on from there.
    pub(super) fn forget_what_was_shaky(&mut self) {
        self.went_wrong = None;
        if let Some(mut before) = self.shaky.take() {
            wipe(&mut before.asked);
            wipe(&mut before.did);
            wipe(&mut before.took_for);
        }
    }

    fn note_it_went_wrong(&mut self, before: &Shaky, sign: Sign, said: &str) {
        // A private chat leaves nothing behind.
        if self.is_private() {
            return;
        }
        // A key or a password that somebody typed isn't kept twice.
        let said = &*redact(said);
        let what = Happened {
            chat: self.conversation,
            asked: &redact(&before.asked),
            did: &shorten(&redact(&before.did), 400),
            took_for: &redact(&before.took_for),
            grounds: before.decided.map_or("", |reason| reason.in_words()),
            said,
        };
        match self.frustrations.note(&what, sign) {
            Ok(id) => {
                if let Some(why) = why_in(said) {
                    let _ = self.frustrations.because(id, why);
                }
                self.went_wrong = Some(id);
            }
            Err(e) => self.log("WARN", &format!("what went wrong wasn't kept: {e}")),
        }
    }

    /// It was put right, and he learned what it should have been.
    pub(super) fn it_should_have_been(&mut self, order: &str) {
        if let Some(id) = self.went_wrong.take() {
            let _ = self.frustrations.ends(id, Some(order));
        }
    }

    pub(super) fn about_frustrations(&mut self, text: &str) -> Option<Reply> {
        let text = text.trim();
        if text == FORGET_ALL {
            return Some(match self.frustrations.forget_all() {
                Ok(_) => Reply::say(t!("went_wrong.all_gone")),
                Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
            });
        }
        let id = text.strip_prefix(FORGET)?.parse().ok()?;
        Some(match self.frustrations.forget(id) {
            Ok(()) => Reply::say(t!("went_wrong.gone")),
            Err(e) => Reply::sorry(t!("meant.i_couldnt_forget_that", e = e)),
        })
    }

    /// "What frustrated me lately?"
    pub(super) fn what_frustrated_them(&self) -> Reply {
        const AT_ONCE: usize = 5;
        let some = self.frustrations.all(0, AT_ONCE);
        if some.is_empty() {
            return Reply::say(t!("went_wrong.nothing"));
        }
        let lines: Vec<String> = some.iter().map(in_a_line).collect();
        Reply::say(t!("went_wrong.lately", count = self.frustrations.count()))
            .details(lines.join("\n"))
            .choice(t!("went_wrong.show_all"), PAGE)
    }

    pub(super) fn row_for_what_went_wrong(&self) -> Row {
        let many = t!("went_wrong.times", count = self.frustrations.count());
        menu::row(t!("went_wrong.title"), Kind::Opens, &[(&many, PAGE)], None)
            .more(t!("went_wrong.more"))
    }

    pub(super) fn page_of_what_went_wrong(&self) -> Vec<Section> {
        let some = self.frustrations.all(0, ON_THE_PAGE);
        if some.is_empty() {
            return Vec::new();
        }
        let button = [(t!("went_wrong.forget_all"), FORGET_ALL)];
        let all = menu::row("", Kind::Acts, &button, None);
        vec![
            menu::section("", some.iter().map(as_a_row).collect()),
            menu::section("", vec![all]),
        ]
    }
}

fn day(ms: i64) -> String {
    let at = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default();
    date_in_words(at.with_timezone(&chrono::Local).date_naive())
}

/// How it ended, in a few words.
fn ended(one: &Frustration) -> String {
    match one.state {
        State::Learned => t!("went_wrong.learned", should = one.should),
        State::Open => t!("went_wrong.open").to_string(),
        State::Settled => t!("went_wrong.settled").to_string(),
    }
}

/// What he said, to stand between quotes with a full stop behind: its own
/// one goes.
fn he_said(did: &str, most: usize) -> String {
    shorten(did, most).trim_end_matches('.').to_string()
}

fn in_a_line(one: &Frustration) -> String {
    t!(
        "went_wrong.line",
        day = day(one.at_ms),
        asked = shorten(&one.asked, 80),
        did = he_said(&one.did, 80),
        ended = ended(one)
    )
}

fn as_a_row(one: &Frustration) -> Row {
    let label = format!("\"{}\"", shorten(&one.asked, 80));
    let forget = format!("{FORGET}{}", one.id);
    let button = [(t!("how_you_talk.forget"), forget.as_str())];
    let mut row = menu::row(&label, Kind::Acts, &button, None);
    let mut about = t!("went_wrong.he_did", did = he_said(&one.did, 120));
    if !one.why.is_empty() {
        about += &t!("went_wrong.you_said_why", why = shorten(&one.why, 120));
    }
    row.about = Some(format!("{about} {}", ended(one)));
    row.aside = Some(match one.times {
        1 => day(one.at_ms),
        times => t!(
            "went_wrong.again",
            day = day(one.at_ms),
            count = times as usize
        ),
    });
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked() -> Shaky {
        Shaky {
            asks: false,
            asked: "draw the curtains".into(),
            did: "Opening Drawing.".into(),
            took_for: "open Drawing".into(),
            decided: None,
            his_pick: true,
            in_vain: 0,
        }
    }

    #[test]
    fn plain_signs_count_and_loud_words_about_something_else_dont() {
        for text in [
            "not that",
            "that's not what I asked",
            "no no no",
            "no, I meant lock the screen",
        ] {
            assert_eq!(sign_in(text, &picked()), Some(Sign::ToldHim), "{text}");
        }
        for text in [
            "this printer drives me mad",
            "what a terrible match last night",
            "thanks",
            "now open my downloads",
        ] {
            assert_eq!(sign_in(text, &picked()), None, "{text}");
        }
        let asked = Shaky {
            asks: true,
            ..picked()
        };
        assert_eq!(sign_in("no", &asked), None);
        let vain = Shaky {
            in_vain: 2,
            ..picked()
        };
        let again = "shut the curtains!";
        assert_eq!(sign_in(again, &vain), Some(Sign::SaidAgain));
        assert_eq!(sign_in(again, &picked()), None);
    }

    #[test]
    fn why_is_only_what_they_said() {
        assert_eq!(
            why_in("not that, because I'm in a call!"),
            Some("I'm in a call")
        );
        assert_eq!(why_in("no no no"), None);
    }
}
