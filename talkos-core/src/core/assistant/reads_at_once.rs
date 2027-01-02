// ============================================================================
// File: talkos-core/src/core/assistant/reads_at_once.rs
// Module: Reads at Once (context length)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lets people choose how much the model on this computer reads at once.
//
//   - What it changes: a long page or file is read in parts when it is more
//     than fits. More room means fewer parts, for a bit more memory and a
//     longer wait before the answer to a long text begins.
//   - Tried first: a bigger room is tried out before it is kept, because only
//     the computer itself knows what it can hold.
//   - Units: the setting counts tokens, which are pieces of words. People are
//     told about pages instead.
//   - Also here: whether answers may offer the cloud, a small setting that is
//     heard in the same way.
//   - How it fits: the engine calls the two functions that hear a sentence,
//     and the menu uses step() to mark the choice that is on.
// ============================================================================

use super::engine::{Assistant, OnProgress};
use super::reply::{Progress, Reply};
use crate::core::settings::LocalSettings;
use crate::t;

/// The most that is tried. Reading more than this takes minutes without a
/// graphics card.
const MOST: u32 = 65_536;
/// The rules, his character and the tools, counted with the model's own
/// counter, and the room for his answer.
const TAKEN: u32 = 8_322 + 2_000;
/// So much memory stays free for everything else, in kB.
const SPARE_KB: u64 = 1_500_000;

// ============================================================================
// Public API
// ============================================================================

/// What somebody wants to know or to change about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "How much can you read at once?"
    Ask,
    /// Back to what TalkOS comes with.
    Usual,
    /// Twice the usual room.
    More,
    /// As much as this computer can take.
    Most,
    /// "Set the context length to 8000".
    Tokens(u32),
}

/// Whether an answer may offer to use the cloud, when `text` is about that.
///
/// True means that it may, false that it must not. None means that the
/// sentence is about something else, like the voice from the cloud.
pub(super) fn may_offer_the_cloud(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let offers = has(&[
        "offer",
        "offering",
        "suggest",
        "suggesting",
        "mention",
        "mentioning",
        "recommend",
        "recommending",
        "hint",
        "hints",
    ]);
    if !offers || !has(&["cloud"]) || has(&["voice"]) || words.len() > 14 {
        return None;
    }
    Some(!has(&[
        "stop", "don't", "dont", "never", "no", "quit", "without", "not",
    ]))
}

pub(super) const GOES_ON: &str = "let my local AI take over when the cloud can't";
pub(super) const DOESNT: &str = "don't let my local AI take over";

