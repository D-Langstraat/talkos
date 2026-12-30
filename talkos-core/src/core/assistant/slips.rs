// ============================================================================
// File: talkos-core/src/core/assistant/slips.rs
// Module: Slips of the Finger (reading typing mistakes)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads a sentence with typing mistakes in it as what was meant: "remove home
// shortcut form deskotp" becomes "remove home shortcut from desktop".
//
//   - How: words that nobody says but that sit next to one I know are
//     repaired. No model is asked, so it takes well under a millisecond a
//     word.
//   - Who uses it: every part of the assistant that recognises requests.
//     understand.rs and engine.rs go through `mended`.
//   - When a repair counts: only when the repaired sentence is a request that
//     is known. The caller says what fits, as a function. Without that, the
//     words stay as they were typed.
//   - Names are left alone. What comes after "called", or in quotes, is
//     spelled the way the user likes.
//   - Limit: the words to repair towards are English.
// ============================================================================

use crate::core::text::{edit_distance, is_jumble_of, is_typo_of};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

// ============================================================================
// Word Lists
// ============================================================================

/// Words worth repairing towards, the likelier ones first.
const TARGETS: &str = "\
open close show hide start stop turn switch make create delete remove find search move \
    copy rename put add get give take bring change set play pause skip launch run restart \
    reboot shutdown shut down lock sleep log logout sign undo redo again back check look tell \
    what where when who why how which whats wheres file files folder folders document \
    documents download downloads desktop picture pictures photo photos music video videos home \
    trash screenshot screenshots screen window windows terminal browser settings setting \
    internet wifi bluetooth network volume sound speaker speakers microphone brightness \
    brighter dimmer louder quieter quiet mute unmute dark light mode theme background \
    wallpaper color black white blue green dock bar taskbar panel clock icon icons shortcut \
    shortcuts button buttons cursor keyboard mouse touchpad magnifier zoom text font bigger \
    smaller larger wider taller shorter size slim top bottom left right middle center centered corner pin unpin \
    side full half behind front always never automatically app apps application applications \
    program programs calculator calendar email editor software update updates install \
    installed uninstall firefox chrome spotify thunderbird website page computer laptop \
    machine battery disk space storage memory power system error errors command commands \
    failed wrong broken working chat chats conversation conversations private message messages \
    history clear forget remember name learned meaning paste answer everything all key cloud \
    local voice speak read aloud listen talk reminder remind reminders timer alarm schedule \
    scheduled every today tomorrow tonight yesterday morning evening minute minutes hour hours \
    second seconds day days week month year monday tuesday wednesday thursday friday saturday \
    sunday list lists shopping weather forecast time date from into onto with without this \
    that these those there then them they the and for please can could would you your want \
    need have does don't didn't about called named new old last next previous first biggest \
    largest recent empty restore organize tidy convert resize compress extract backup print \
    share connect disconnect enable disable increase decrease raise lower reset notifications \
    notification disturb incognito transparent animations scroll newest oldest latest version \
    calculate happened explain ubuntu task lights notepad notes talkos paco pdf nautilus \
    libreoffice web closed opened deleted removed night airplane saver rotation upgrade wake \
    autostart startup press input output layout language password user users account printer \
    printers camera game games spreadsheet spreadsheets presentation texts edges edge speed \
    scale scaling resolution finance letters words question questions when's it's what's \
    where's who's i'm can't alarms recently resume song using went fail help did work talked \
    decide decided fix yourself code logs said";

/// Ordinary words that sit a letter away from one of those. They are what
/// they are, and are left alone. Lines of the file that begin with '#' are
/// notes about where the words come from.
const NEAR: &str = include_str!("near_words.txt");

/// What people type for short, and swapped letters in words that are too
/// short to be repaired by counting slips. The typed word comes first.
const SHORT: &[(&str, &str)] = &[
    ("u", "you"),
    ("ur", "your"),
    ("r", "are"),
    ("pls", "please"),
    ("plz", "please"),
    ("wat", "what"),
    ("wut", "what"),
    ("gimme", "give me"),
    ("lemme", "let me"),
    ("wanna", "want to"),
    ("tmrw", "tomorrow"),
    ("tmr", "tomorrow"),
    ("tonite", "tonight"),
    ("thru", "through"),
    ("ot", "to"),
    ("fo", "of"),
    ("ni", "in"),
    ("ym", "my"),
    ("ti", "it"),
    ("si", "is"),
    ("teh", "the"),
    ("gt", "get"),
    ("turnoff", "turn off"),
    ("turnon", "turn on"),
];

