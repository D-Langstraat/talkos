//! Teaching goes on. "When I say movie night, also dim the screen", "movie
//! night shouldn't mute anything anymore", "and open the curtains first": what
//! words of theirs stand for is added to, changed and shortened in passing.
//!
//! A shortcut holds its steps one below the other. A model writes the whole
//! list anew each time, because only the whole sentence says what stays. Each
//! step is then read like something they typed, so all that he can do can be
//! a step, his own look and habits as well, and each goes through the same
//! door when its turn comes.

use super::brain::{Carries, Question, Task};
use super::engine::{Assistant, OnProgress, Session};
use super::front::Wants;
use super::reply::{Progress, Reply};
use super::shortcuts::{find_trigger, key, words_of};
use crate::core::ai_router::LlmChatMessage;
use crate::core::todos::Todo;
use crate::t;

/// The words that change something, when they stand beside words of theirs.
const CHANGES: &[&str] = &[
    "also",
    "too",
    "well",
    "instead",
    "anymore",
    "more",
    "longer",
    "without",
    "leave",
    "add",
    "remove",
    "drop",
    "skip",
    "except",
    "first",
    "last",
    "before",
    "after",
    "stop",
    "should",
    "shouldn't",
    "shouldnt",
    "must",
    "don't",
    "dont",
    "doesn't",
    "not",
    "plus",
    "only",
    "then",
    "means",
    "take",
    "put",
    "change",
    "swap",
    "replace",
];
/// Enough to go on about the words that were just taught or used.
const GOES_ON: &[&str] = &[
    "also", "too", "well", "instead", "anymore", "longer", "plus",
];
const ASKS: &[&str] = &[
    "what", "whats", "what's", "why", "how", "does", "did", "do", "is", "are", "who", "which",
    "where", "when's",
];

fn words(text: &str) -> Vec<String> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    low.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether these words stand in there, one after the other.
fn stands_in(all: &[String], some: &[String]) -> bool {
    !some.is_empty() && all.windows(some.len()).any(|part| part == some)
}

fn only_asks(text: &str, all: &[String]) -> bool {
    let first = all.first().map_or("", String::as_str);
    ASKS.contains(&first) || text.trim_end().ends_with('?') && !["can", "could"].contains(&first)
}

/// "snack board => open the recipes folder && put on some jazz"
fn read_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim().trim_matches('`');
    let (words, steps) = line.split_once("=>")?;
    let words = words.trim().trim_matches(['"', '\'']).trim();
    let steps = steps.split("&&").map(|step| {
        let step = step.trim().trim_matches('"');
        step.trim_end_matches(['.', ',']).to_string()
    });
    let mut all: Vec<String> = Vec::new();
    for step in steps.filter(|step| !step.is_empty()) {
        if !all.iter().any(|one| one.eq_ignore_ascii_case(&step)) {
            all.push(step);
        }
    }
    (!words.is_empty()).then(|| (words.to_string(), all))
}

/// The steps of a shortcut, to be read: "mute, then open the mail".
pub(super) fn in_words(does: &str) -> String {
    does.split('\n').collect::<Vec<_>>().join(t!("taught.then"))
}

impl Assistant {
    /// The longest words of theirs that stand in a sentence.
    fn taught_words_in(&self, all: &[String]) -> Option<Todo> {
        let mut taught = self.shortcuts();
        taught.sort_by_key(|todo| std::cmp::Reverse(words_of(todo).len()));
        taught
            .into_iter()
            .find(|todo| stands_in(all, &words(words_of(todo))))
    }

    /// Something is taught, or what was taught changes.
    pub(super) fn teaches(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.in_a_shortcut || self.settled || session.pending.is_some() || text.contains('\n') {
            return None;
        }
        let all = words(text);
        if !(2..=60).contains(&all.len()) {
            return None;
        }
        let has = |any: &[&str]| all.iter().any(|word| any.contains(&word.as_str()));
        let known = self.taught_words_in(&all);
        let asks = only_asks(text, &all);
        if let Some(known) = &known {
            // "What does desk do?"
            if asks && all.len() <= words(words_of(known)).len() + 4 && has(&["do", "mean", "does"])
            {
                return Some(self.what_it_does_now(known));
            }
        }
        if asks {
            return None;
        }
        let trigger = find_trigger(text).is_some() || has(&["means"]);
        let last = self.last_taught.clone().filter(|(_, ago)| *ago < 2);
        let goes_on = known.is_none()
            && all.len() <= 16
            && has(GOES_ON)
            && last
                .as_ref()
                .is_some_and(|(words, _)| self.is_taught(words));
        let changes = known.is_some() && has(CHANGES);
        if !trigger && !changes && !goes_on {
            return None;
        }
        // One thing, and in words that are known here: nobody has to read it.
        if known.is_none() && trigger {
            if let Some((words, does)) = self.made_by_the_rules(text) {
                return Some(self.make_a_shortcut(&words, &does));
            }
        }
        progress(Progress::Doing(t!("taught.listening").into()));
        let last = last.map(|(words, _)| words);
        let about = known.as_ref().map(|todo| words_of(todo).to_string());
        let about = about.or_else(|| last.filter(|_| goes_on));
        let line = self.ask_for_the_steps(text, about.as_deref());
        let (words, steps) = match line {
            Some(line) => read_line(&line)?,
            // Nobody is there to read it, and one more step is easy to see.
            None => {
                let known = self.is_taught_as(about.as_deref()?)?;
                (
                    words_of(&known).to_string(),
                    self.by_the_rules(&known, text)?,
                )
            }
        };
        let words = about.unwrap_or(words);
        if words.split_whitespace().count() > 8 {
            return None;
        }
        let old = self.is_taught_as(&words);
        let before: Vec<String> = old.as_ref().map_or(Vec::new(), |old| {
            old.text.split('\n').map(str::to_string).collect()
        });
        let mut does: Vec<String> = Vec::new();
        let mut unclear: Vec<String> = Vec::new();
        for step in steps {
            match before.iter().find(|one| one.eq_ignore_ascii_case(&step)) {
                Some(same) => does.push(same.clone()),
                None => match self.as_orders(&step) {
                    Some(orders) => does.extend(orders),
                    None => unclear.push(step),
                },
            }
        }
        if does.is_empty() && old.is_none() {
            return None;
        }
        if does.is_empty() {
            // Nothing is left of it.
            return Some(match unclear.is_empty() {
                true => self.drop_shortcuts(old.into_iter().collect()),
                false => Reply::sorry(t!("taught.dont_know", what = unclear.join(", "))),
            });
        }
        let mut reply = match does == before {
            true => self.what_it_does_now(&old?),
            false => self.make_a_shortcut(&words, &does.join("\n")),
        };
        if !unclear.is_empty() {
            let left = t!("taught.dont_know", what = unclear.join(", "));
            reply.text = [&reply.text, " ", &left].concat();
        }
        Some(reply)
    }

