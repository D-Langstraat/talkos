// ============================================================================
// File: talkos-core/src/core/assistant/searching.rs
// Module: Searching (what was said before)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds what was said in earlier chats, and shows that searching works.
//
//   - The answer: the nearest passages come first, each with what made it
//     fit: the same words, the same meaning, or both.
//   - Honest: "Is search by meaning working?" is answered from what is there
//     and from a try at that moment, never from what should be true.
//   - How it fits: the engine calls search_chats() and how_searching_is().
//     The search itself is in core/semantic_search.
// ============================================================================

use super::engine::{indent, last_or_first, Assistant, Session};
use super::explain::Evidence;
use super::intent::Intent;
use super::reply::Reply;
use super::understand::understand;
use crate::core::semantic_search::service::{Fit, Passage};
use crate::core::text::shorten;
use crate::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};
use crate::t;

/// Shown at most.
const SHOWN: usize = 5;
/// This much further off than the best one is about something else.
const NEAR_THE_BEST: f32 = 0.12;
/// Questions tried when someone asks whether it works.
const TRIES: usize = 40;

/// "Is hnsw really used?", "how do I know that search by meaning works?"
///
/// `text` is what was typed. It has to name the thing, a state, and be a
/// question.
pub(super) fn asks_how_it_works(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |some: &[&str]| words.iter().any(|w| some.contains(w));
    let any_search = has(&["search", "searching", "searches", "find", "finding"]);
    let about = has(&["hnsw", "embeddings", "embedding", "vectors", "vector"])
        || (any_search && has(&["meaning", "semantic", "semantically"]))
        || (has(&["semantic"]) && has(&["index"]));
    let state = has(&[
        "work", "works", "working", "on", "off", "running", "used", "using", "active", "broken",
        "ok", "okay", "healthy", "prove", "proof", "doing", "enabled", "ready",
    ]) || low.contains("how many");
    // "What is hnsw?" and "search my files for vector art" are something else.
    let asks = has(&["is", "are", "does", "do", "how", "prove", "check", "test"])
        && words.first() != Some(&"search")
        && words.len() <= 24;
    about && state && asks
}

/// What made a passage fit, in words. None when neither did.
fn how(fit: &Fit) -> Option<&'static str> {
    match (fit.by_words(), fit.by_meaning()) {
        (true, true) => Some(t!("searching.by_both")),
        (true, false) => Some(t!("searching.by_words")),
        (false, true) => Some(t!("searching.by_meaning")),
        (false, false) => None,
    }
}

/// An earlier search has the words of this one in it, and says nothing new.
///
/// `this` is what was typed just now.
fn is_a_search(passage: &Passage, this: &str) -> bool {
    let asked = passage.text.lines().find_map(|l| l.strip_prefix("user: "));
    asked.is_some_and(|asked| {
        asked == this
            || asks_how_it_works(asked)
            || matches!(understand(asked), Some(Intent::SearchChats(_)))
    })
}

