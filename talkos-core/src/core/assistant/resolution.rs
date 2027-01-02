// ============================================================================
// File: talkos-core/src/core/assistant/resolution.rs
// Module: Resolution (screen size and number of dots)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Changes how big everything on the screen is, and how many dots it has:
// "make the screen bigger", "set the screen to 1280x800", "put the screen
// back to normal".
//
//   - Tried first: a new size goes back by itself. On the screen a question
//     counts down, and "keep" is meant for that question, here as well as
//     there. So nobody is left with a screen they can not read.
//   - How it fits: the engine calls understand() and then resolution(), or
//     scale() for bigger and smaller. The TalkOS extension on the desktop
//     does the change, in size.js.
//   - An older extension is still there after an update until the next
//     sign-in. scale() has another way for that time.
// ============================================================================

use super::engine::{Assistant, Pending, Session};
use super::intent::Zoom;
use super::reply::{Choice, Reply};
use super::windows::call;
use crate::core::desktop::preferences::{Ask, To};
use crate::core::exec::plan::quote;
use crate::t;

/// What a click on "keep" says.
pub(super) const KEEP: &str = "keep";

// ============================================================================
// Public API
// ============================================================================

/// What the user wants with the resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// This one, as dots across and dots down.
    Set(u32, u32),
    /// What the screen asks for itself, and the usual size on it.
    Normal,
    /// More dots, so everything gets smaller.
    Finer,
    /// Fewer dots, so everything gets bigger.
    Coarser,
    /// Only asks which one it is, or which there are.
    Which,
}

/// One of these words has to be said, or it is not about the screen.
const SCREEN: &[&str] = &["screen", "display", "monitor", "resolution", "resolutions"];

/// Finds out what `text` wants with the resolution. None when it is about
/// something else, or only about bigger and smaller without the word
/// "resolution".
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .to_lowercase()
        .replace(['\'', '’'], "")
        .replace('×', "x");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 14 || !has(SCREEN) {
        return None;
    }
    let of_something_else = [
        "window",
        "windows",
        "picture",
        "photo",
        "image",
        "wallpaper",
        "background",
        "video",
        "file",
        "year",
        "years",
        "clock",
        "brightness",
        "lock",
        "saver",
        "time",
    ];
    if has(&of_something_else) {
        return None;
    }
    let dots = has(&["resolution", "resolutions"]);
    // A question changes nothing, whatever numbers are in it.
    let asks = [
        "what", "whats", "which", "how", "is", "are", "why", "list", "show",
    ]
    .contains(words.first()?);
    if asks {
        let several = has(&[
            "resolutions",
            "choose",
            "pick",
            "use",
            "available",
            "support",
        ]);
        let parts = [
            "text", "letters", "icons", "dock", "bar", "terminal", "why", "you",
        ];
        let size = has(&["screen", "display", "monitor"])
            && has(&["big", "large", "size", "pixels", "wide", "high", "many"]);
        let now = (size || dots) && !has(&parts);
        return (dots && several || now).then_some(Wish::Which);
    }
    if let Some((across, down)) = numbers(&words) {
        return Some(Wish::Set(across, down));
    }
    let goes_back = has(&["back", "reset", "restore", "return"]);
    let normal = has(&[
        "normal",
        "normally",
        "default",
        "usual",
        "original",
        "native",
        "recommended",
    ]);
    if normal || goes_back && (dots || has(&["size"])) {
        return Some(Wish::Normal);
    }
    if !dots {
        return None;
    }
    if has(&[
        "lower", "less", "coarser", "down", "drop", "reduce", "smaller", "decrease",
    ]) {
        return Some(Wish::Coarser);
    }
    has(&[
        "higher", "raise", "more", "finer", "up", "increase", "sharper", "bigger", "better",
    ])
    .then_some(Wish::Finer)
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// "1280x800", "1280 x 800", "1920 by 1080"
///
/// `words` is the sentence in small letters. None when there are no two numbers
/// that a screen can have. The limits keep out things like "2 by 4".
fn numbers(words: &[&str]) -> Option<(u32, u32)> {
    let fits = |across: &str, down: &str| {
        let size = (across.parse().ok()?, down.parse().ok()?);
        ((640..=16_384).contains(&size.0) && (400..=16_384).contains(&size.1)).then_some(size)
    };
    words
        .iter()
        .find_map(|w| w.split_once('x').and_then(|(a, d)| fits(a, d)))
        .or_else(|| {
            words
                .windows(3)
                .filter(|w| ["x", "by", "times"].contains(&w[1]))
                .find_map(|w| fits(w[0], w[2]))
        })
        .or_else(|| words.windows(2).find_map(|w| fits(w[0], w[1])))
}

