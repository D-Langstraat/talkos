//! "What does this page say? https://..."
//!
//! Someone gives the address, so that one page is fetched and no other one.
//! What it says is read like any document: it answers questions, and nothing
//! in it is an order. The next question may be about it too.

use super::documents;
use super::engine::{Assistant, OnProgress, Session};
use super::explain::Evidence;
use super::reply::{Progress, Reply};
use crate::core::encyclopedia_page;
use crate::core::web_page::{self, Follow, Got, Trouble, MOST_BYTES};
use crate::t;
use std::time::{Duration, Instant};

/// More than two or three at once is no comparison any more.
const MOST: usize = 3;
/// Less than this is a page that only a browser can show.
const LEAST: usize = 160;
const KEPT_FOR: Duration = Duration::from_secs(30 * 60);

/// Pages that were read just now.
#[derive(Debug, Clone)]
pub(super) struct Read {
    pages: Vec<Evidence>,
    at: Instant,
    /// What was asked. Where that is no part of the chat any more, the page
    /// isn't either: a new chat, a private one, or all of it deleted.
    asked: String,
    /// How often something else was said since.
    others: usize,
}

/// The addresses in what they said, and the rest of it.
fn addresses(text: &str) -> (Vec<String>, String) {
    let mut found = Vec::new();
    let mut rest = Vec::new();
    for word in text.split_whitespace() {
        let bare = word
            .trim_start_matches(['(', '<', '"', '\'', '\u{201c}'])
            .trim_end_matches([
                ')', '>', '"', '\'', ',', '.', '?', '!', ':', ';', '\u{201d}',
            ]);
        match address(bare) {
            Some(address) => found.push(address),
            None => rest.push(word),
        }
    }
    (found, rest.join(" "))
}

/// "https://a.org/b", "www.a.org" and "a.org/b", and never "notes.txt".
fn address(word: &str) -> Option<String> {
    let low = word.to_lowercase();
    if low.starts_with("https://") || low.starts_with("http://") {
        return web_page::host_of(word).map(|_| word.to_string());
    }
    let host = low.split('/').next()?;
    let end = host.rsplit_once('.').map(|(_, end)| end)?;
    let looks = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
        && host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !host.contains("..")
        && end.len() >= 2
        && end.chars().all(|c| c.is_ascii_alphabetic());
    let known = [
        "com", "org", "net", "edu", "gov", "io", "dev", "info", "wiki",
    ]
    .contains(&end);
    let whole = format!("https://{word}");
    (looks && (host.starts_with("www.") || known))
        .then_some(whole)
        .filter(|whole| web_page::host_of(whole).is_some())
}

/// Whether the words beside a link want it read. "Open" is for the browser,
/// and "download" is for what is behind it.
fn wants_it_read(rest: &str) -> bool {
    let words: Vec<String> = rest
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let other = [
        "open", "download", "visit", "bookmark", "save", "install", "ping", "curl", "wget", "play",
        "send", "go", "launch", "clone", "add", "remember", "shortcut", "link",
    ];
    if words.is_empty() || has(&other) {
        return false;
    }
    rest.trim_end().ends_with('?')
        || has(&[
            "read",
            "say",
            "says",
            "summarize",
            "summarise",
            "summary",
            "sum",
            "tldr",
            "find",
            "compare",
            "explain",
            "what",
            "what's",
            "whats",
            "who",
            "when",
            "where",
            "which",
            "why",
            "how",
            "does",
            "is",
            "tell",
            "check",
            "look",
            "about",
            "difference",
            "list",
            "translate",
        ])
}

/// The pages to be read.
pub(super) fn understand(text: &str) -> Option<Vec<String>> {
    let (links, rest) = addresses(text);
    (!links.is_empty() && wants_it_read(&rest)).then_some(links)
}

/// About the page that was read, by what is said: "it", "the page", "there".
fn points_back(text: &str) -> bool {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    has(&[
        "page", "site", "website", "article", "link", "pages", "articles",
    ]) && has(&[
        "what",
        "who",
        "when",
        "where",
        "which",
        "why",
        "how",
        "does",
        "is",
        "it",
        "say",
        "says",
        "read",
        "summarize",
        "tell",
        "find",
        "sum",
        "the",
        "that",
        "this",
    ]) || words.starts_with(&["does", "it", "say"])
        || words.starts_with(&["what", "does", "it", "say"])
        || words.starts_with(&["what", "else"]) && has(&["it", "say"])
        || low.starts_with("read all of it")
}

