// ============================================================================
// File: talkos-core/src/core/assistant/typed_in.rs
// Module: Typed In (text at the terminal's prompt)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Open the terminal with this already typed in": the text stands at the
// prompt of the System Terminal, can be changed there, and nothing runs until
// the person presses Enter.
//
//   - `understand` finds out whether a sentence asks for this, and
//     `type_it_in` does it.
//   - A text that would do harm is only put there after a warning and a yes,
//     even though it does not run by itself.
//   - Only one line fits, because a line break would press Enter.
// ============================================================================

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::exec::plan::Plan;
use crate::core::exec::{safety, whole_screen};
use crate::t;

/// What the person wants to have typed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    /// None for "put it in the terminal": what was shown last.
    ///
    /// Then the command that waits for a yes, or the last code that was shown,
    /// is used.
    pub(super) text: Option<String>,
    /// They heard what it does, and want it there.
    anyway: bool,
}

/// Words for the terminal. One of them has to be in the sentence.
const TERMINALS: &[&str] = &["terminal", "console", "command line", "prompt"];
/// Longer than this is no line that somebody wants to read through.
///
/// In bytes.
const LONGEST: usize = 500;

/// Returns what stands between backquotes or quotes, from the first mark to
/// the last one of the same kind. `None` without marks, or with nothing inside.
fn quoted(text: &str) -> Option<&str> {
    ['`', '"', '\u{201c}'].into_iter().find_map(|open| {
        let close = if open == '\u{201c}' { '\u{201d}' } else { open };
        let from = text.find(open)? + open.len_utf8();
        let inside = &text[from..];
        let last = inside.rfind(close)?;
        (last > 0).then(|| &inside[..last])
    })
}

/// Returns what is to be typed in, or None if the sentence asks for something
/// else.
///
/// It has to name the terminal, start with a word such as "open" or "put", and
/// say that the text is only typed or that the person runs it.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let text = text.trim();
    let low = text.to_lowercase();
    // Places found in `low` are used to cut `text`, so both must have the same
    // length. A few letters change their length in lower case.
    if low.len() != text.len() || text.contains('\n') || low.ends_with('?') {
        return None;
    }
    let inside = quoted(text);
    // What is asked, without what is to be typed.
    let ask = match inside {
        Some(inside) => low.replacen(&inside.to_lowercase(), "", 1),
        None => low.clone(),
    };
    if !TERMINALS.iter().any(|t| ask.contains(t)) {
        return None;
    }
    let anyway = ask.trim_end_matches(['.', '!']).ends_with("anyway");
    const TYPED: &[&str] = &[
        "typed",
        "pre-typed",
        "pretyped",
        "prefilled",
        "pre-filled",
        "filled in",
        "written in",
        "written at",
        "waiting",
        "standing",
        "ready to run",
        "entered but",
        "typed-in",
    ];
    let typed = TYPED.iter().any(|w| ask.contains(w));
    let by_myself = [
        "run it myself",
        "press enter myself",
        "without running",
        "don't run it",
        "dont run it",
        "do not run it",
        "but not run",
    ]
    .iter()
    .any(|w| ask.contains(w));
    let words: Vec<&str> = ask.split_whitespace().collect();
    let puts = words.first().is_some_and(|w| {
        [
            "put", "type", "paste", "write", "open", "start", "launch", "can", "could", "please",
        ]
        .contains(w)
    });
    if !puts || !(typed || by_myself) {
        return None;
    }
    if let Some(inside) = inside {
        return Some(Wish {
            text: Some(inside.to_string()),
            anyway,
        });
    }
    // "... with 1234 already typed in", "type ls -la into the terminal".
    // Returns the text after `from`, up to the nearest of the endings in `to`.
    let between = |from: &str, to: &[&str]| {
        let at = low.find(from)? + from.len();
        let end = to.iter().filter_map(|to| low[at..].find(to)).min()?;
        let part = text[at..at + end].trim().trim_end_matches(',').trim();
        (!part.is_empty()).then(|| part.to_string())
    };
    let ends = [
        " already ",
        " typed",
        " pre-typed",
        " pretyped",
        " prefilled",
        " pre-filled",
        " filled in",
        " written ",
        " waiting",
        " standing",
        " ready",
    ];
    let into = [" into the ", " in the ", " in a ", " into a ", " at the "];
    let said = between(" with ", &ends)
        .or_else(|| between("type ", &into))
        .or_else(|| between("put ", &into))
        .or_else(|| between("paste ", &into))
        .or_else(|| between("write ", &into));
    const THAT: &[&str] = &[
        "it",
        "that",
        "this",
        "that command",
        "this command",
        "the command",
        "that one",
        "this one",
    ];
    let text = said.filter(|said| !THAT.contains(&said.to_lowercase().as_str()));
    Some(Wish { text, anyway })
}