/// One word that is typed as two, as people do.
const SPLIT: &[(&str, &str)] = &[
    ("desk top", "desktop"),
    ("wi fi", "wifi"),
    ("short cut", "shortcut"),
    ("short cuts", "shortcuts"),
    ("wall paper", "wallpaper"),
    ("blue tooth", "bluetooth"),
    ("down loads", "downloads"),
    ("screen shot", "screenshot"),
    ("back ground", "background"),
    ("note pad", "notepad"),
    ("key board", "keyboard"),
    ("shut down", "shutdown"),
    ("re start", "restart"),
    ("re boot", "reboot"),
];

/// Two words typed as one start with one of these.
const STARTS: &[&str] = &[
    "open", "close", "show", "hide", "turn", "make", "remove", "delete", "put", "find", "move",
    "switch", "the", "my", "new", "to", "on", "off", "in", "at",
];

/// How many readings of one sentence are kept at most. Two or three doubtful
/// words is a lot already.
const TRIES: usize = 32;
/// The most words in a sentence that is repaired. Longer ones are talk, or
/// something that was pasted.
const LONGEST: usize = 25;

// ============================================================================
// Public API
// ============================================================================

/// Returns the sentence with its slips repaired, or None.
///
/// `fits` is asked about each reading, the likeliest first, and says whether
/// that is a request it knows. The first reading that fits is returned.
pub(super) fn mended(text: &str, fits: impl Fn(&str) -> bool) -> Option<String> {
    let all = readings(text);
    all.into_iter().find(|reading| fits(reading))
}

/// Returns the likeliest reading of `text`, for deciding what kind of thing
/// was said, or None when there is nothing to repair. Nothing checks here
/// that the result is a known request.
pub(super) fn likeliest(text: &str) -> Option<String> {
    readings(text).into_iter().next()
}

/// Every way to read a sentence with slips in it, the likeliest first. The
/// sentence as it was typed isn't among them.
///
/// Gives an empty list for text of more than one line, for text with more than
/// LONGEST words, and when nothing had to be repaired.
fn readings(text: &str) -> Vec<String> {
    if text.contains('\n') {
        return Vec::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() || words.len() > LONGEST {
        return Vec::new();
    }
    let mut found = Vec::new();
    let joined = joined(text);
    if let Some(joined) = &joined {
        found.push(joined.clone());
        let words: Vec<&str> = joined.split(' ').collect();
        found.extend(combined(&options(&words)));
    }
    found.extend(combined(&options(&words)));
    let typed = words.join(" ");
    found.retain(|reading| *reading != typed);
    found
}

/// Returns every word of TARGETS, the words that requests are made of. They
/// come in no particular order.
pub(super) fn everyday_words() -> impl Iterator<Item = &'static str> {
    targets().keys().copied()
}

/// Returns true if any word in `text` is one that requests are made of, or
/// one of the ordinary words near those. Such a text is hardly a name.
pub(super) fn any_everyday_word(text: &str) -> bool {
    text.to_lowercase().split_whitespace().any(|word| {
        targets().contains_key(word) || NEAR.lines().any(|l| l.split(' ').any(|w| w == word))
    })
}

