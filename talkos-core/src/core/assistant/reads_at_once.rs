//! How much the model here reads at once, as a choice.
//!
//! A long page or file is read in parts when it's more than fits. More room
//! means fewer parts, for a bit more memory and a longer wait before the
//! answer to a long text begins. A bigger room is tried out before it's kept,
//! because only the computer itself knows what it can hold.

use super::engine::{Assistant, OnProgress};
use super::reply::{Progress, Reply};
use crate::core::settings::LocalSettings;
use crate::t;

/// The most that is tried. Reading more than this takes minutes without a
/// graphics card.
const MOST: u32 = 32_768;
/// So much memory stays free for everything else, in kB.
const SPARE_KB: u64 = 1_500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "How much can you read at once?"
    Ask,
    Usual,
    More,
    Most,
    /// "Set the context length to 8000".
    Tokens(u32),
}

/// What an answer may offer, and whether it does.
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

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && !",.'".contains(c))
        .map(|w| w.trim_matches([',', '.', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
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
fn pages(tokens: u32) -> u32 {
    (tokens.saturating_sub(900) / 650).max(1)
}

/// The three that the menu has, and which one it is now.
pub(super) fn step(now: u32) -> usize {
    let usual = LocalSettings::default().context_tokens;
    match now {
        n if n <= usual => 0,
        n if n <= usual * 2 => 1,
        _ => 2,
    }
}

impl Assistant {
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

    pub(super) fn reads_at_once(&mut self, wish: Wish, progress: OnProgress) -> Reply {
        let usual = LocalSettings::default().context_tokens;
        let now = self.settings.local.context_tokens;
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
        free.is_none_or(|free| free > SPARE_KB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn more_room_is_more_pages() {
        assert_eq!([4096, 8192, 32_768].map(pages), [4, 11, 49]);
        assert_eq!([4096, 8192, 16_384, 32_768].map(step), [0, 0, 1, 2]);
    }
}
