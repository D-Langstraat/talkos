// ============================================================================
// File: talkos-core/src/core/assistant/frustrated.rs
// Module: What Went Wrong (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Writes down when Paco got something wrong, as soon as it shows. The record
// is kept so that the user can look at it, and so that the same mistake shows
// when it is made twice.
//
//   - Four plain signs, and no guess at anybody's mood: they say that he got
//     it wrong, they take back what he picked himself, they stop him at
//     something that he picked himself, or they have to say the same thing for
//     the third time. "This printer drives me mad" is about a printer.
//   - Not here: he puts it right first. Asking what they meant is part of
//     that and happens where corrections are read (meant.rs), and what comes
//     out of it is learned there too. Nothing here asks a second time.
//   - Private: a private chat leaves no record, and secrets are blanked.
// ============================================================================

use super::engine::Assistant;
use super::manner::telling_words;
use super::meant::{correction, Correction};
use super::menu::{self, Kind, Row, Section};
use super::read_in::date_in_words;
use super::reply::Reply;
use super::yes_or_no::{confirmation, Confirmation};
use crate::core::exec::journal::redact;
use crate::core::frustrations::{Frustration, Happened, Sign, State};
use crate::core::keys::wipe;
use crate::core::text::shorten;
use crate::t;

/// The name of the page in the menu.
pub(super) const PAGE: &str = "what-went-wrong";
/// What the button beside one record says for the person. Its number follows.
const FORGET: &str = "forget frustration ";
/// What the button for all records says.
pub(super) const FORGET_ALL: &str = "clear the frustration log";
/// So many records stand on the page at most.
const ON_THE_PAGE: usize = 100;
/// So many times in a row the same wish came to nothing before saying it again
/// counts as a sign.
const SAID_IN_VAIN: usize = 2;
/// Behind one of these words stands the reason, when they say it.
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

/// The last thing he did, which may have gone wrong. It is kept until the next
/// line has come and shows whether it was wanted.
#[derive(Debug, Clone, Default)]
pub(super) struct Shaky {
    /// It was a question, and nothing is done yet.
    asks: bool,
    /// What they said.
    pub asked: String,
    /// What he answered.
    pub did: String,
    /// The order that he made of it. Empty when he took it as it was, or when he
    /// didn't follow.
    pub took_for: String,
    /// He picked something in it himself, or didn't follow at all.
    pub his_pick: bool,
    /// So many lines in a row about the same thing came to nothing.
    pub in_vain: usize,
}

// ============================================================================
// Internal Helpers: Reading the Signs
// ============================================================================