/// Returns true if `word` is in the user's language or in English, going by
/// the word lists that the spelling check of the desktop uses.
///
/// Endings like "ing" and beginnings like "un" are taken off first, because
/// the lists hold mostly base words. A list is searched and not kept: it
/// would take several megabytes. Without a list on this computer the answer
/// is false.
pub(super) fn in_their_language(word: &str) -> bool {
    let language = std::env::var("LANG").unwrap_or_default();
    let language = language.split('.').next().unwrap_or_default();
    let mut lists = vec!["en_US"];
    if language.contains('_') && language != "en_US" {
        lists.push(language);
    }
    let low = word.to_lowercase();
    // The list has "on" and says that "only" comes from it, and "mind" for
    // "remind".
    let bases = ["", "s", "es", "ed", "d", "ing", "ly", "er", "r", "est"]
        .iter()
        .filter_map(|end| low.strip_suffix(end))
        .filter(|base| base.len() > 1);
    let bare = ["un", "re", "dis", "mis"]
        .iter()
        .filter_map(|start| low.strip_prefix(start))
        .filter(|base| base.len() > 2);
    // In a list each word has a line of its own, and "/" with letters behind it
    // when it has more forms. The line breaks make sure that the whole word is
    // found and not a part of a longer one.
    let marked: Vec<String> = bases
        .chain(bare)
        .flat_map(|base| [format!("\n{base}/"), format!("\n{base}\n")])
        .collect();
    lists.iter().any(|list| {
        std::fs::read(format!("/usr/share/hunspell/{list}.dic")).is_ok_and(|words| {
            let words = String::from_utf8_lossy(&words);
            marked.iter().any(|m| words.contains(m.as_str()))
        })
    })
}