/// Try a size, with the words for the question that shows on the screen.
///
/// `wish` is a word or a size that the extension knows, like "bigger", "125" or
/// "1280x800". Returns the command.
pub(super) fn try_size(wish: &str) -> String {
    let words = [
        // The extension puts the seconds in while it counts. So here the text
        // keeps the word {seconds} as it is.
        &t!("windows.size_question", seconds = "{seconds}"),
        t!("windows.keep"),
        t!("windows.go_back"),
    ]
    .map(quote);
    slowly(call("Size", &format!(" {wish} {}", words.join(" "))))
}

/// Returns the command that answers the question on the screen: keep the new
/// size, or go back.
fn answer_size(keep: bool) -> String {
    slowly(call("KeepSize", &format!(" {keep}")))
}

/// A screen may take a few seconds to come back in another size.
///
/// Returns `call` with 15 seconds in place of "--timeout 2".
fn slowly(call: String) -> String {
    let longer = call.replacen("--timeout 5 ", "--timeout 15 ", 1);
    debug_assert_ne!(longer, call, "the call has another time by now");
    longer
}

// ============================================================================
// Public API: Answers
// ============================================================================

/// "Keep", and nothing about what.
///
/// Lets the engine tell this from a yes.
pub(super) fn only_keep(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["please", "just", "paco", "yes", "no"].contains(w))
        .collect();
    matches!(
        words.as_slice(),
        ["keep"] | ["keep", "it" | "that" | "this" | "them" | "those"]
    )
}

/// What someone answers when they see a new size. `None` is no answer to it.
///
/// True keeps the new size, false goes back.
pub(super) fn keeps_the_size(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // "Still too small" is a new wish and not an answer.
    let sizes = ["bigger", "smaller", "small", "big", "tiny", "huge", "large"];
    let once_more = ["too", "still", "make", "bit", "more", "even", "screen"];
    if words.len() > 9 || numbers(&words).is_some() || has(&sizes) && has(&once_more) {
        return None;
    }
    let not = has(&["dont", "not", "no", "nope", "never"]);
    const BACK: &[&str] = &[
        "back", "undo", "revert", "original", "before", "old", "previous", "earlier", "hate",
        "worse", "awful", "cancel",
    ];
    if let Some(at) = words.iter().position(|w| BACK.contains(w)) {
        // "Don't put it back" keeps it, and "no, put it back" doesn't.
        let kept = words[..at]
            .iter()
            .any(|w| ["dont", "not", "never"].contains(w));
        return Some(kept);
    }
    if has(&[
        "keep", "keeps", "stay", "stays", "leave", "perfect", "good", "great", "better", "fine",
        "nice", "love", "like", "yes", "yeah", "yep", "ok", "okay", "sure", "right",
    ]) {
        return Some(!not);
    }
    not.then_some(false)
}

// ============================================================================
// Internal Helpers: What the Desktop Says
// ============================================================================

/// What the extension answers, sent as
/// `(uint32 125, uint32 100, '1920x1080', '1280x800')`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Said {
    /// How big everything is now, in percent.
    now: u32,
    /// How big it was before, in percent.
    was: u32,
    /// The resolution now.
    resolution: String,
    /// Before, or one that would do it, or all there are.
    other: String,
}

/// What came of asking the extension.
#[derive(Debug)]
enum Tried {
    /// It answered.
    Said(Said),
    /// Why not.
    DidntListen(String),
    /// The part on the desktop is an older one, or isn't there.
    NotThere,
}

/// Reads such an answer from `said`. None when there are not exactly two
/// numbers in front. A resolution that is missing gives an empty text.
fn read(said: &str) -> Option<Said> {
    // Cut at the quotes, the numbers are in the first part, the first
    // resolution in the second and the other one in the fourth.
    let mut parts = said.split('\'');
    let numbers: Vec<u32> = parts
        .next()?
        // The name of the type has a 32 in it that would be read as a number.
        .replace("uint32", "")
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect();
    let [now, was] = numbers.as_slice() else {
        return None;
    };
    Some(Said {
        now: *now,
        was: *was,
        resolution: parts.next().unwrap_or_default().to_string(),
        other: parts.nth(1).unwrap_or_default().to_string(),
    })
}