    fn is_taught_as(&self, words: &str) -> Option<Todo> {
        let mut all = self.shortcuts().into_iter();
        all.find(|todo| key(words_of(todo)) == key(words))
    }

    fn is_taught(&self, words: &str) -> bool {
        self.is_taught_as(words).is_some()
    }

    /// It was taught or used just now, so "that should also mute" is about it.
    pub(super) fn was_about_these(&mut self, words: &str) {
        self.last_taught = Some((words.to_string(), 0));
    }

    fn what_it_does_now(&mut self, todo: &Todo) -> Reply {
        let words = words_of(todo).to_string();
        self.was_about_these(&words);
        Reply::say(t!(
            "taught.does_now",
            words = words,
            does = in_words(&todo.text)
        ))
        .choice(t!("shortcuts.try_it"), words)
    }

    /// The words and one order that says all of what stands there.
    fn made_by_the_rules(&self, text: &str) -> Option<(String, String)> {
        let super::shortcuts::Wish::Make(words, does) = self.wants_a_shortcut(text)? else {
            return None;
        };
        (!does.is_empty() && self.does_that_in_so_many_words(&does)).then_some((words, does))
    }

    fn ask_for_the_steps(&mut self, text: &str, about: Option<&str>) -> Option<String> {
        let taught: Vec<String> = match about.and_then(|words| self.is_taught_as(words)) {
            Some(one) => vec![one],
            None => Vec::new(),
        }
        .iter()
        .map(|todo| format!("{} => {}", words_of(todo), todo.text.replace('\n', " && ")))
        .collect();
        let taught = match taught.is_empty() {
            true => t!("taught.nothing").to_string(),
            false => taught.join("; "),
        };
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("taught.how_to_teach")),
                LlmChatMessage::new("user", t!("taught.they_say", taught = taught, text = text)),
            ],
            max_tokens: Some(120),
            one_line: true,
            ..Question::with(Carries::StaysHere("what words of yours stand for"))
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        self.log("INFO", &format!("taught: {}", answer.text));
        Some(answer.text)
    }

    /// One step as he does it: known as it is, or read out of loose words.
    fn as_orders(&mut self, step: &str) -> Option<Vec<String>> {
        if self.does_that_in_so_many_words(step) {
            return Some(vec![step.to_string()]);
        }
        let understood = self.ask_what_they_want(step, "");
        if let Some(understood) = understood.filter(|u| u.wants == Wants::Act) {
            let orders = understood.request.split("&&");
            let orders: Vec<String> = orders.map(|one| one.trim().to_string()).collect();
            if !orders.is_empty() && orders.iter().all(|one| self.knows(one)) {
                return Some(orders);
            }
        }
        (self.knows(step) || self.gives_work(step)).then(|| vec![step.to_string()])
    }

    /// "Also open the mail" and "don't open the mail anymore", with no model.
    fn by_the_rules(&self, known: &Todo, text: &str) -> Option<Vec<String>> {
        let mut steps: Vec<String> = known.text.split('\n').map(str::to_string).collect();
        let low = key(text);
        let rest = match low.find(&key(words_of(known))) {
            Some(at) => low[at + key(words_of(known)).len()..].to_string(),
            None => low.clone(),
        };
        let rest = rest.trim().trim_start_matches(',').trim();
        if let Some(more) = ["also ", "then also ", "and also ", "please also "]
            .iter()
            .find_map(|start| rest.strip_prefix(start))
            .or_else(|| rest.strip_suffix(" too"))
            .or_else(|| rest.strip_suffix(" as well"))
        {
            let more = more.trim();
            return self.does_that_in_so_many_words(more).then(|| {
                steps.push(more.to_string());
                steps
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_with_the_steps() {
        let read = |line| read_line(line).unwrap();
        assert_eq!(
            read("snack board => open recipes && put on jazz."),
            (
                "snack board".into(),
                vec!["open recipes".into(), "put on jazz".into()]
            )
        );
        // Twice is once, and nothing is nothing.
        assert_eq!(
            read("\"desk\" => mute && Mute"),
            ("desk".into(), vec!["mute".into()])
        );
        assert_eq!(read("desk =>"), ("desk".into(), vec![]));
        assert_eq!(read_line("none"), None);
    }

    #[test]
    fn words_stand_in_a_sentence_only_as_a_whole() {
        let all = words("When I say movie night, also dim it");
        assert!(stands_in(&all, &words("movie night")));
        assert!(!stands_in(&all, &words("movie")) || all.contains(&"movie".to_string()));
        assert!(!stands_in(&all, &words("vie nig")));
    }
}