/// Returns true if the English word list is on this computer. Without it,
/// `in_their_language` says no to every English word.
pub(super) fn has_their_words() -> bool {
    std::path::Path::new("/usr/share/hunspell/en_US.dic").exists()
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Puts together what SPLIT knows as one word ("desk top"), and returns the
/// whole sentence, or None when it did not get shorter.
///
/// The search runs on a copy in small letters, and each change is made in both
/// copies, so the capitals of the rest survive.
fn joined(text: &str) -> Option<String> {
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut low = format!(" {} ", plain.to_lowercase());
    // A position in one copy is only right in the other when both have the
    // same length. A few letters take more bytes in the other case.
    if low.len() != plain.len() + 2 {
        return None;
    }
    let mut plain = format!(" {plain} ");
    for (two, one) in SPLIT {
        while let Some(at) = low.find(&format!(" {two} ")) {
            for text in [&mut low, &mut plain] {
                text.replace_range(at + 1..at + 1 + two.len(), one);
            }
        }
    }
    let new = plain.trim();
    (new.len() < text.trim().len()).then(|| new.to_string())
}

/// Returns for each word what it may have been meant as, the likeliest first.
/// The word as it was typed is always the last option.
fn options(words: &[&str]) -> Vec<Vec<String>> {
    let low: Vec<String> = words.iter().map(|w| bare(w).to_lowercase()).collect();
    let mut a_name = false;
    let mut quoted = false;
    let mut all = Vec::new();
    for (i, word) in words.iter().enumerate() {
        quoted |= word.starts_with(['"', '\u{201c}']);
        let core = bare(word);
        // What something is called is spelled the way they like.
        let mut meant = match a_name || quoted {
            true => Vec::new(),
            false => meant_by(&low, i),
        };
        quoted &= !word.ends_with(['"', '\u{201d}']);
        a_name |= ["called", "named", "titled"].contains(&low[i].as_str());
        for option in &mut meant {
            *option = word.replacen(core, option, 1);
        }
        // A real word that may be the wrong one is tried as it is as well.
        let as_typed = word.to_string();
        meant.push(as_typed);
        all.push(meant);
    }
    all
}

/// Returns the sentences that the options make, the likeliest first, and at
/// most TRIES of them. Empty when no word has a second option.
fn combined(options: &[Vec<String>]) -> Vec<String> {
    if options.iter().all(|o| o.len() == 1) {
        return Vec::new();
    }
    // Each word adds its options to all the sentences so far. The place of an
    // option in its list is its cost, so the sum says how unlikely the whole
    // is. Cutting after every word keeps the number from exploding.
    let mut all: Vec<(usize, Vec<&str>)> = vec![(0, Vec::new())];
    for option in options {
        let mut next = Vec::new();
        for (cost, words) in &all {
            for (more, word) in option.iter().enumerate() {
                let mut words = words.clone();
                words.push(word);
                next.push((cost + more, words));
            }
        }
        next.sort_by_key(|(cost, _)| *cost);
        next.truncate(TRIES);
        all = next;
    }
    all.into_iter().map(|(_, words)| words.join(" ")).collect()
}

/// Returns the word without the punctuation at its two ends.
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// Returns what word `i` of the sentence `low` may have been meant as, the
/// likeliest first. Empty when the word is fine as it is.
///
/// It looks at real words in odd places first, then at SHORT, then at the words
/// of TARGETS that are a slip away, and last at two words typed as one.
fn meant_by(low: &[String], i: usize) -> Vec<String> {
    let word = low[i].as_str();
    let before = |n: usize| i.checked_sub(n).map_or("", |at| low[at].as_str());
    let switching = low[..i]
        .iter()
        .any(|w| ["turn", "switch", "shut", "trun", "tunr", "swich"].contains(&w.as_str()));
    let is_last = i + 1 == low.len();
    // Real words, in a place where they make no sense.
    let instead = match word {
        "form" | "fomr" | "frm" | "fro" if i > 0 && !is_last => {
            let a_form = [
                "a",
                "an",
                "the",
                "this",
                "that",
                "my",
                "your",
                "tax",
                "order",
                "web",
                "entry",
                "in",
                "fill",
                "each",
                "every",
                "new",
                "application",
                "which",
                "any",
                "some",
                "to",
            ];
            match word == "form" && a_form.contains(&before(1)) {
                true => None,
                false => Some("from"),
            }
        }
        "of" | "fo" | "offf" if switching => Some("off"),
        "no" | "onn" if switching => Some("on"),
        "quite" if ["be", "it", "sound", "keep", "volume", "more"].contains(&before(1)) => {
            Some("quiet")
        }
        "too" => Some("to"),
        "brink" if i == 0 => Some("bring"),
        "opens" if i == 0 => Some("open"),
        "bard" if ["task", "top", "side", "the"].contains(&before(1)) => Some("bar"),
        _ => None,
    };
    if let Some(instead) = instead {
        return vec![instead.to_string()];
    }
    if let Some((_, long)) = SHORT.iter().find(|(short, _)| *short == word) {
        return vec![long.to_string()];
    }
    let letters = word.chars().all(|c| c.is_alphabetic() || c == '\'');
    if !letters || word.chars().count() < 3 || is_a_word(word) {
        return Vec::new();
    }
    let mut close: Vec<(Nearness, &str)> = targets()
        .iter()
        .filter_map(|(target, rank)| {
            let same_letters = is_swap_of(word, target) || single(word) == single(target);
            if !(same_letters || is_typo_of(word, target) || is_jumble_of(word, target)) {
                return None;
            }
            let other_start = word.chars().next() != target.chars().next();
            let far = edit_distance(word, target);
            Some((
                (usize::from(!same_letters), far, other_start, *rank),
                *target,
            ))
        })
        .collect();
    close.sort_unstable();
    let mut meant: Vec<String> = close
        .into_iter()
        .take(3)
        .map(|(_, target)| target.to_string())
        .collect();
    // "Invoice" is one word, and no "in voice".
    if meant.is_empty() && !is_whole(word) {
        meant.extend(STARTS.iter().find_map(|start| {
            let rest = word.strip_prefix(start)?;
            (rest.len() > 2 && targets().contains_key(rest)).then(|| format!("{start} {rest}"))
        }));
    }
    meant
}

// ============================================================================
// Internal Helpers: Comparing Words
// ============================================================================

/// Real words that begin with another one, for a computer without a list.
const WHOLE: &[&str] = &[
    "invoice",
    "inside",
    "onscreen",
    "onset",
    "offset",
    "offside",
    "offscreen",
    "showtime",
    "turnkey",
];

/// Returns true if `word` is one whole word and must not be split after its
/// first part.
fn is_whole(word: &str) -> bool {
    WHOLE.contains(&word.trim_end_matches('s')) || in_their_language(word)
}

/// How far a word is from what was typed, to sort by. Less is nearer: the same
/// letters first, then fewer slips, the same start, and the likelier word.
type Nearness = (usize, usize, bool, usize);

/// Returns true if the two words differ only by two neighbours that stand the
/// wrong way round. It is the commonest slip, so it counts in short words too.
fn is_swap_of(typed: &str, meant: &str) -> bool {
    typed.len() == meant.len() && edit_distance(typed, meant) == 1 && {
        // One slip and the same letters can only be a swap. A changed letter
        // would leave other letters behind.
        let sorted = |word: &str| {
            let mut all: Vec<char> = word.chars().collect();
            all.sort_unstable();
            all
        };
        sorted(typed) == sorted(meant)
    }
}

/// Returns the word without doubled letters: "openn" gives "open", and
/// "wiifi" gives "wifi".
fn single(word: &str) -> String {
    let mut out = String::new();
    for c in word.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// Returns true if `word` needs no repair, because it is in TARGETS or in NEAR.
/// The set of NEAR is built at the first call and kept.
fn is_a_word(word: &str) -> bool {
    static NEAR_BY: OnceLock<HashSet<&'static str>> = OnceLock::new();
    let near = NEAR_BY.get_or_init(|| {
        NEAR.lines()
            .filter(|line| !line.starts_with('#'))
            .flat_map(str::split_whitespace)
            .collect()
    });
    targets().contains_key(word) || near.contains(word)
}

/// Returns the words of TARGETS, each with its rank. A lower rank is a likelier
/// word. The map is built at the first call and kept.
fn targets() -> &'static HashMap<&'static str, usize> {
    static WORDS: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    WORDS.get_or_init(|| {
        TARGETS
            .split_whitespace()
            .enumerate()
            .map(|(rank, word)| (word, rank))
            .collect()
    })
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// "invoice" is not read as "in voice", while "openfirefox" does become two
    /// words.
    #[test]
    fn a_whole_word_is_not_taken_apart() {
        for whole in ["open my invoice", "find the invoices", "the mouse offset"] {
            assert_eq!(likeliest(whole), None, "{whole}");
        }
        assert_eq!(likeliest("openfirefox").as_deref(), Some("open firefox"));
    }

    /// Typical slips have the right sentence among their readings, and a name
    /// after "called" keeps its spelling.
    #[test]
    fn slips_are_read_as_what_was_meant() {
        for (typed, meant) in [
            (
                "remove home shortcut form deskotp",
                "remove home shortcut from desktop",
            ),
            (
                "open ubunta task bar at bottom",
                "open ubuntu task bar at bottom",
            ),
            ("trun of teh wifi", "turn off the wifi"),
            ("Oepn my donwloads!", "open my downloads!"),
            ("deleet the fodler Carz", "delete the folder Carz"),
            ("openn the desk top", "open the desktop"),
            ("turnoff bluetoth", "turn off bluetooth"),
            ("remnid me in 5 mintues", "remind me in 5 minutes"),
            (
                "make a foldr called Finace form 2024",
                "make a folder called Finace form 2024",
            ),
        ] {
            assert!(
                readings(typed).contains(&meant.to_string()),
                "{typed}: {:?}",
                readings(typed)
            );
        }
        assert_eq!(
            likeliest("remove home shortcut form deskotp").as_deref(),
            Some("remove home shortcut from desktop")
        );
    }

    /// Sentences without a slip get no other reading, also when a word in them
    /// is close to a known one.
    #[test]
    fn words_that_are_right_are_left_alone() {
        for typed in [
            "fill in the form on the desktop",
            "the house on the mill road",
            "what did my aunt keep in the barn",
            "tell me a story about a clever fox",
            "a cup of coffee and some quite good bread",
            "is the store open",
            "notes.txt /home/me 12:30",
        ] {
            assert_eq!(readings(typed), Vec::<String>::new(), "{typed}");
        }
    }

    /// What comes after "called" or stands in quotes is not repaired.
    #[test]
    fn nothing_that_is_named_is_respelled() {
        assert!(readings("make a folder called Deskotp").is_empty());
        assert!(readings("rename it to \"fodler form\"").is_empty());
    }

    /// No word is both in NEAR and in TARGETS, because then the lists would
    /// contradict each other.
    #[test]
    fn the_lists_hold_what_they_should() {
        for word in NEAR.lines().filter(|l| !l.starts_with('#')) {
            for word in word.split_whitespace() {
                assert!(!targets().contains_key(word), "{word} is in both");
            }
        }
    }
}

// END OF FILE
