// ============================================================================
// File: talkos-core/src/core/assistant/window.rs
// Module: Assistant, what he got to read
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Everything that a model can read at once is called its context window. This
// makes it something that a person can open and look at, for each answer.
//
//   - brain.rs notes what really went out, and hands it to `as_a_round` here. It
//     cuts the text into sections: guardrails, character, rules, skills, notes,
//     chat, extras, the line itself, and what the skills gave back. One behind
//     the other the sections are the whole text, with nothing left out.
//   - After each answer `keep_what_he_read` puts all rounds of the line into the
//     table of what_he_read.rs, and the answer gets the number of that row. The
//     button under the answer asks for it by that number.
//   - Secrets are blanked first, as in everything that is written down.
//   - A private chat leaves nothing here, so its answers have no such button.
//   - How much is kept is a setting, and somebody can say it: "keep up to 5 GB
//     of what you read".
// ============================================================================

use super::brain::Source;
use super::engine::Assistant;
use super::menu::{Kind as RowKind, Row};
use super::old_talk::FROM_OLDER_CHATS;
use super::reply::Reply;
use crate::core::ai_router::sent::{Is, Sent};
use crate::core::ai_router::LlmChatMessage;
use crate::core::characters::prompt_guardrails::PROMPT_GUARDRAILS;
use crate::core::exec::journal::redact;
use crate::core::stores;
use crate::core::what_he_read::{Kind, Round, Section, WhatHeRead};
use crate::t;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The steps of the slider, in GB. Any other number by asking.
const AMOUNTS: &[u32] = &[1, 2, 5, 10, 20, 50, 100];
/// Nobody has use for more, and a slip of the finger is caught.
const MOST_GB: u32 = 1_000;

/// What somebody can want about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    /// Keep at most so many GB.
    Keep(u32),
    /// Say how much is kept, and how much it may be.
    Tell,
    /// Delete all of it.
    Forget,
}

// ============================================================================
// Public API: For the Window
// ============================================================================

/// Returns what was read for the answer with this number, round by round, and
/// with the empty place for older chats in it. It is empty when the row is gone.
///
/// It needs no assistant, so it also works while he is busy with an answer.
pub fn of_an_answer(id: i64) -> Vec<Round> {
    let list = WhatHeRead::at(&stores::at("memory.db"));
    let mut rounds = list.one(id).unwrap_or_default();
    for round in &mut rounds {
        with_the_empty_place(round);
    }
    rounds
}

/// How much the place for older chats may hold once something fills it.
pub fn room_for_older_chats() -> usize {
    FROM_OLDER_CHATS
}

/// Returns the name of a section for a person.
pub fn name_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Guardrails => t!("what_he_read.guardrails"),
        Kind::Character => t!("what_he_read.character"),
        Kind::Rules => t!("what_he_read.rules"),
        Kind::Tools => t!("what_he_read.tools"),
        Kind::Notes => t!("what_he_read.notes"),
        Kind::Chat => t!("what_he_read.chat"),
        Kind::OlderChats => t!("what_he_read.older_chats"),
        Kind::Extras => t!("what_he_read.extras"),
        Kind::Line => t!("what_he_read.line"),
        Kind::Results => t!("what_he_read.results"),
    }
}

/// Returns the line above a round: which one it is, who read it, and how full
/// his window was.
pub fn title_of(round: &Round, nth: usize, of: usize) -> String {
    let size = match round.room {
        Some(room) => t!(
            "what_he_read.size_of",
            tokens = with_commas(round.tokens()),
            room = with_commas(room as usize)
        ),
        None => t!("what_he_read.size", tokens = with_commas(round.tokens())),
    };
    t!(
        "what_he_read.round",
        nth = nth,
        of = of,
        who = round.who,
        size = size
    )
}