/// Returns their own words for why it bothered them, or None when they didn't
/// say.
fn why_in(text: &str) -> Option<&str> {
    let low = text.to_lowercase();
    // The place is found in the lower case copy and used in the original, so
    // both need the same number of bytes, or it is left alone.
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

/// Returns which sign of trouble the next line gives about the deed before it,
/// or None when it gives none.
fn sign_in(text: &str, before: &Shaky) -> Option<Sign> {
    // A no to "Shall I?" is an answer.
    if before.asks && matches!(confirmation(text), Some(Confirmation::No)) {
        return None;
    }
    // Nobody asked them anything, and they say no.
    let just_no = !before.asks
        && !before.did.trim_end().ends_with('?')
        && matches!(confirmation(text), Some(Confirmation::No));
    let says_so = just_no
        || matches!(
            correction(text),
            Some(Correction::NotThat | Correction::Meant(_))
        );
    if says_so {
        return Some(Sign::ToldHim);
    }
    let words = telling_words(text);
    let akin = telling_words(&before.asked)
        .iter()
        .any(|word| words.contains(word));
    (before.in_vain >= SAID_IN_VAIN && akin).then_some(Sign::SaidAgain)
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Looks for a sign in what they just said. Called with every line of theirs,
    /// before it is answered.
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

    /// Notes that the last deed was just undone. Counts only if Paco had picked
    /// something in it himself.
    pub(super) fn it_was_taken_back(&mut self, text: &str) {
        let before = self.shaky.take().filter(|before| before.his_pick);
        if let Some(before) = before {
            self.note_it_went_wrong(&before, Sign::TakenBack, text);
        }
    }

    /// Notes that they pressed Stop while he was at something he had picked.
    pub(super) fn it_was_stopped(&mut self) {
        let now = self.shaky.take().filter(|now| now.his_pick);
        if let Some(now) = now {
            self.note_it_went_wrong(&now, Sign::Stopped, "");
        }
    }

    /// Keeps what he just did, for the next line to say something about.
    ///
    /// `text` is what they said, `whole` the order that he made of it.
    pub(super) fn keep_for_the_next_line(&mut self, text: &str, whole: &str, reply: &Reply) {
        let words = telling_words(text);
        // A miss only adds to the row when it shares a word with the one
        // before.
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
            asks: reply.asks,
            his_pick: reply.missed || !reply.used.is_empty(),
            in_vain,
        });
    }

    /// Forgets the last deed, because another chat starts or a private one is
    /// over. Nothing said before goes on from there. The texts are wiped in
    /// memory, not only dropped.
    pub(super) fn forget_what_was_shaky(&mut self) {
        self.went_wrong = None;
        if let Some(mut before) = self.shaky.take() {
            wipe(&mut before.asked);
            wipe(&mut before.did);
            wipe(&mut before.took_for);
        }
    }

    /// Writes a record of it: what they asked, what he did and what they said
    /// to that. With "because" in it, their reason is kept too.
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
            grounds: "",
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

    /// Carries out the buttons of the page: forget one record or all of them.
    /// None when `text` is no such button.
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

    /// Answers "What frustrated me lately?" with the newest records and a button
    /// to the page.
    pub(super) fn what_frustrated_them(&self) -> Reply {
        const AT_ONCE: usize = 5;
        let some = self.frustrations.all(0, AT_ONCE);
        if some.is_empty() {
            return Reply::say(t!("went_wrong.nothing"));
        }
        let lines: Vec<String> = some.iter().map(in_a_line).collect();
        let mut reply = Reply::say(t!("went_wrong.lately", count = self.frustrations.count()));
        reply.about_them = true;
        reply
            .details(lines.join("\n"))
            .choice(t!("went_wrong.show_all"), PAGE)
    }

    /// Returns the row of the menu that leads to the page, with the number of
    /// records.
    pub(super) fn row_for_what_went_wrong(&self) -> Row {
        let many = t!("went_wrong.times", count = self.frustrations.count());
        menu::row(t!("went_wrong.title"), Kind::Opens, &[(&many, PAGE)], None)
            .more(t!("went_wrong.more"))
    }

    /// Returns the page with the newest records and the button to forget them
    /// all. It is empty when there are none.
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

// ============================================================================
// Internal Helpers: Showing a Record
// ============================================================================

/// Returns the local day of a time in milliseconds, in words.
fn day(ms: i64) -> String {
    let at = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default();
    date_in_words(at.with_timezone(&chrono::Local).date_naive())
}

/// Returns how it ended, in a few words.
fn ended(one: &Frustration) -> String {
    match one.state {
        State::Learned => t!("went_wrong.learned", should = one.should),
        State::Open => t!("went_wrong.open").to_string(),
        State::Settled => t!("went_wrong.settled").to_string(),
    }
}

/// Returns what he said, at most `most` letters of it. It will stand between
/// quotes with a full stop behind, so its own full stop goes.
fn he_said(did: &str, most: usize) -> String {
    shorten(did, most).trim_end_matches('.').to_string()
}

/// Returns one record as a line of text: the day, the wish, the answer and how
/// it ended.
fn in_a_line(one: &Frustration) -> String {
    t!(
        "went_wrong.line",
        day = day(one.at_ms),
        asked = shorten(&one.asked, 80),
        did = he_said(&one.did, 80),
        ended = ended(one)
    )
}

/// Returns one record as a row of the page, with a button to forget it.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A deed where Paco picked an app that nobody meant.
    fn picked() -> Shaky {
        Shaky {
            asks: false,
            asked: "draw the curtains".into(),
            did: "Opening Drawing.".into(),
            took_for: "open Drawing".into(),
            his_pick: true,
            in_vain: 0,
        }
    }

    /// Proves that each plain sign is seen, and that anger about something else
    /// is not.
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

    /// Proves that a reason is only kept when they said one.
    #[test]
    fn why_is_only_what_they_said() {
        assert_eq!(
            why_in("not that, because I'm in a call!"),
            Some("I'm in a call")
        );
        assert_eq!(why_in("no no no"), None);
    }
}

// END OF FILE