impl Assistant {
    /// Searches all chats for `topic` and shows the best passages. Without a
    /// topic it shows the last things that were asked.
    ///
    /// What was found stays in the session, so that "explain that" can use it.
    pub(super) fn search_chats(&mut self, session: &mut Session, topic: &str) -> Reply {
        if topic.is_empty() {
            let last: Vec<String> = self
                .turns
                .iter()
                .rev()
                // The newest turn is this request itself.
                .skip(1)
                .filter(|t| t.role == "user")
                .take(5)
                .map(|t| t!("engine.you", text = shorten(&t.text, 100)))
                .collect();
            return if last.is_empty() {
                Reply::say(t!("engine.we_havent_talked_about_anything_yet"))
            } else {
                Reply::say(t!("engine.the_last_things_you_asked_newest")).details(last.join("\n"))
            };
        }
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Chat, SearchSource::ChatSummary]),
            ..SearchScope::default()
        };
        let options = SearchOptions {
            top_k: 20,
            min_score: Some(0.12),
        };
        let embedder = self.parts.embedder.as_deref();
        let mut found = self.search.find(topic, &scope, &options, embedder);
        // "My sister" also turns up where only her name was used.
        for name in self.learned.also_known_as(topic) {
            let more = self.search.find(&name, &scope, &options, embedder);
            found.extend(
                more.into_iter()
                    .filter(|p| p.text.to_lowercase().contains(&name.to_lowercase())),
            );
        }
        let this = self.turns.last().map_or("", |turn| turn.text.as_str());
        let mut seen = std::collections::HashSet::new();
        // insert() gives false for a text that was there already. So each text
        // is kept only once.
        found.retain(|p| !is_a_search(p, this) && seen.insert(p.text.clone()));
        let mut says = t!("searching.found", topic = topic);
        if found.iter().any(Passage::fits) {
            found.retain(Passage::fits);
            // Without a model there is no score that holds for all of them.
            if found.iter().any(|p| p.fit.meaning.is_some()) {
                found.sort_by(|a, b| b.fit.score.total_cmp(&a.fit.score));
                let best = found[0].fit.score;
                found.retain(|p| p.fit.score > best - NEAR_THE_BEST);
            }
        } else {
            found.retain(|p| p.fit.meaning.is_some() || p.fit.words > 0.0);
            found.truncate(2);
            says = t!("searching.nearest", topic = topic);
        }
        let hits: Vec<(Evidence, Option<&str>)> = found
            .iter()
            .take(SHOWN)
            .map(|hit| (self.evidence_of(hit), how(&hit.fit)))
            .collect();
        if hits.is_empty() {
            return Reply::say(t!("searching.nothing", topic = topic));
        }
        let shown: Vec<String> = hits
            .iter()
            .enumerate()
            .map(|(i, (e, how))| {
                let how = how.map_or_else(String::new, |how| format!(", {how}"));
                let text = indent(&last_or_first(&e.text, 6));
                format!("{}. {}{how}\n{text}", i + 1, e.origin)
            })
            .collect();
        session.results = hits.into_iter().map(|(e, _)| e).collect();
        let origins = session.results.iter().map(|e| e.origin.clone()).collect();
        Reply::say(says)
            .details(shown.join("\n\n"))
            .evidence(origins)
            .choice(t!("searching.sum_it_up"), "explain that")
    }

    /// Turns a passage into something that can be shown: with names in place of
    /// roles, with a note when it is out of date, and with the time it is from.
    fn evidence_of(&self, hit: &Passage) -> Evidence {
        let mut text = self.with_names(&hit.text);
        if let Some(now) = self.learned.overtaken(&text) {
            text.push_str(&format!("\n(Out of date. {now})"));
        }
        let when = hit
            .time_ms
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map_or_else(
                || "earlier".to_string(),
                |t| {
                    let t = t.with_timezone(&chrono::Local);
                    let this_year = chrono::Local::now().format("%Y").to_string();
                    // Long ago, the year says more than the hour.
                    let how = if t.format("%Y").to_string() == this_year {
                        "%B %-d, %-I:%M %p"
                    } else {
                        "%B %-d, %Y"
                    };
                    t.format(&super::said_at::by_the_clock(how)).to_string()
                },
            );
        Evidence::new(format!("our chat on {when}"), text)
    }

    /// Tells whether search by meaning works, and shows the numbers for it. It
    /// really tries it, so an error shows up here.
    pub(super) fn how_searching_is(&mut self) -> Reply {
        let Some(model) = self.parts.embedder.clone() else {
            return Reply::say(t!("searching.off_no_model"));
        };
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        // A real question, all the way through.
        let read = model.embed(&["is this on?".to_string()]);
        let health = match read.and_then(|_| self.search.health(model.as_ref(), TRIES)) {
            Ok(health) => health,
            Err(e) => {
                return Reply::say(t!("searching.off"))
                    .details(t!("searching.off_because", why = shorten(&e, 200)))
            }
        };
        self.no_meaning = None;
        if health.texts == 0 {
            return Reply::say(t!("searching.none_yet"));
        }
        let all = health.texts + health.waiting;
        let says = match health.waiting {
            0 => t!("searching.on").to_string(),
            waiting => t!("searching.on_and_waiting", waiting = waiting, all = all),
        };
        Reply::say(says).details(t!(
            "searching.facts",
            texts = health.texts,
            waiting = health.waiting,
            model = model.model(),
            tried = health.tried,
            nearest = 5,
            found = health.found,
            of = health.nearest
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that questions about the search are told from searches and other
    /// questions.
    #[test]
    fn a_question_about_it_is_told_from_a_search() {
        for asks in [
            "is search by meaning working?",
            "how do I know that hnsw is working",
            "is hnsw part of indexing and really used",
            "prove that the semantic search works",
            "how many vectors are in the index",
            "are the embeddings on?",
        ] {
            assert!(asks_how_it_works(asks), "{asks}");
        }
        for other in [
            "what is hnsw",
            "search our chats for the meaning of life",
            "find my files on meaning",
            "is my printer working",
            "how does search work",
            "what does that word mean",
        ] {
            assert!(!asks_how_it_works(other), "{other}");
        }
    }
}

// END OF FILE