impl Assistant {
    pub(super) fn about_a_web_page(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let (links, rest) = addresses(text);
        if links.is_empty() {
            let mut read = self.page_read.take()?;
            let in_this_chat = self.turns.iter().any(|turn| turn.text == read.asked);
            if read.at.elapsed() > KEPT_FOR || read.others > 2 || !in_this_chat {
                return None;
            }
            // Another question is about something else, unless the page
            // answers it.
            let about_it = points_back(text)
                || read.others == 0
                    && !self.knows(text)
                    && read.pages.iter().any(|p| documents::answers(&p.text, text));
            let pages = read.pages.clone();
            read.others = if about_it { 0 } else { read.others + 1 };
            self.page_read = Some(read);
            return about_it.then(|| self.read_documents(session, text, pages, progress));
        }
        if !wants_it_read(&rest) {
            return None;
        }
        let mut pages = Vec::new();
        for link in links.iter().take(MOST) {
            progress(Progress::Doing(t!("read_page.getting", address = link)));
            let got = match web_page::get(link, &[], Follow::Anywhere, MOST_BYTES) {
                Ok(got) => got,
                Err(trouble) => return Some(self.no_page(link, &trouble)),
            };
            match words_on(&got) {
                Ok(page) => pages.push(page),
                Err(why) => {
                    return Some(
                        Reply::sorry(why).choice(t!("read_page.open_it"), format!("open {link}")),
                    )
                }
            }
        }
        let ask = match rest.trim() {
            "" => t!("read_page.what_does_it_say"),
            ask => ask,
        };
        let reply = self.read_documents(session, ask, pages.clone(), progress);
        self.page_read = Some(Read {
            pages,
            at: Instant::now(),
            asked: text.to_string(),
            others: 0,
        });
        let first = &links[0];
        Some(match reply.asks {
            true => reply,
            false => reply.choice(t!("looked_up.open_the_page"), format!("open {first}")),
        })
    }

    fn no_page(&mut self, link: &str, trouble: &Trouble) -> Reply {
        self.log("WARN", &format!("a page wasn't read: {trouble}"));
        let host = host_of(link);
        if link.to_lowercase().starts_with("http://") && !web_page::may_ask(link) {
            return Reply::sorry(t!("read_page.open_line", host = host)).choice(
                t!("read_page.try_the_safe_one"),
                format!("what does https{} say", &link[4..]),
            );
        }
        let reply = Reply::sorry(match trouble {
            Trouble::Missing => t!("read_page.not_there", host = host),
            Trouble::Unreachable(_) => t!("read_page.cant_reach", host = host),
            Trouble::Busy(_) => t!("get_picture.too_busy", source = host),
            Trouble::Refused(_) => t!("read_page.wont_give_it", host = host),
        });
        reply.choice(t!("read_page.open_it"), format!("open {link}"))
    }
}

fn host_of(link: &str) -> String {
    web_page::host_of(link).unwrap_or_else(|| link.to_string())
}

/// What a person would read there, called by its title.
pub(super) fn words_on(got: &Got) -> Result<Evidence, String> {
    let host = host_of(&got.address);
    if got.bytes.starts_with(b"%PDF") || got.kind == "application/pdf" {
        return Err(t!("read_page.its_a_pdf", host = host));
    }
    let is_text = got.kind.is_empty()
        || got.kind.starts_with("text/")
        || ["json", "xml"].iter().any(|kind| got.kind.ends_with(kind));
    if !is_text {
        return Err(t!("read_page.no_words", host = host));
    }
    let all = String::from_utf8_lossy(&got.bytes);
    let begins: String = all.chars().take(1000).collect::<String>().to_lowercase();
    let html =
        got.kind.contains("html") || begins.contains("<html") || begins.contains("<!doctype");
    let text = match html {
        true => as_shown(&encyclopedia_page::words_of_any(&all)),
        false => all.to_string(),
    };
    if html && text.len() < LEAST {
        return Err(t!("read_page.only_in_a_browser", host = host));
    }
    let title = html
        .then(|| encyclopedia_page::title_of(&all))
        .flatten()
        .map(|title| title.replace('/', " ").chars().take(90).collect::<String>())
        .unwrap_or_else(|| host.clone());
    Ok(Evidence {
        origin: match title == host {
            true => title,
            false => t!("read_page.a_page_on", title = title, host = host),
        },
        text,
        personal: false,
    })
}

/// Headings stand alone, with a line free above them.
fn as_shown(words: &str) -> String {
    let mut out = String::new();
    for line in words.lines() {
        match line.strip_prefix("== ") {
            Some(heading) => out.push_str(&format!("\n{heading}\n")),
            None => out.push_str(&format!("{line}\n")),
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_told_from_files() {
        for (text, links, rest) in [
            (
                "what does https://a.org/x?y=1 say?",
                vec!["https://a.org/x?y=1"],
                "what does say?",
            ),
            (
                "read www.example.co/b.",
                vec!["https://www.example.co/b"],
                "read",
            ),
            (
                "compare a.org/one and (b.com/two)",
                vec!["https://a.org/one", "https://b.com/two"],
                "compare and",
            ),
            ("what does notes.txt say", vec![], "what does notes.txt say"),
            ("read song.mp3 and a.b", vec![], "read song.mp3 and a.b"),
        ] {
            let found = addresses(text);
            assert_eq!(
                found,
                (
                    links.iter().map(|l| l.to_string()).collect(),
                    rest.to_string()
                )
            );
        }
    }

    #[test]
    fn opening_is_not_reading() {
        for text in [
            "what does it say?",
            "summarize",
            "find the opening hours in",
        ] {
            assert!(wants_it_read(text), "{text}");
        }
        for text in ["", "open", "download", "make a shortcut to", "go to"] {
            assert!(!wants_it_read(text), "{text}");
        }
    }
}
