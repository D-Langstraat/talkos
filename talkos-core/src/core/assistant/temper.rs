// ============================================================================
// File: talkos-core/src/core/assistant/temper.rs
// Module: How Paco Is (humor and seriousness)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Changes how Paco is by asking: "no jokes", "be serious", "be funnier", "be
// yourself again".
//
//   - It is kept, and it holds for his hello as well.
//   - How it fits in: engine.rs reads the wish and calls `temper`.
//     with_tools.rs and without_an_ai.rs give `for_the_model` to the model, so
//     that its answers sound the same way.
//   - Limit: the sentences it understands are English.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::characters::CharacterSettings;
use crate::t;

/// The highest humor. Zero is the lowest.
const MOST: u8 = 5;
/// The humor of someone who never changed it.
const USUAL: u8 = 3;

// ============================================================================
// Understanding What Is Said
// ============================================================================

/// What someone wants him to be like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Jokes are welcome, or none at all.
    Jokes(bool),
    /// Serious from now on, or not any more.
    Serious(bool),
    Funnier,
    LessFunny,
    /// A number from 0 to MOST, when someone said one.
    Humor(u8),
    /// As he was in the beginning.
    Himself,
    /// "What are your personality settings?"
    HowAreYouSet,
}

/// Reads what someone wants him to be like, or returns None when the sentence
/// is about something else.
///
/// The words "joke" and "serious" are also said of other things, so most of
/// this keeps "tell me a joke" and "a serious problem" out.
pub fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let asks = low.ends_with('?');
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 9 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let phrase = |p: &str| words.join(" ").contains(p);
    let of_him = has(&["paco", "paco's", "your", "you", "character", "personality"]);
    if has(&["character", "personality"])
        && of_him
        && has(&["settings", "setting", "set", "change", "switches"])
        || [
            "how are you set",
            "how funny are you",
            "are you in serious mode",
        ]
        .iter()
        .any(|p| phrase(p))
    {
        return Some(Wish::HowAreYouSet);
    }
    if [
        "be yourself again",
        "be yourself",
        "be your old self",
        "be normal again",
        "act normal again",
        "reset your personality",
        "reset your character",
        "go back to the usual paco",
        "back to normal paco",
    ]
    .iter()
    .any(|p| phrase(p))
    {
        return Some(Wish::Himself);
    }
    // A joke that is asked for, or talked about, changes nothing.
    let about_one = has(&[
        "tell", "know", "another", "hear", "write", "got", "explain", "what", "who", "why", "that",
        "my", "was",
    ]);
    if asks && !has(&["can", "could", "would"]) || about_one && !has(&["stop", "enough"]) {
        return None;
    }
    let no = has(&[
        "no", "stop", "don't", "dont", "without", "quit", "cut", "never", "off", "enough", "drop",
        "not", "skip",
    ]);
    let less = has(&["less", "fewer", "down"]);
    let more = has(&["more", "up", "funnier"]);
    let back = has(&["again", "on", "back", "fine", "okay", "ok"]) && !no;
    const JOKES: &[&str] = &["joke", "jokes", "joking", "kidding", "puns", "clowning"];
    const FUN: &[&str] = &[
        "funny",
        "funnier",
        "humor",
        "humour",
        "playful",
        "silly",
        "goofy",
        "sarcastic",
    ];
    const SERIOUS: &[&str] = &["serious", "professional", "formal", "businesslike"];
    if has(SERIOUS) {
        let about_him = has(&[
            "be", "mode", "act", "stay", "get", "more", "less", "so", "stop", "tone", "sound",
            "talk",
        ]);
        let another = has(&["i'm", "i", "problem", "error", "issue", "is", "it's"]);
        return (about_him && !another).then_some(Wish::Serious(!(no || less)));
    }
    if has(JOKES) || has(FUN) {
        if let Some(n) = words
            .iter()
            .find_map(|w| w.parse::<u8>().ok())
            .filter(|n| *n <= 10)
        {
            // People count to 10 as well, so "8 out of 10" is 4 of 5.
            let of_ten = n > MOST || phrase("out of 10") || phrase("of 10");
            return has(&["humor", "humour"]).then_some(Wish::Humor(if of_ten {
                n / 2
            } else {
                n
            }));
        }
        if more && !no {
            return Some(Wish::Funnier);
        }
        if less {
            return Some(Wish::LessFunny);
        }
        if no {
            return Some(Wish::Jokes(false));
        }
        let asks_for_it = has(&["be", "can", "start", "turn", "make", "allow"]) || back;
        return (asks_for_it && has(JOKES) || back || has(&["be"])).then_some(Wish::Jokes(true));
    }
    None
}

// ============================================================================
// Public API
// ============================================================================