/// "1280 by 800", because an x is read out as a letter.
fn in_words(resolution: &str) -> String {
    match resolution.split_once('x') {
        Some((across, down)) => t!("windows.by", across = across, down = down),
        None => resolution.to_string(),
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Make everything on the screen bigger or smaller.
    ///
    /// Returns the question whether to keep it. When it can not go further, the
    /// reply says so.
    pub(super) fn scale(&mut self, session: &mut Session, zoom: Zoom) -> Reply {
        let wish = match zoom {
            Zoom::More => "bigger".to_string(),
            Zoom::Suits => "suits".to_string(),
            Zoom::Less => "smaller".to_string(),
            Zoom::Percent(percent) => percent.to_string(),
        };
        let bigger = zoom != Zoom::Less;
        match self.tried(&wish) {
            Tried::Said(said) if said.now != said.was => return self.keep_it(session, &said),
            Tried::Said(said) => return self.no_such_size(&said, bigger),
            Tried::DidntListen(why) => return self.didnt_listen(why),
            Tried::NotThere => {}
        }
        // The part on the desktop is from before an update until the next
        // sign-in, and there GNOME asks with a box of its own.
        let outcome = self.run_quietly(&call("Scale", &format!(" {wish}")));
        let Some(said) = read(&outcome.stdout).filter(|_| outcome.success()) else {
            return self.change_setting(&Ask {
                setting: "text size".to_string(),
                to: if bigger { To::More } else { To::Less },
            });
        };
        if said.now == said.was {
            return self.no_such_size(&said, bigger);
        }
        self.remember_change(
            &t!("windows.the_screen_is_at_now_tell", now = said.now),
            "screen size".into(),
            Vec::new(),
            vec![call("Scale", &format!(" {}", said.was))],
        )
        .stepping_aside()
    }

    /// Asks the extension to try `wish` and returns what came of it.
    fn tried(&self, wish: &str) -> Tried {
        let outcome = self.run_quietly(&try_size(wish));
        if let Some(said) = read(&outcome.stdout).filter(|_| outcome.success()) {
            return Tried::Said(said);
        }
        // These words in the error mean that the extension is not there, or too
        // old to know this call.
        let not_there = ["UnknownMethod", "ServiceUnknown", "talkos-desktop-key:"];
        match not_there.iter().any(|sign| outcome.stderr.contains(sign)) {
            true => Tried::NotThere,
            false => Tried::DidntListen(outcome.stderr),
        }
    }

    /// The reply for when the desktop said no. `why` is its own message and
    /// goes into the details.
    fn didnt_listen(&self, why: String) -> Reply {
        Reply::sorry(t!("windows.the_size_didnt_listen"))
            .details(why)
            .choice(t!("windows.its_page"), "open the display settings")
    }

    /// Why it doesn't get bigger, and what would make it so.
    fn no_such_size(&self, said: &Said, bigger: bool) -> Reply {
        let end = match bigger {
            true => t!("windows.any_bigger"),
            false => t!("windows.any_smaller"),
        };
        let another = !said.other.is_empty() && said.other != said.resolution;
        let mut reply = match another {
            true => Reply::say(t!(
                "windows.at_this_resolution",
                resolution = in_words(&said.resolution),
                was = said.was,
                end = end,
                other = in_words(&said.other)
            ))
            .choice(
                t!("windows.use_it", other = in_words(&said.other)),
                format!("set the screen to {}", said.other),
            ),
            false => Reply::say(t!(
                "windows.this_screen_is_at_and_doesnt",
                was = said.was,
                end = end
            )),
        };
        if bigger {
            reply = reply.choice(t!("windows.bigger_text"), "make the text bigger");
        }
        reply
    }

    /// None when the desktop can't tell: the computer itself knows too, only
    /// slower.
    fn which_resolutions(&mut self) -> Option<Reply> {
        let Tried::Said(said) = self.tried("modes") else {
            return None;
        };
        let now = in_words(&said.resolution);
        let mut reply = Reply::say(t!("windows.it_can_do", now = now));
        let others = said.other.split_whitespace();
        for one in others.filter(|one| *one != said.resolution).take(8) {
            reply = reply.choice(in_words(one), format!("set the screen to {one}"));
        }
        Some(reply)
    }

    /// Carries out `wish`, or tells which resolutions there are. None only when
    /// the desktop could not tell that.
    pub(super) fn resolution(&mut self, session: &mut Session, wish: &Wish) -> Option<Reply> {
        if *wish == Wish::Which {
            return self.which_resolutions();
        }
        Some(self.another_resolution(session, wish))
    }

    /// Tries another resolution. Returns the question whether to keep it, or
    /// says why nothing changed.
    fn another_resolution(&mut self, session: &mut Session, wish: &Wish) -> Reply {
        let word = match wish {
            Wish::Set(across, down) => format!("{across}x{down}"),
            Wish::Normal => "normal".to_string(),
            Wish::Finer => "finer".to_string(),
            Wish::Coarser => "coarser".to_string(),
            Wish::Which => "modes".to_string(),
        };
        let said = match self.tried(&word) {
            Tried::Said(said) => said,
            Tried::DidntListen(why) => return self.didnt_listen(why),
            Tried::NotThere => {
                return Reply::sorry(t!("windows.needs_a_new_sign_in"))
                    .choice(t!("windows.its_page"), "open the display settings")
            }
        };
        let now = in_words(&said.resolution);
        if said.now != said.was || !said.other.is_empty() && self.is_another(wish, &said) {
            return self.keep_it(session, &said);
        }
        match wish {
            Wish::Set(..) if word != said.resolution => Reply::say(t!(
                "windows.it_cant_do",
                wanted = in_words(&word),
                now = now
            ))
            .choice(t!("windows.what_it_can"), "which resolutions can I use?"),
            Wish::Finer | Wish::Coarser => Reply::say(t!("windows.no_other", now = now)),
            _ => Reply::say(t!("windows.it_is_that", now = now, was = said.was)),
        }
    }

    /// Whether it went to another resolution at the same size.
    ///
    /// The size in percent can be the same before and after, so the resolution
    /// is compared too. For Wish::Set it also has to be the one that was asked
    /// for, because without a change `other` is only a suggestion.
    fn is_another(&self, wish: &Wish, said: &Said) -> bool {
        match wish {
            Wish::Set(across, down) => {
                said.resolution == format!("{across}x{down}") && said.other != said.resolution
            }
            Wish::Normal | Wish::Finer | Wish::Coarser => said.other != said.resolution,
            Wish::Which => false,
        }
    }

    /// Asks whether the new size should stay, with a button for each answer and
    /// for one more step.
    fn keep_it(&mut self, session: &mut Session, said: &Said) -> Reply {
        // From now on the engine takes "keep" and "go back" as the answer to
        // this.
        session.pending = Some(Pending::Size);
        let another = !said.other.is_empty() && said.other != said.resolution;
        let mut reply = Reply::ask(
            match another {
                true => t!(
                    "windows.keep_this_resolution",
                    resolution = in_words(&said.resolution),
                    now = said.now
                ),
                false => t!("windows.keep_this_size", now = said.now),
            },
            KEEP,
        );
        reply.choices = vec![
            Choice::new(t!("windows.keep"), KEEP),
            Choice::new(t!("windows.go_back"), "go back"),
            Choice::new(t!("windows.bigger"), "make the screen bigger"),
            Choice::new(t!("windows.smaller"), "make the screen smaller"),
        ];
        reply
    }

    /// The answer to "keep this size?".
    ///
    /// With `keep` the change can still be taken back later with "undo that".
    pub(super) fn keep_the_size(&mut self, keep: bool) -> Reply {
        let outcome = self.run_quietly(&answer_size(keep));
        let Some(said) = read(&outcome.stdout).filter(|_| outcome.success()) else {
            return self.didnt_listen(outcome.stderr);
        };
        let now = in_words(&said.resolution);
        if !keep {
            return Reply::say(t!("windows.its_back_at", now = now, was = said.now));
        }
        let before = match said.other == said.resolution || said.other.is_empty() {
            true => said.was.to_string(),
            false => said.other.clone(),
        };
        // The second command says yes at once, so undo does not ask again.
        let undo = vec![try_size(&before), answer_size(true)];
        self.remember_change(
            &t!("windows.it_stays_at", resolution = now, now = said.now),
            "screen size".into(),
            Vec::new(),
            undo,
        )
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs understand() on all lines of a test file. Returns how many lines
    /// there are and what was wrong.
    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = match understand(text) {
                Some(Wish::Set(across, down)) => format!("{across}x{down}"),
                Some(other) => format!("{other:?}").to_lowercase(),
                None => "-".to_string(),
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    /// Proves that every sentence in this file is understood.
    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/resolution.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    ///
    /// At most one of four may be wrong.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/resolution_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    /// Proves what counts as keep, as go back, and as no answer at all.
    #[test]
    fn an_answer_to_a_new_size_is_heard() {
        for text in [
            "keep",
            "keep it",
            "yes",
            "that's better",
            "perfect",
            "looks good, leave it like that",
        ] {
            assert_eq!(keeps_the_size(text), Some(true), "{text}");
        }
        for text in ["no", "go back", "put it back", "don't keep it", "not good"] {
            assert_eq!(keeps_the_size(text), Some(false), "{text}");
        }
        for text in [
            "still too small",
            "make the screen bigger",
            "open firefox",
            "set the screen to 1280x800",
        ] {
            assert_eq!(keeps_the_size(text), None, "{text}");
        }
    }

    /// Proves that the answer of the desktop is read, also the shorter one from
    /// before an update.
    #[test]
    fn reads_what_the_desktop_says() {
        let said = read("(uint32 125, uint32 100, '1920x1080', '1280x800')\n").unwrap();
        assert_eq!((said.now, said.was), (125, 100));
        assert_eq!(in_words(&said.resolution), "1920 by 1080");
        assert_eq!(said.other, "1280x800");
        // From before an update.
        assert_eq!(read("(uint32 200, uint32 100)").unwrap().other, "");
        assert_eq!(read(""), None);
    }
}

// END OF FILE