/// Writes what was read for an answer into a new text file in `folder`, and
/// returns where it is. Nothing that is there already is written over.
pub fn save(id: i64, folder: &Path) -> Result<PathBuf, String> {
    let rounds = of_an_answer(id);
    if rounds.is_empty() {
        return Err(t!("what_he_read.gone").to_string());
    }
    let now = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
    let name = t!("what_he_read.file", when = now);
    let names = (1..1000).map(|n| match n {
        1 => format!("{name}.txt"),
        n => format!("{name} ({n}).txt"),
    });
    for name in names {
        let path = folder.join(name);
        // Making it and looking whether it is there are one step, or somebody
        // else could put a file there in between.
        let mut new = std::fs::OpenOptions::new();
        match new.write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let wrote = file.write_all(as_a_file(&rounds).as_bytes());
                return wrote.map(|()| path).map_err(|e| e.to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(t!("what_he_read.gone").to_string())
}

// ============================================================================
// Internal Helpers: Cutting It Into Sections
// ============================================================================

/// Puts the empty place for older chats where it stands: before the extras.
fn with_the_empty_place(round: &mut Round) {
    let has_one = |one: &Section| one.kind == Kind::OlderChats;
    if round.sections.iter().any(has_one) {
        return;
    }
    let later = [Kind::Extras, Kind::Line, Kind::Results];
    let at = round
        .sections
        .iter()
        .position(|one| later.contains(&one.kind));
    let empty = Section {
        kind: Kind::OlderChats,
        text: String::new(),
        tokens: 0,
    };
    let at = at.unwrap_or(round.sections.len());
    round.sections.insert(at, empty);
}

/// What stands between the extras of a line and the line itself.
fn between_extras_and_line() -> String {
    let all = t!("tools.now_they_say", extra = "\u{1}", text = "\u{2}");
    let after = all.split('\u{1}').nth(1).unwrap_or_default();
    after.trim_end_matches('\u{2}').to_string()
}

/// How a message with the early part of a chat begins.
fn notes_begin() -> String {
    t!("reserved.older", text = "")
}

/// Which message is the line that is answered: the last one with extras in
/// front, or else the last one of theirs.
fn the_line(messages: &[LlmChatMessage]) -> Option<usize> {
    let mark = between_extras_and_line();
    let theirs = |m: &LlmChatMessage| m.role == "user";
    messages
        .iter()
        .rposition(|m| theirs(m) && m.content.contains(&mark))
        .or_else(|| messages.iter().rposition(theirs))
}

/// Cuts the rules at the top: the guardrails, his character, and the rest.
fn rules_in_sections(text: &str) -> Vec<(Kind, String)> {
    let Some(at) = text.find(PROMPT_GUARDRAILS) else {
        return vec![(Kind::Rules, text.to_string())];
    };
    let (guardrails, rest) = text.split_at(at + PROMPT_GUARDRAILS.len());
    let character = t!("paco.character").trim();
    let mut all = vec![(Kind::Guardrails, guardrails.to_string())];
    let rest = match rest.trim_start().starts_with(character) {
        true => {
            let gap = rest.len() - rest.trim_start().len();
            let (his, rest) = rest.split_at(gap + character.len());
            all.push((Kind::Character, his.to_string()));
            rest
        }
        false => rest,
    };
    all.push((Kind::Rules, rest.to_string()));
    all
}

/// Turns what was sent into a round with its sections. `messages` are the ones
/// of the question, and `room` is how much the model can read at once.
pub(super) fn as_a_round(
    sent: Sent,
    messages: &[LlmChatMessage],
    who: &Source,
    room: Option<u32>,
) -> Round {
    let line = the_line(messages);
    let (notes, between) = (notes_begin(), between_extras_and_line());
    let mut sections: Vec<Section> = Vec::new();
    let mut add = |kind: Kind, text: &str| {
        if text.is_empty() {
            return;
        }
        match sections.last_mut().filter(|last| last.kind == kind) {
            Some(last) => last.text.push_str(text),
            None => sections.push(Section {
                kind,
                text: text.to_string(),
                tokens: 0,
            }),
        }
    };
    let mut last = Kind::Rules;
    for part in &sent.parts {
        match part.is {
            Is::Rules => {
                for (kind, text) in rules_in_sections(&part.text) {
                    add(kind, &text);
                }
            }
            Is::Tools => add(Kind::Tools, &part.text),
            Is::Message(at) => match line.map(|line| at.cmp(&line)) {
                Some(std::cmp::Ordering::Equal) => {
                    last = Kind::Line;
                    let cut = part.text.find(&between).map(|at| at + between.len());
                    let (extras, line) = part.text.split_at(cut.unwrap_or(0));
                    add(Kind::Extras, extras);
                    add(Kind::Line, line);
                }
                Some(std::cmp::Ordering::Greater) => {
                    last = Kind::Results;
                    add(Kind::Results, &part.text);
                }
                _ if part.text.contains(&notes) => add(Kind::Notes, &part.text),
                _ => add(Kind::Chat, &part.text),
            },
            // Where the answer begins belongs to what stands before it.
            Is::Opening => add(last, &part.text),
        }
    }
    count(&mut sections, sent.read);
    Round {
        who: who.label(),
        read: sent.read,
        room,
        sections,
    }
}

/// Gives each section its size. Only the model knows it exactly, and it only
/// tells the sum. So each one is guessed, and then the guesses are made to come
/// to that sum.
fn count(sections: &mut [Section], read: Option<u32>) {
    let guesses: Vec<usize> = sections.iter().map(guess).collect();
    let sum: usize = guesses.iter().sum();
    let all = read.map_or(sum, |read| read as usize);
    let (mut so_far, mut given) = (0, 0);
    for (section, guess) in sections.iter_mut().zip(guesses) {
        // Each one ends where its share of the whole ends, so no rest is lost.
        so_far += guess;
        let ends = so_far * all / sum.max(1);
        section.tokens = ends - given;
        given = ends;
    }
}

/// About how many pieces of words a section has for a model.
///
/// Measured with the model that comes with TalkOS: how many letters go into one
/// piece, in hundredths. The tools are full of signs, so they take more.
fn guess(section: &Section) -> usize {
    let letters_in_a_hundred = match section.kind {
        Kind::Guardrails => 394,
        Kind::Character => 409,
        Kind::Rules => 418,
        Kind::Tools => 363,
        _ => 375,
    };
    (section.text.chars().count() * 100).div_ceil(letters_in_a_hundred)
}

/// Returns every chat of which a piece stands in these rounds.
fn older_chats_in(rounds: &[Round]) -> Vec<i64> {
    let mark = t!("old_talk.chat", id = "\u{1}");
    let (before, after) = mark.split_once('\u{1}').unwrap_or((&mark, ""));
    let mut all: Vec<i64> = Vec::new();
    for section in rounds.iter().flat_map(|round| &round.sections) {
        for piece in section.text.split(before).skip(1) {
            let id = piece.split(after).next().unwrap_or_default();
            all.extend(id.parse::<i64>().ok());
        }
    }
    all.sort_unstable();
    all.dedup();
    all
}

/// "12,533", the way long numbers are easy to read.
pub fn with_commas(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The text for a file: each round with its sections, each under its name.
fn as_a_file(rounds: &[Round]) -> String {
    let mut all = [t!("what_he_read.about_the_file"), "\n"].concat();
    for (at, round) in rounds.iter().enumerate() {
        let title = title_of(round, at + 1, rounds.len());
        all.push_str(&format!("\n{}\n{title}\n{0}\n", "=".repeat(78)));
        for section in &round.sections {
            let name = name_of(section.kind);
            let size = size_of(section);
            all.push_str(&format!("\n----- {name}, {size} -----\n{}\n", section.text));
        }
    }
    all
}

/// "about 301 tokens", or that the place is empty and how much fits in there.
pub fn size_of(section: &Section) -> String {
    match section.kind {
        Kind::OlderChats if section.text.is_empty() => {
            t!("what_he_read.empty", room = with_commas(FROM_OLDER_CHATS))
        }
        _ => t!("what_he_read.about", tokens = with_commas(section.tokens)),
    }
}

// ============================================================================
// Internal Helpers: What Somebody Says About It
// ============================================================================

/// Returns the sentence that asks for exactly this much.
fn keep_in_words(gb: u32) -> String {
    format!("keep up to {gb} GB of what you read")
}

/// Reads the sentences of the menu, and the same as somebody types them.
pub fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let low = low.strip_prefix("please ").unwrap_or(&low);
    let of_it = [
        " of what you read",
        " of what paco reads",
        " of your windows",
    ];
    let amount = ["keep up to ", "keep at most ", "keep "]
        .iter()
        .find_map(|start| low.strip_prefix(start))
        .and_then(|rest| of_it.iter().find_map(|end| rest.strip_suffix(end)));
    if let Some(amount) = amount {
        let number = amount.strip_suffix("gb").unwrap_or(amount).trim();
        let gb: u32 = number.parse().ok()?;
        return (1..=MOST_GB).contains(&gb).then_some(Wish::Keep(gb));
    }
    match low {
        "how much of what you read do you keep" => Some(Wish::Tell),
        "delete what you read" | "forget what you read" => Some(Wish::Forget),
        _ => None,
    }
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// The list of what was read, in the same file as the chats.
    pub(super) fn what_he_read(&self) -> WhatHeRead {
        WhatHeRead::at(self.parts.memory.path())
    }

    /// Keeps what the model read for the answer that is about to be shown, and
    /// gives the answer the number of it. Without a model there is nothing, and
    /// a private chat leaves nothing.
    pub(super) fn keep_what_he_read(&mut self, reply: &mut Reply) {
        let mut rounds = self.brain.take_rounds();
        if rounds.is_empty() || self.is_private() || self.by_menu {
            return;
        }
        for section in rounds.iter_mut().flat_map(|round| &mut round.sections) {
            let ours = [Kind::Guardrails, Kind::Character, Kind::Rules, Kind::Tools];
            if !ours.contains(&section.kind) {
                section.text = redact(&section.text);
            }
        }
        let others = older_chats_in(&rounds);
        let most = u64::from(self.settings.chats.what_he_read_gb) * (1 << 30);
        let list = self.what_he_read();
        match list.keep(self.conversation, &others, &rounds, most) {
            Ok(id) => reply.read = Some(id),
            Err(e) => self.log("WARN", &format!("what he read isn't kept: {e}")),
        }
    }

    /// Does what they want with it.
    pub(super) fn about_what_he_read(&mut self, wish: Wish) -> Reply {
        let list = self.what_he_read();
        let now = self.settings.chats.what_he_read_gb;
        match wish {
            Wish::Keep(gb) => {
                let mut settings = self.settings.clone();
                settings.chats.what_he_read_gb = gb;
                if let Err(e) = settings.save() {
                    return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
                }
                self.settings = settings;
                Reply::say(t!("what_he_read.keeps_now", gb = gb)).for_anyone()
            }
            Wish::Tell => {
                let (count, bytes) = list.size();
                let mb = bytes.div_ceil(1 << 20);
                let says = t!("what_he_read.there_is", count = count, mb = mb, gb = now);
                Reply::say(says).for_anyone()
            }
            Wish::Forget => match list.forget_all() {
                Ok(_) => Reply::say(t!("what_he_read.forgotten")).for_anyone(),
                Err(e) => Reply::sorry(e),
            },
        }
    }

    /// The line of the menu with the slider.
    pub(super) fn row_for_what_he_read(&self) -> Row {
        let now = self.settings.chats.what_he_read_gb;
        let mut amounts = AMOUNTS.to_vec();
        // One that was asked for by its number has its own place in between.
        if !amounts.contains(&now) {
            amounts.push(now);
            amounts.sort_unstable();
        }
        let labels: Vec<(String, String)> = amounts
            .iter()
            .map(|gb| (t!("running.gb", gb = gb), keep_in_words(*gb)))
            .collect();
        let choices: Vec<(&str, &str)> = labels
            .iter()
            .map(|(label, say)| (label.as_str(), say.as_str()))
            .collect();
        let at = amounts.iter().position(|gb| *gb == now);
        super::menu::row(t!("what_he_read.row"), RowKind::Slide, &choices, at)
            .more(t!("what_he_read.more"))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ai_router::sent::Part;

    /// Returns what would be sent for these messages, each piece as it is.
    fn sent(messages: &[LlmChatMessage], read: Option<u32>) -> Sent {
        let parts = messages.iter().enumerate().map(|(at, message)| {
            let is = if at == 0 { Is::Rules } else { Is::Message(at) };
            Part::new(is, format!("<{}>{}", message.role, message.content))
        });
        let tools = Part::new(Is::Tools, "tools!");
        let mut parts: Vec<Part> = parts.collect();
        parts.insert(1, tools);
        parts.push(Part::new(Is::Opening, "begin"));
        Sent { parts, read }
    }

    /// A question late in a long chat, with everything that can stand in it.
    fn long_chat() -> Vec<LlmChatMessage> {
        let message = |role: &str, text: String| LlmChatMessage::new(role, text);
        let rules = [
            PROMPT_GUARDRAILS,
            t!("paco.character").trim(),
            "Mind the cat.",
        ]
        .join("\n\n");
        let line = |extra: &str, text: &str| t!("tools.now_they_say", extra = extra, text = text);
        vec![
            message("system", rules),
            message("system", t!("reserved.older", text = "They greeted.")),
            message("user", line("It was noon.\n", "hi")),
            message("assistant", "Hello.".into()),
            message("user", line("It is one.\n", "and now?\n\nplease")),
            message("assistant", "call".into()),
            message(
                "tool",
                "It rains. [May 2, 2026, 3 days ago, chat 12]".into(),
            ),
        ]
    }

    /// Every letter is in exactly one section, each section is what it says,
    /// and the sizes come to what the model counted.
    #[test]
    fn the_sections_are_the_whole_text() {
        let messages = long_chat();
        let sent = sent(&messages, Some(1000));
        let whole: String = sent.parts.iter().map(|part| part.text.as_str()).collect();
        let round = as_a_round(sent, &messages, &Source::Local("m".into()), Some(4096));
        assert_eq!(round.text(), whole);
        let kinds: Vec<Kind> = round.sections.iter().map(|one| one.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Guardrails,
                Kind::Character,
                Kind::Rules,
                Kind::Tools,
                Kind::Notes,
                Kind::Chat,
                Kind::Extras,
                Kind::Line,
                Kind::Results,
            ]
        );
        let text = |kind| {
            let found = round.sections.iter().find(|one| one.kind == kind);
            found.map(|one| one.text.as_str()).unwrap_or_default()
        };
        assert!(text(Kind::Guardrails).ends_with(PROMPT_GUARDRAILS));
        assert!(text(Kind::Rules).contains("Mind the cat."));
        assert!(text(Kind::Extras).contains("It is one."));
        assert_eq!(text(Kind::Line), "and now?\n\nplease");
        assert!(text(Kind::Results).ends_with("begin"));
        let sum: usize = round.sections.iter().map(|one| one.tokens).sum();
        assert_eq!((sum, round.tokens()), (1000, 1000));
        assert_eq!(older_chats_in(&[round]), [12]);
    }

    /// A question without rules, chat or extras is cut right as well.
    #[test]
    fn a_short_question_has_its_line() {
        let messages = [
            LlmChatMessage::new("system", "Sum it up."),
            LlmChatMessage::new("user", "a long text"),
        ];
        let round = as_a_round(
            sent(&messages, None),
            &messages,
            &Source::Cloud("c".into()),
            None,
        );
        let kinds: Vec<Kind> = round.sections.iter().map(|one| one.kind).collect();
        assert_eq!(kinds, [Kind::Rules, Kind::Tools, Kind::Line]);
        assert!(round.tokens() > 0);
    }

    /// The place for older chats is shown empty, before the extras, and only
    /// once.
    #[test]
    fn the_empty_place_is_there() {
        let messages = long_chat();
        let source = Source::Local("m".into());
        let mut round = as_a_round(sent(&messages, None), &messages, &source, None);
        let whole = round.text();
        with_the_empty_place(&mut round);
        with_the_empty_place(&mut round);
        let at = round
            .sections
            .iter()
            .position(|one| one.kind == Kind::OlderChats);
        assert_eq!(round.sections[at.unwrap() + 1].kind, Kind::Extras);
        assert_eq!(round.sections.len(), 10);
        assert_eq!(round.text(), whole);
        let file = as_a_file(&[round]);
        assert!(file.contains("Mind the cat.") && file.contains("It rains."));
    }

    /// What the slider says is understood, and so are other numbers.
    #[test]
    fn the_amount_can_be_said() {
        for gb in AMOUNTS {
            assert_eq!(understand(&keep_in_words(*gb)), Some(Wish::Keep(*gb)));
        }
        assert_eq!(
            understand("Keep at most 7GB of what Paco reads."),
            Some(Wish::Keep(7))
        );
        for other in [
            "keep 0 gb of what you read",
            "keep what you read",
            "keep 5 gb",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    /// Long numbers get their commas.
    #[test]
    fn numbers_are_easy_to_read() {
        for (number, says) in [
            (7, "7"),
            (999, "999"),
            (12533, "12,533"),
            (1234567, "1,234,567"),
        ] {
            assert_eq!(with_commas(number), says);
        }
    }
}

// END OF FILE