/// Returns what the model is told about it, one sentence on each line. Empty
/// when everything is as usual.
///
/// These are whole sentences, because small models make nothing of numbers.
pub fn for_the_model(settings: &CharacterSettings) -> String {
    let mut lines = Vec::new();
    if settings.serious_mode {
        lines.push("They asked you to be serious: be matter-of-fact and polite, without slang or playful remarks.");
    }
    if settings.no_jokes {
        lines.push("They asked for no jokes: make none, and no wordplay.");
    } else if !settings.serious_mode {
        match settings.humor_override {
            Some(0 | 1) => lines.push("They want little humor: joke only when they do."),
            Some(4..) => lines.push("They like you funny: be playful, and joke wherever it fits."),
            _ => {}
        }
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// Returns true if his usual playful lines are too much with these settings.
pub fn is_plain(settings: &CharacterSettings) -> bool {
    settings.no_jokes || settings.serious_mode || settings.humor_override.is_some_and(|h| h <= 1)
}

/// Returns the settings in one sentence for the user.
fn in_words(settings: &CharacterSettings) -> String {
    let jokes = match (settings.no_jokes, settings.humor_override.unwrap_or(USUAL)) {
        (true, _) | (_, 0) => "no jokes".to_string(),
        (_, USUAL) => "the usual humor".to_string(),
        (_, n) => format!("humor {n} of {MOST}"),
    };
    let tone = if settings.serious_mode {
        "serious"
    } else {
        "my usual self"
    };
    t!("temper.im_set_to_with", tone = tone, jokes = jokes)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Changes the settings as `wish` says, saves them, and returns the reply.
    ///
    /// `short` says whether they asked for short answers (true) or fuller ones
    /// (false), if they did. It is only used for telling how he is set.
    pub(super) fn temper(&mut self, wish: Wish, short: Option<bool>) -> Reply {
        let memory = &self.parts.memory;
        let mut now = memory.load_character_settings().unwrap_or_default();
        let humor = now.humor_override.unwrap_or(USUAL);
        let says = match wish {
            Wish::HowAreYouSet => {
                let answers = match short {
                    Some(true) => t!("temper.you_asked_for_short_answers"),
                    Some(false) => t!("temper.you_asked_for_fuller_answers"),
                    None => "",
                };
                let mut reply = Reply::say(format!("{}{answers}", in_words(&now)));
                // Each button with whether it makes sense now: nobody needs "no
                // jokes" when there are none.
                for (label, say, fits) in [
                    (t!("temper.no_jokes"), "no jokes", !now.no_jokes),
                    (
                        t!("temper.jokes_are_fine"),
                        "you can joke again",
                        now.no_jokes,
                    ),
                    (t!("temper.be_serious"), "be serious", !now.serious_mode),
                    (
                        t!("temper.be_funnier"),
                        "be funnier",
                        humor < MOST && !now.no_jokes,
                    ),
                    (
                        t!("temper.be_yourself_again"),
                        "be yourself again",
                        is_plain(&now),
                    ),
                ] {
                    if fits {
                        reply = reply.choice(label, say);
                    }
                }
                return reply.for_anyone();
            }
            Wish::Jokes(on) => {
                now.no_jokes = !on;
                if on {
                    now.serious_mode = false;
                }
                if on {
                    t!("temper.good_i_had_a_few_saved")
                } else {
                    t!("temper.okay_no_jokes")
                }
            }
            Wish::Serious(on) => {
                now.serious_mode = on;
                if on {
                    t!("temper.okay_just_the_facts")
                } else {
                    t!("temper.okay_easy_again")
                }
            }
            Wish::Funnier => {
                now.humor_override = Some((humor + 1).min(MOST));
                // A pair can be set in one go. More fun makes no sense while
                // jokes are off or he is serious.
                (now.no_jokes, now.serious_mode) = (false, false);
                t!("temper.okay_more_fun_it_is")
            }
            Wish::LessFunny => {
                now.humor_override = Some(humor.saturating_sub(1));
                t!("temper.okay_a_bit_less_of_that")
            }
            Wish::Humor(n) => {
                now.humor_override = Some(n.min(MOST));
                now.no_jokes = n == 0;
                t!("temper.okay")
            }
            Wish::Himself => {
                now = CharacterSettings {
                    active_character: now.active_character,
                    ..CharacterSettings::default()
                };
                t!("temper.okay_im_back_to_my_usual")
            }
        };
        let after = in_words(&now);
        match self.parts.memory.save_character_settings(&now) {
            Ok(()) => {
                let numbered = matches!(wish, Wish::Funnier | Wish::LessFunny | Wish::Humor(_));
                let reply = Reply::say(if numbered {
                    format!("{says} {after}")
                } else {
                    says.to_string()
                });
                match wish {
                    Wish::Himself | Wish::Jokes(true) | Wish::Serious(false) => reply,
                    _ => reply.choice(t!("temper.be_yourself_again"), "be yourself again"),
                }
                .for_anyone()
            }
            Err(e) => Reply::sorry(t!("temper.i_couldnt_keep_that", e = e)),
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Each way to say it gives the right wish. Asking for a joke, or calling
    /// something else serious or funny, gives none.
    #[test]
    fn what_he_should_be_like_is_understood() {
        for (said, wish) in [
            ("no jokes", Wish::Jokes(false)),
            ("please stop joking", Wish::Jokes(false)),
            ("can you quit it with the puns", Wish::Jokes(false)),
            ("you can joke again", Wish::Jokes(true)),
            ("turn jokes on", Wish::Jokes(true)),
            ("be serious", Wish::Serious(true)),
            ("serious mode", Wish::Serious(true)),
            ("be more professional please", Wish::Serious(true)),
            ("stop being so serious", Wish::Serious(false)),
            ("serious mode off", Wish::Serious(false)),
            ("be a little funnier", Wish::Funnier),
            ("more humor", Wish::Funnier),
            ("be less silly", Wish::LessFunny),
            ("set your humor to 2", Wish::Humor(2)),
            ("humor 8 out of 10", Wish::Humor(4)),
            ("be yourself again", Wish::Himself),
            ("what are your personality settings", Wish::HowAreYouSet),
        ] {
            assert_eq!(understand(said), Some(wish), "{said}");
        }
        for said in [
            "tell me a joke",
            "do you know a good joke?",
            "is that a joke?",
            "this is a serious problem",
            "i'm serious",
            "that was funny",
            "is this error serious?",
            "find my jokes file",
            "stop",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }
}

// END OF FILE
