// ============================================================================
// File: talkos-core/src/core/assistant/voice.rs
// Module: Voice (Paco's own lines)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What Paco says at the moments that keep coming back.
//
//   - These lines are written, not generated, so Paco is himself with no
//     model running. They say what happened and nothing about how to show it:
//     a window, a terminal and a speaker each present them their own way.
//   - House rules: warm, dry, brief. When something is broken, risky or
//     upsetting, only the plain line is used and the humor waits.
//   - The words themselves are in the language files, so each function only
//     picks one of them.
// ============================================================================

use crate::core::exec::consent::Asking;
use crate::core::settings::Showing;
use crate::t;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Returns the next line in turn, so that the same moment doesn't always sound
/// alike. `lines` must not be empty.
fn next(lines: &[&'static str]) -> &'static str {
    // One counter for all moments. An atomic number can be raised by several
    // threads at once without a lock, and `Relaxed` is enough because nothing
    // else depends on its order.
    static TURN: AtomicUsize = AtomicUsize::new(0);
    lines[TURN.fetch_add(1, Ordering::Relaxed) % lines.len()]
}

/// Something was changed the way the user asked.
pub fn done() -> &'static str {
    next(&[
        t!("voice.done"),
        t!("voice.listo"),
        t!("voice.done_clean"),
        t!("voice.thats_handled"),
    ])
}

/// Someone changed their mind, and said so.
pub fn it_happens() -> &'static str {
    next(&[
        t!("voice.no_judgment"),
        t!("voice.happens_to_the_best_of_us"),
        t!("voice.i_wont_tell_anyone"),
        t!("voice.minds_are_for_changing"),
    ])
}

/// A command ran and has something to show.
pub fn here_it_is() -> &'static str {
    next(&[
        t!("voice.here_you_go"),
        t!("voice.this_is_what_it_says"),
        t!("voice.straight_from_the_machine"),
    ])
}

/// A command ran without a word.
pub fn nothing_to_say() -> &'static str {
    next(&[
        t!("voice.it_ran_fine_and_had_nothing"),
        t!("voice.no_news_in_here_thats_good"),
    ])
}

/// A fact was kept.
pub fn will_remember() -> &'static str {
    next(&[
        t!("voice.ill_remember_that"),
        t!("voice.noted_ill_remember"),
        t!("voice.got_it_ill_remember_that"),
    ])
}

/// The user told it something it knew.
pub fn knew_that() -> &'static str {
    next(&[
        t!("voice.i_remember"),
        t!("voice.i_had_that_one"),
        t!("voice.still_true_then_good"),
    ])
}

/// A yes with no question before it.
pub fn yes_to_what() -> &'static str {
    next(&[
        t!("voice.yes_to_what_nothings_waiting_on"),
        t!("voice.i_like_the_spirit_i_just"),
    ])
}

/// The user said no to a proposal.
pub fn left_alone() -> &'static str {
    t!("voice.okay_i_left_it_alone")
}

/// Something was taken out of the memory.
pub fn forgotten() -> &'static str {
    t!("voice.forgotten_here_and_in_our_old")
}

/// A new chat began.
pub fn fresh_start() -> &'static str {
    next(&[
        t!("voice.fresh_start_i_still_know_what"),
        t!("voice.clean_page_i_kept_the_old"),
    ])
}

/// Paco starts talking out loud.
pub fn speaking() -> &'static str {
    t!("voice.good_ill_say_the_short_version")
}

/// Paco stops. Not one word more than needed.
pub fn quiet() -> &'static str {
    t!("voice.quiet")
}

/// The user chose how often Paco asks before he does something.
pub fn asking(how: Asking) -> &'static str {
    match how {
        Asking::More => t!("voice.ill_ask_before_every_change"),
        Asking::Normal => t!("voice.back_to_one_yes_for_each"),
        Asking::Less => t!("voice.ill_ask_less_deleting_for_good"),
    }
}

/// The user chose whether commands are shown.
pub fn showing(how: Showing) -> &'static str {
    match how {
        Showing::Always => t!("voice.ill_show_every_command_i_run"),
        Showing::Asked => t!("voice.ill_keep_commands_to_myself_until"),
        Showing::Never => t!("voice.no_commands_then_only_what_cant"),
    }
}

/// The microphone was allowed (`on` is true) or switched off.
pub fn microphone(on: bool) -> &'static str {
    if on {
        t!("voice.the_microphone_is_allowed_now_talking")
    } else {
        t!("voice.the_microphone_is_off_i_dont")
    }
}

/// The user asks what went wrong and nothing did.
pub fn nothing_failed() -> &'static str {
    next(&[
        t!("voice.nothing_has_failed_that_i_know"),
        t!("voice.from_in_here_it_all_looks"),
    ])
}

/// Turns a greeting written for a terminal into one for a place that has a
/// clock already.
///
/// "09:15, Sam. The day is cooperating." loses its first sentence when that has
/// a number in it or begins with "Midnight". With a `name`, the rest gets a
/// "Hey" with that name in front.
pub fn without_clock(line: &str, name: Option<&str>) -> String {
    let first = line.split_once(". ");
    let opening = |text: &str| text.contains(char::is_numeric) || text.starts_with("Midnight");
    let rest = match first {
        Some((start, rest)) if opening(start) => rest,
        _ => line,
    };
    match name {
        Some(name) => t!("voice.hey", name = name, rest = rest),
        None => rest.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines are short, and none of them calls Paco an assistant.
    #[test]
    fn never_calls_himself_what_he_is_not() {
        for line in [
            done(),
            here_it_is(),
            nothing_to_say(),
            will_remember(),
            knew_that(),
            left_alone(),
            forgotten(),
            fresh_start(),
            nothing_failed(),
        ] {
            assert!(!line.to_lowercase().contains("assist"), "{line}");
            assert!(line.len() < 80, "{line}");
        }
    }

    /// The time goes away, a greeting without one stays whole, and the name
    /// comes in front.
    #[test]
    fn a_window_has_a_clock_of_its_own() {
        let line = "09:15. Nine-fifteen. The day is cooperating. Suspicious, but nice.";
        assert_eq!(
            without_clock(line, None),
            "Nine-fifteen. The day is cooperating. Suspicious, but nice."
        );
        assert!(without_clock(line, Some("Sam")).starts_with("Hey Sam. Nine-fifteen."));
        assert_eq!(
            without_clock("Hello. Paco is online.", None),
            "Hello. Paco is online."
        );
    }
}

// END OF FILE