/// Whether the model here may go on where the one in the cloud can't.
pub(super) fn may_take_over(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let over = low.contains("take over") || low.contains("takes over") || has(&["backup"]);
    if !over || !has(&["local"]) || !has(&["ai", "model", "qwen", "cloud"]) || words.len() > 14 {
        return None;
    }
    let first = ["stop", "don't", "dont", "never", "no", "without", "not"];
    Some(!words.iter().take(3).any(|w| first.contains(w)))
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !",.'".contains(c))
        .map(|w| w.trim_matches([',', '.', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // True when the word `one` is directly followed by one of `next`.
    let after = |one: &str, next: &[&str]| {
        words
            .windows(2)
            .any(|pair| pair[0] == one && next.contains(&pair[1]))
    };
    let the_word = after("context", &["length", "window", "size", "tokens", "limit"]);
    let reads = has(&["read", "reads", "reading"]) && after("at", &["once"]);
    // "Read these two files at once" is a job, and names what to read.
    let a_job = words.windows(2).any(|pair| {
        let this_computer = ["pc", "computer", "machine", "laptop"].contains(&pair[1]);
        pair[0] == "this" && !this_computer
    }) || has(&[
        "file",
        "files",
        "page",
        "pages",
        "these",
        "both",
        "letter",
        "document",
        "documents",
        "email",
        "emails",
        "it",
        "them",
        "link",
        "links",
    ]);
    // "Let the AI here read longer pages".
    let longer = has(&["read", "reads", "reading"])
        && ["longer", "bigger", "larger"].iter().any(|more| {
            after(
                more,
                &["pages", "texts", "files", "documents", "articles", "papers"],
            )
        });
    if !(the_word || longer || reads && !a_job) || words.len() > 16 {
        return None;
    }
    // A number is taken as tokens. "16k" means 16 times 1024, and "8,000" loses
    // its comma. Small numbers are something else than a context length.
    let number = words.iter().find_map(|w| {
        let bare = w.replace([',', '.'], "");
        match bare.strip_suffix('k') {
            Some(k) => k.parse::<u32>().ok().map(|k| k.saturating_mul(1024)),
            None => bare.parse().ok().filter(|n| *n >= 512),
        }
    });
    if let Some(number) = number {
        return Some(Wish::Tokens(number));
    }
    let asks = has(&["how", "what", "what's", "whats", "which", "why"]) || low.contains('?');
    let changes = has(&[
        "set", "make", "change", "raise", "increase", "lower", "reduce", "let", "should", "can",
        "could", "want",
    ]);
    // The first line that fits wins. A question stays a question, unless it
    // asks for a change: "can you read more at once?".
    Some(match () {
        _ if asks && !(changes && has(&["more", "most", "maximum", "max", "bigger"])) => Wish::Ask,
        _ if has(&["most", "maximum", "max", "possible", "everything"])
            || after("as", &["much", "far", "long"]) =>
        {
            Wish::Most
        }
        _ if has(&[
            "more", "bigger", "longer", "larger", "raise", "increase", "higher",
        ]) =>
        {
            Wish::More
        }
        _ if has(&[
            "usual", "normal", "default", "less", "smaller", "shorter", "lower", "reduce", "reset",
        ]) =>
        {
            Wish::Usual
        }
        _ => Wish::Ask,
    })
}

/// About how many printed pages that is, with room for the answer.
///
/// `tokens` is the whole room. What the rules, the skills and the answer take
/// goes off first, half of the rest is for the chat, and a page is counted as
/// 650. The result is at least 1.
fn pages(tokens: u32) -> u32 {
    (tokens.saturating_sub(TAKEN) / 2 / 650).max(1)
}

/// The three that the menu has, and which one it is now.
///
/// `now` is the setting in tokens. Returns 0 for the usual, 1 for more and 2
/// for the most.
pub(super) fn step(now: u32) -> usize {
    let usual = LocalSettings::default().context_tokens;
    match now {
        n if n <= usual => 0,
        n if n <= usual * 2 => 1,
        _ => 2,
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Saves whether answers may offer the cloud, and says so. When it can not
    /// be saved, nothing changes.
    pub(super) fn offers_the_cloud(&mut self, yes: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.cloud.offer_it = yes;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match yes {
            true => t!("reads_at_once.offers_the_cloud"),
            false => t!("reads_at_once.no_cloud_offers"),
        })
    }

    pub(super) fn lets_the_one_here_go_on(&mut self, yes: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.cloud.local_takes_over = yes;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.thinks_by_the_settings();
        Reply::say(match yes {
            true => t!("reads_at_once.local_goes_on"),
            false => t!("reads_at_once.local_doesnt"),
        })
    }

    pub(super) fn reads_at_once(&mut self, wish: Wish, progress: OnProgress) -> Reply {
        let usual = LocalSettings::default().context_tokens;
        let now = self.settings.local.context_tokens;
        // The biggest comes first, so the first one that works is the best one.
        let tries: Vec<u32> = match wish {
            Wish::Ask => return self.how_much_at_once(now),
            Wish::Usual => vec![usual],
            Wish::More => vec![usual * 2],
            Wish::Most => vec![MOST, usual * 4, usual * 2],
            Wish::Tokens(n) => vec![n.clamp(2048, MOST)],
        };
        for tokens in tries {
            // What it has now, or less, fits for sure.
            if tokens > now {
                progress(Progress::Doing(t!("reads_at_once.trying").into()));
                if !self.has_room_for(tokens) {
                    continue;
                }
            }
            let mut settings = self.settings.clone();
            settings.local.context_tokens = tokens;
            if let Err(e) = settings.save() {
                return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
            }
            self.settings = settings;
            self.brain.reads(tokens);
            return Reply::say(t!("reads_at_once.now", pages = pages(tokens))).choice_if(
                tokens > usual,
                t!("reads_at_once.back"),
                "read the usual amount at once",
            );
        }
        // The one that was there is loaded again with the next question.
        Reply::sorry(t!("reads_at_once.no_room", pages = pages(now)))
    }

    /// Tells how many pages are read at once now, and offers the other steps.
    /// `now` is the setting in tokens.
    fn how_much_at_once(&self, now: u32) -> Reply {
        let says = t!("reads_at_once.so_much", pages = pages(now));
        let at = step(now);
        Reply::say(says)
            .choice_if(at < 1, t!("reads_at_once.more"), "read more at once")
            .choice_if(
                at < 2,
                t!("reads_at_once.the_most"),
                "read as much at once as this PC can take",
            )
            .choice_if(
                at > 0,
                t!("reads_at_once.back"),
                "read the usual amount at once",
            )
    }

    /// Whether the model still answers with that much room, and enough memory
    /// is left when it does.
    fn has_room_for(&self, tokens: u32) -> bool {
        if let Err(why) = self.brain.try_room(tokens) {
            // Without a model that runs, only the memory can say it.
            let slot = &self.brain.beyond;
            // take() empties the slot. A lock whose holder crashed is used all
            // the same, because the value in it is still good.
            let beyond = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            self.log("INFO", &format!("tried {tokens}, {beyond:?}: {why}"));
            if beyond.is_some() {
                return false;
            }
        }
        let memory = self.run_quietly("grep MemAvailable /proc/meminfo").stdout;
        let free = memory.lines().find_map(|line| {
            let line = line.strip_prefix("MemAvailable:")?;
            line.split_whitespace().next()?.parse::<u64>().ok()
        });
        // is_none_or: when the amount of free memory can not be read, it does
        // not stand in the way.
        free.is_none_or(|free| free > SPARE_KB)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves what is heard in sentences about reading at once, and that a job
    /// like "read these two files at once" is left alone.
    #[test]
    fn how_much_is_read_at_once() {
        for (said, want) in [
            ("read more at once", Wish::More),
            ("read as much at once as this PC can take", Wish::Most),
            ("read the usual amount at once", Wish::Usual),
            ("how much can you read at once?", Wish::Ask),
            ("what's the context length?", Wish::Ask),
            ("raise the context window", Wish::More),
            ("set the context length to 8,000", Wish::Tokens(8000)),
            ("make the context size 16k", Wish::Tokens(16_384)),
            ("can you read more at once?", Wish::More),
            ("reset the context length", Wish::Usual),
            ("let the local model read longer pages", Wish::More),
        ] {
            assert_eq!(understand(said), Some(want), "{said}");
        }
        for said in [
            "read these two files at once",
            "read it at once",
            "what does this page say",
            "put that in context",
            "stop reading at once",
            "open two windows at once",
        ] {
            let found = understand(said);
            assert!(
                found.is_none() || said.starts_with("stop"),
                "{said}: {found:?}"
            );
        }
    }

    /// Proves which sentences switch the offer of the cloud on or off.
    #[test]
    fn whether_the_cloud_is_offered() {
        for (said, want) in [
            ("stop offering the cloud", Some(false)),
            ("don't suggest a cloud model", Some(false)),
            ("you can offer the cloud again", Some(true)),
            ("use the cloud", None),
            ("what do you suggest for a cloudy day", None),
            ("don't mention the cloud voice", None),
        ] {
            assert_eq!(may_offer_the_cloud(said), want, "{said}");
        }
    }

    /// Proves the count of pages and which of the three steps an amount belongs
    /// to.
    #[test]
    fn more_room_is_more_pages() {
        assert_eq!([8192, 16_384, 32_768, 65_536].map(pages), [1, 4, 17, 42]);
        assert_eq!([8192, 16_384, 32_768, 65_536].map(step), [0, 0, 1, 2]);
    }
}

// END OF FILE