impl Assistant {
    /// Opens the terminal with the wished text at its prompt, and returns what
    /// Paco says about it.
    ///
    /// Asks back when there is no text, or when it is dangerous and the person
    /// did not say "anyway". A text that is too long or has more than one line
    /// is refused.
    pub(super) fn type_it_in(&mut self, session: &mut Session, wish: Wish) -> Reply {
        // Without a text of its own, "it" is the one command that waits for a
        // yes, or else the last code in the chat.
        let shown = || {
            let waiting = match &session.pending {
                Some(Pending::Plan(plan)) if plan.commands.len() == 1 => plan.commands.first(),
                _ => None,
            };
            waiting.cloned().or_else(|| self.last_code())
        };
        let Some(text) = wish.text.or_else(shown) else {
            return Reply::ask_back(t!("typed_in.what"));
        };
        let text = text.trim().to_string();
        // A line break presses Enter by itself, and so may a control sign.
        if text.chars().any(char::is_control) || text.len() > LONGEST || text.is_empty() {
            return Reply::sorry(t!("typed_in.one_line_only"));
        }
        let plan = Plan::new(String::new(), vec![text.clone()]);
        let rating = safety::assess(&text);
        let fallen = self.under_the_floor(session, &plan).map(|f| f.why());
        let warns = fallen.or_else(|| {
            let hard = rating.is_forbidden() || rating.is_destructive();
            hard.then(|| {
                rating
                    .reasons
                    .first()
                    .map_or(String::new(), |r| t!("typed_in.careful", what = r))
            })
        });
        if let Some(warns) = warns.filter(|_| !wish.anyway) {
            // The button says the whole request again with "anyway" at the end,
            // so it goes through `understand` like a typed sentence.
            let say = format!("open the terminal with `{text}` typed in anyway");
            return Reply::ask_back(warns)
                .choice(t!("typed_in.put_it_there"), say)
                .choice(t!("reply.no"), "no");
        }
        session.pending = None;
        let folder = self.cwd(session);
        let line = whole_screen::typed_in_a_terminal(&text, &folder);
        self.launch_with_text(&line)
    }

    /// Returns the first block of code in the last answer, when it is one line.
    /// `None` without an answer, without such a block, or with a longer one.
    fn last_code(&self) -> Option<String> {
        let (text, _) = self.last_answer.as_ref()?;
        let block = text.split("```").nth(1);
        let code = block.and_then(|b| b.split_once('\n')).map(|(_, code)| code);
        let code = code?.trim();
        (!code.is_empty() && !code.contains('\n')).then(|| code.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finds the text to type in, and leaves sentences alone that only mention
    /// a terminal.
    #[test]
    fn what_stands_there_and_what_isnt_asked() {
        for (said, text) in [
            ("open the terminal with 1234 already typed in", Some("1234")),
            (
                "open a terminal with `ls -la | less` typed in",
                Some("ls -la | less"),
            ),
            (
                "Start the terminal with df -h waiting at the prompt",
                Some("df -h"),
            ),
            (
                "type free -h into the terminal but don't run it",
                Some("free -h"),
            ),
            ("put it in the terminal, I'll run it myself", None),
            (
                "put \"sudo apt update\" in the terminal without running it",
                Some("sudo apt update"),
            ),
        ] {
            let wish = understand(said);
            assert_eq!(
                wish.map(|w| w.text),
                Some(text.map(str::to_string)),
                "{said}"
            );
        }
        for said in [
            "open the terminal",
            "what did i type in the terminal",
            "who typed this in my terminal?",
            "the train is waiting at the terminal",
            "put the terminal on the left",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }
}

// END OF FILE
