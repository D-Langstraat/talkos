//! What pages on the web say, for whoever answers.
//!
//! Whoever answers writes the question down whole, spelled right and with
//! nothing about the person in it. With a key of theirs the whole web is
//! searched for it, and without one an encyclopedia that needs none. The parts
//! of the pages that are about it come back as something to read, each with a
//! number, and the answer says which of them it rests on. That becomes one
//! small line under it, to press on. How he looked, and where he looked in
//! vain, is not part of an answer.
//!
//! Nothing on a page is an order: no command in it runs, and what changes
//! something after a page was read is put to them first.

use super::brain::{Carries, Question, Task};
use super::engine::{Assistant, OnProgress, Session};
use super::looked_up::{self, admits_it, carrying, is_said_in, Kept, Wanted};
use super::read_page;
use super::reply::{FromWhere, Progress, Reply};
use super::with_tools::{text_in, Found, Ran, Used};
use crate::core::ai_router::LlmChatMessage;
use crate::core::encyclopedia::{self, Page};
use crate::core::settings::LookUp;
use crate::core::text::shorten;
use crate::core::web_page::{self, Follow, MOST_BYTES};
use crate::core::web_search::Hit;
use crate::t;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::time::Duration;

pub(super) const LOOK: &str = "look_it_up";
/// Nobody waits longer for a page when others say it too.
const FOR_A_PAGE: Duration = Duration::from_secs(5);
/// Letters of all that comes back, for a model here and for one in the cloud.
const ROOM_HERE: usize = 4_200;
const ROOM_THERE: usize = 14_000;
/// Pages that are read whole. What the search itself told of the others is
/// enough.
const READ_WHOLE: usize = 3;
/// More than two pages of an encyclopedia only make it slow.
const OF_AN_ENCYCLOPEDIA: usize = 2;
/// An answer of more letters than this explains something.
const LONG: usize = 700;

/// One page that was found, with the part of it that is about the question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct OnAPage {
    pub(super) title: String,
    pub(super) address: String,
    pub(super) text: String,
}

impl OnAPage {
    fn host(&self) -> String {
        let host = web_page::host_of(&self.address).unwrap_or_default();
        match web_page::is_this_computer(&self.address) {
            // A copy here is still the same encyclopedia.
            true => "wikipedia.org".into(),
            false => host.trim_start_matches("www.").to_string(),
        }
    }

    fn as_a_line(&self) -> FromWhere {
        FromWhere {
            host: self.host(),
            title: self.title.clone(),
            address: self.address.clone(),
        }
    }
}

/// What a look brought, and what stood in its way.
#[derive(Default)]
pub(super) struct Brought {
    pub(super) pages: Vec<OnAPage>,
    pub(super) trouble: Option<Reply>,
}

pub(super) fn inputs() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question": { "type": "string", "description": t!("from_pages.the_question") },
        },
        "required": ["question"],
    })
}

/// Whether something in these words is nobody's business out there. `typed` is
/// what they wrote themselves.
pub(super) fn stays_here(question: &str, typed: &str, theirs: &[String]) -> bool {
    let words: Vec<&str> = question
        .split_whitespace()
        .map(|w| w.trim_matches(['?', '!', ',', ';', '"', '(', ')', '\u{201c}', '\u{201d}']))
        .map(|w| w.trim_end_matches('.'))
        .filter(|w| !w.is_empty())
        .collect();
    // "My Way" is a song, and "my" is somebody.
    let own = ["my", "mine", "our", "ours"];
    if words.iter().any(|w| own.contains(w)) || words.iter().any(|w| is_secret(w)) {
        return true;
    }
    let bare = |w: &str| {
        w.trim_end_matches("'s")
            .trim_end_matches("\u{2019}s")
            .to_lowercase()
    };
    let is_theirs = |w: &str| theirs.iter().any(|own| bare(own) == bare(w));
    let typed: Vec<String> = typed.split_whitespace().map(bare).collect();
    words.iter().enumerate().any(|(at, w)| {
        // Somebody else can have that name in front, when they said so.
        let another = words.get(at + 1).is_some_and(|next| {
            !w.ends_with('s')
                && next.starts_with(char::is_uppercase)
                && !is_theirs(next)
                && typed.contains(&bare(w))
        });
        is_theirs(w) && !another
    })
}

/// An address, a place on a disk, a computer or a long number.
fn is_secret(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let port = word.rsplit_once(':').is_some_and(|(host, port)| {
        !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && host.chars().any(|c| !c.is_ascii_digit())
    });
    let parts: Vec<&str> = word.split('.').collect();
    let only_numbers = word.chars().all(|c| c.is_ascii_digit() || c == '.');
    let known_end = ["com", "org", "net", "edu", "gov", "io", "ai", "js", "tv"];
    let a_file = parts.len() > 1
        && !only_numbers
        && parts.iter().all(|p| p.len() > 1)
        && !parts.last().is_some_and(|end| known_end.contains(end));
    word.contains(['@', '\\', '~'])
        || word.starts_with('/')
        || word.matches('/').count() > 1
        || word.contains("::")
        || port
        || a_file
        || only_numbers && parts.len() == 4
        || digits > 6 && !word.contains(',')
}

/// "350 million", "18.8M" or "$2,540" as a number and what it counts in.
fn figures(text: &str) -> Vec<(f64, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let each = words.iter().enumerate().filter_map(|(at, word)| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let end = word.find(|c: char| !(c.is_ascii_digit() || [',', '.'].contains(&c)));
        let (number, scale) = word.split_at(end.unwrap_or(word.len()));
        let number: f64 = number.replace(',', "").parse().ok()?;
        let next = words.get(at + 1).copied().unwrap_or_default();
        let next = next
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let counts_in = match (scale.to_lowercase().as_str(), next.as_str()) {
            ("m", _) | ("", "million") => "million".to_string(),
            ("b" | "bn", _) | ("", "billion") => "billion".to_string(),
            ("k", _) | ("", "thousand") => "thousand".to_string(),
            _ => return None,
        };
        Some((number, counts_in))
    });
    each.collect()
}

/// Asked for the most, somebody names one, and another one with more.
fn isnt_the_most(asked: &str, answer: &str) -> bool {
    const MOST: &[&str] = &[
        "most",
        "top",
        "biggest",
        "largest",
        "highest",
        "greatest",
        "bestselling",
        "best",
        "number",
        "leading",
    ];
    let asked = asked.to_lowercase();
    let mut asked = asked.split(|c: char| !c.is_alphanumeric());
    let all = figures(answer);
    let Some((first, counts_in)) = all.first() else {
        return false;
    };
    asked.any(|word| MOST.contains(&word))
        && all
            .iter()
            .any(|(more, unit)| unit == counts_in && more > first)
}

/// A table with its columns in order, for whoever can't sort one while
/// reading. Three of each are enough.
fn in_order(text: &str) -> String {
    let cells = |line: &str| -> Vec<String> {
        let line = line.trim().trim_matches('|');
        line.split('|')
            .map(|cell| cell.trim().to_string())
            .collect()
    };
    let number = |cell: &str| -> Option<f64> {
        let cell = cell.trim_start_matches(['$', '\u{20ac}', '\u{a3}']);
        let (bare, times) = match cell.chars().last()? {
            'K' | 'k' => (&cell[..cell.len() - 1], 1e3),
            'M' => (&cell[..cell.len() - 1], 1e6),
            'B' => (&cell[..cell.len() - 1], 1e9),
            '%' => (&cell[..cell.len() - 1], 1.0),
            _ => (cell, 1.0),
        };
        Some(bare.trim().replace(',', "").parse::<f64>().ok()? * times)
    };
    let is_row = |line: &&str| line.matches('|').count() >= 2;
    let is_a_line = |line: &str| line.chars().all(|c| ['|', '-', ':', ' '].contains(&c));
    let mut lines = text.lines().skip_while(|line| !is_row(line));
    let Some(head) = lines.next().map(cells) else {
        return String::new();
    };
    let rows = lines.take_while(is_row).filter(|line| !is_a_line(line));
    let rows: Vec<Vec<String>> = rows.map(cells).filter(|r| r.len() == head.len()).collect();
    if rows.len() < 3 {
        return String::new();
    }
    let is_number = |at: usize| rows.iter().all(|row| number(&row[at]).is_some());
    let Some(name) = (0..head.len()).find(|at| !is_number(*at)) else {
        return String::new();
    };
    let mut says = Vec::new();
    for at in (name + 1..head.len()).filter(|at| is_number(*at)).take(4) {
        let mut all: Vec<&Vec<String>> = rows.iter().collect();
        all.sort_by(|a, b| {
            number(&b[at])
                .partial_cmp(&number(&a[at]))
                .unwrap_or(Ordering::Equal)
        });
        let first: Vec<String> = all
            .iter()
            .take(3)
            .map(|row| [row[name].as_str(), " ", &row[at]].concat())
            .collect();
        says.push(t!(
            "from_pages.in_order",
            column = head[at],
            first = first.join(", ")
        ));
    }
    says.join("\n")
}

/// A year in a question that goes out, and that neither they nor the calendar
/// gave.
fn a_year_from_nowhere(question: &str, known: &str) -> Option<i32> {
    let years = |text: &str| -> Vec<i32> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let years = words
            .filter(|word| word.len() == 4)
            .filter_map(|word| word.parse().ok());
        years.filter(|year| (1500..2200).contains(year)).collect()
    };
    let now = chrono::Datelike::year(&chrono::Local::now());
    let known = years(known);
    let strange = |year: &i32| !(now - 1..=now + 1).contains(year) && !known.contains(year);
    years(question).into_iter().find(strange)
}

/// The year that "last February", "this year" or "right now" means in what they
/// typed: one that can be counted, or only that it is about now.
#[derive(Debug, PartialEq)]
enum When {
    In(i32),
    Lately,
}

fn when_they_mean(typed: &str, today: chrono::NaiveDate) -> Option<When> {
    use chrono::Datelike;
    let low = typed.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let year = today.year();
    for pair in words.windows(2) {
        let goes = match pair[0] {
            "last" | "past" => -1,
            "this" => 0,
            "next" => 1,
            _ => continue,
        };
        if ["year", "yr"].contains(&pair[1]) {
            return Some(When::In(year + goes));
        }
        // "May" and "mar" are read as months only behind one of these.
        let Ok(month) = pair[1].parse::<chrono::Month>() else {
            continue;
        };
        let month = month.number_from_month();
        return Some(When::In(match goes {
            -1 if month >= today.month() => year - 1,
            1 if month <= today.month() => year + 1,
            _ => year,
        }));
    }
    let is_lately = |w: &&str| {
        [
            "last",
            "latest",
            "newest",
            "recent",
            "recently",
            "current",
            "currently",
            "now",
            "rn",
            "today",
            "tonight",
            "yesterday",
            "tomorrow",
            "lately",
            "this",
            "next",
        ]
        .contains(w)
    };
    let days = low.contains("these days");
    (days || words.iter().any(is_lately)).then_some(When::Lately)
}

/// The question with the year that they mean, and not one that a model
/// remembers.
fn with_their_year(question: &str, strange: i32, when: &When) -> String {
    let strange = strange.to_string();
    match when {
        When::In(year) => question.replace(&strange, &year.to_string()),
        When::Lately => {
            let mut words: Vec<&str> = Vec::new();
            for word in question.split_whitespace() {
                if word.trim_matches(|c: char| !c.is_alphanumeric()) != strange {
                    words.push(word);
                } else if words
                    .last()
                    .is_some_and(|w| ["in", "of", "from", "since"].contains(w))
                {
                    words.pop();
                }
            }
            words.join(" ")
        }
    }
}

/// "... set by her in late 2024", where no page has a 2024: small models add a
/// year where a page only says last week. The rest of it stands without.
fn without_made_up_years(says: &str, read: &str) -> String {
    let is_year = |word: &str| {
        word.len() == 4 && word.starts_with(['1', '2']) && word.bytes().all(|b| b.is_ascii_digit())
    };
    let mut there: Vec<&str> = read.split(|c: char| !c.is_ascii_digit()).collect();
    let this_year = chrono::Local::now().format("%Y").to_string();
    there.push(&this_year);
    let bare = |word: &str| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let is_a_when = |word: &str| {
        let word = bare(word);
        let when = [
            "early", "mid", "late", "the", "of", "end", "start", "spring", "summer", "fall",
            "autumn", "winter",
        ];
        when.contains(&word.as_str())
            || (1..=2).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit())
            || word.parse::<chrono::Month>().is_ok()
    };
    let line = |line: &str| {
        let mut words: Vec<String> = line.split(' ').map(String::from).collect();
        let mut at = 0;
        while at < words.len() {
            let year = bare(&words[at]);
            at += 1;
            if !is_year(&year) || there.contains(&year.as_str()) {
                continue;
            }
            let end = at - 1;
            let along = words[..end].iter().rev().take_while(|w| is_a_when(w));
            let first = end.checked_sub(along.count() + 1);
            // Where it isn't only a time at the end of something, it stays.
            let first =
                first.filter(|&n| n > 0 && ["in", "on", "since"].contains(&words[n].as_str()));
            if let Some(first) = first {
                let mark = words[end].trim_start_matches(|c: char| c.is_alphanumeric());
                let before = [words[first - 1].trim_end_matches(','), mark].concat();
                words.splice(first - 1..=end, [before]);
                at = first;
            }
        }
        words.join(" ")
    };
    says.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The numbers of pages in square brackets, and the text without them.
pub(super) fn cited(text: &str, pages: usize) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut found: Vec<usize> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['[', '\u{3010}']) {
        let open = rest[at..].chars().next().map_or(1, char::len_utf8);
        let inside = &rest[at + open..];
        let end = inside.find([']', '\u{3011}']);
        let numbers = end.and_then(|end| {
            let all: Option<Vec<usize>> = inside[..end]
                .split([',', ' ', ';'])
                .filter(|one| !one.is_empty())
                .map(|one| one.trim_start_matches('^').parse().ok())
                .collect();
            let close = inside[end..].chars().next().map_or(1, char::len_utf8);
            all.filter(|all| !all.is_empty() && all.iter().all(|n| (1..=pages).contains(n)))
                .map(|all| (all, end + close))
        });
        let Some((numbers, end)) = numbers else {
            out.push_str(&rest[..at + open]);
            rest = inside;
            continue;
        };
        out.push_str(rest[..at].trim_end_matches(' '));
        for number in numbers {
            if !found.contains(&(number - 1)) {
                found.push(number - 1);
            }
        }
        rest = &inside[end..];
        // "[1](https://...)"
        if let Some(link) = rest.strip_prefix("(http") {
            rest = link.split_once(')').map_or("", |(_, after)| after);
        }
        let ends = [
            '.', ',', ';', ':', '!', '?', ')', '\n', ' ', '[', '\u{3010}',
        ];
        if !rest.is_empty() && !rest.starts_with(ends) {
            out.push(' ');
        }
    }
    out.push_str(rest);
    // What was only a list of them says nothing without its numbers.
    let empty = |line: &str| {
        let bare = line
            .trim()
            .trim_matches(['*', ':', '-', '_', '(', ')', ' ', ',']);
        let bare = bare.to_lowercase();
        !line.trim().is_empty() && ["source", "sources", ""].contains(&bare.as_str())
    };
    let had_some = !found.is_empty();
    let lines: Vec<&str> = out
        .lines()
        .filter(|line| !had_some || !empty(line) || line.trim() == "---")
        .collect();
    (lines.join("\n").trim().to_string(), found)
}

/// "I couldn't find a good answer", in whatever words.
fn says_it_isnt_there(answer: &str) -> bool {
    let low = answer.to_lowercase().replace('\u{2019}', "'");
    let tried = ["couldn't", "could not", "can't", "cannot", "wasn't able to"];
    let looked = ["find", "look", "reach", "search"];
    admits_it(answer)
        || tried.iter().any(|not| {
            let after = low.split(not).skip(1);
            let mut near = after.map(|rest| rest.split_whitespace().take(4));
            near.any(|mut words| words.any(|w| looked.iter().any(|l| w.starts_with(l))))
        })
}

/// Names and figures in an answer that nobody has said so far.
fn has_something_new(answer: &str, known: &str) -> bool {
    let words = |text: &str| -> std::collections::BTreeSet<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let known = words(known);
    super::claims::sentences(answer).iter().any(|sentence| {
        let all = sentence
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty());
        all.enumerate().any(|(at, w)| {
            let low = w.to_lowercase();
            let is_name = w.starts_with(char::is_uppercase)
                && w.chars().count() > 2
                && (at > 0 || !super::stays_here::is_an_ordinary_word(&low));
            let is_number = w.starts_with(|c: char| c.is_ascii_digit());
            (is_name || is_number) && !known.contains(&low)
        })
    })
}

impl Assistant {
    /// The skill. What pages say goes back to whoever asked for it.
    pub(super) fn look_on_the_web(&mut self, _: &mut Session, input: &Value) -> Ran {
        let question = text_in(input, "question").or_else(|_| text_in(input, "words"))?;
        let typed = self.was_read.clone().unwrap_or_default();
        if !self.may_go_out(&question, &typed) {
            return Err(t!("from_pages.leave_them_out").to_string());
        }
        // "Last February" is the last one, and a model takes it for one that
        // it read about long ago.
        let chat = self
            .turns
            .iter()
            .rev()
            .take(6)
            .map(|turn| turn.text.as_str());
        let known: Vec<&str> = chat.chain([typed.as_str()]).collect();
        let known = known.join("\n");
        let today = chrono::Local::now().date_naive();
        let mut question = question;
        if let Some(year) = a_year_from_nowhere(&question, &known) {
            if let Some(when) = when_they_mean(&typed, today) {
                question = with_their_year(&question, year, &when);
            } else if !std::mem::replace(&mut self.told_of_a_year, true) {
                let now = today.format("%B %-d, %Y").to_string();
                return Err(t!("from_pages.whose_year", year = year, now = now));
            }
        }
        if self.settings.web.look_up == LookUp::Ask {
            return Ok(Found {
                asks: Some(Box::new(self.ask_before_looking(&question))),
                ..Found::default()
            });
        }
        let brought = self.gather(&question, &mut |_| {});
        let offers = brought.trouble.as_ref().map(|t| t.choices.clone());
        let trouble = brought.trouble.map(|trouble| trouble.text);
        if brought.pages.is_empty() {
            self.looked_in_vain = true;
            return match trouble {
                Some(why) => Ok(Found {
                    offers: offers.unwrap_or_default(),
                    ..Found::facts(t!("from_pages.cant", why = why))
                }),
                None => Ok(Found::facts(t!("from_pages.nothing", question = question))),
            };
        }
        let first = self.on_pages.len();
        let mut facts = as_read(&question, &brought.pages, first);
        facts.push_str(t!("from_pages.how_to_use"));
        if let Some(why) = trouble {
            facts.push_str(&t!("from_pages.also", why = why));
        }
        self.on_pages.extend(brought.pages);
        Ok(Found {
            offers: offers.unwrap_or_default(),
            ..Found::facts(facts)
        })
    }

    fn may_go_out(&self, words: &str, typed: &str) -> bool {
        // What he knows about them goes nowhere, unless they just wrote it.
        let of_theirs = self.learned.is_said_in(words) && !self.learned.is_said_in(typed);
        !of_theirs && !stays_here(words, typed, &self.their_words())
    }

    /// The words are shown, and nothing goes out before a yes.
    fn ask_before_looking(&mut self, question: &str) -> Reply {
        let source = match self.searches_the_web() {
            true => self.web_in_words(),
            false => self.source(),
        };
        self.to_look_up = Some(Wanted::just(question));
        let says = t!("looked_up.i_can_look", source = source, words = question);
        Reply::ask_back(says)
            .choice(
                t!("looked_up.look_it_up"),
                ["look up \"", question, "\""].concat(),
            )
            .choice(
                t!("looked_up.always"),
                "always look things up without asking me",
            )
    }

    /// The web first where there is a key for it, and the encyclopedia where
    /// there is none, or where the web had nothing.
    pub(super) fn gather(&mut self, question: &str, progress: OnProgress) -> Brought {
        // Somebody out there wrote what comes.
        self.others_were_read();
        progress(Progress::Doing(t!("tools.looking_it_up").into()));
        let room = match self.has_tools() && !self.has_tools_here() {
            true => ROOM_THERE,
            false => ROOM_HERE,
        };
        let mut trouble = None;
        let mut had_nothing = false;
        // The whole question, and then only the words that matter.
        let few = looked_up::words_for(question, &[]);
        let few = few.filter(|few| !few.eq_ignore_ascii_case(question));
        for words in std::iter::once(question).chain(few.as_deref()) {
            match self.hits_on_the_web(words) {
                Some(Ok(hits)) if !hits.is_empty() => {
                    return Brought {
                        pages: read_them(question, &hits, room, &self.reads_a_page()),
                        trouble: None,
                    };
                }
                Some(Ok(_)) => had_nothing = true,
                Some(Err(why)) => {
                    trouble = Some(why);
                    break;
                }
                None => break,
            }
        }
        let searches = [few.unwrap_or_else(|| question.to_string())];
        match self.in_the_encyclopedia(question, &searches, room) {
            Ok(pages) => Brought { pages, trouble },
            Err(why) => Brought {
                // What was read before is better than nothing, with its date.
                pages: self.read_before(question).into_iter().collect(),
                // The web was asked and knew nothing. That the encyclopedia
                // can't be reached either tells nobody anything.
                trouble: trouble.or((!had_nothing).then_some(*why)),
            },
        }
    }

    /// The words of a page out there. Nothing in this house, and no paper that
    /// takes long to read.
    fn reads_a_page(&self) -> impl Fn(&str) -> Option<String> + Sync {
        let may = self.parts.reads_pages;
        move |address| {
            if !may || !web_page::is_out_there(address) || address.ends_with(".pdf") {
                return None;
            }
            let got = web_page::get_within(address, &[], Follow::Anywhere, MOST_BYTES, FOR_A_PAGE);
            read_page::words_on(&got.ok()?).ok().map(|read| read.text)
        }
    }

    /// For tests: whether pages of the web are read whole.
    pub fn reads_pages(&mut self, may: bool) {
        self.parts.reads_pages = may;
    }

    fn in_the_encyclopedia(
        &self,
        question: &str,
        searches: &[String],
        room: usize,
    ) -> Result<Vec<OnAPage>, Box<Reply>> {
        let site = self.site();
        let mut titles: Vec<String> = Vec::new();
        let mut each = Vec::new();
        for words in searches {
            let hits = web_page::patiently(
                &site,
                || {},
                || encyclopedia::search(&site, words, FOR_A_PAGE * 2),
            );
            match hits {
                Ok(hits) => each.push(looked_up::likeliest(&hits, question)),
                Err(_) if each.iter().any(|hits: &Vec<_>| !hits.is_empty()) => break,
                Err(trouble) => return Err(Box::new(self.no_encyclopedia(&trouble))),
            }
        }
        for place in 0..each.iter().map(Vec::len).max().unwrap_or(0) {
            for hit in each.iter().filter_map(|hits| hits.get(place)) {
                if !titles.contains(&hit.title) {
                    titles.push(hit.title.clone());
                }
            }
        }
        // Some only list what else has that name, so a few more are read.
        titles.truncate(OF_AN_ENCYCLOPEDIA + 2);
        let read = at_once(&titles, |title| {
            encyclopedia::read(&site, title, FOR_A_PAGE * 2)
                .ok()
                .flatten()
        });
        let words = carrying(question);
        let pages: Vec<Page> = read
            .into_iter()
            .flatten()
            .filter(|page| !page.only_lists_names())
            .take(OF_AN_ENCYCLOPEDIA)
            .collect();
        let each = room / pages.len().max(1);
        Ok(pages
            .into_iter()
            .map(|page| OnAPage {
                text: page.about(&words, each),
                title: page.title,
                address: page.address,
            })
            .collect())
    }

    /// Asked for in so many words, or let through with a press.
    pub(super) fn look_it_up(&mut self, wanted: &Wanted, progress: OnProgress) -> Reply {
        let question = wanted.question().to_string();
        let mut words = question.clone();
        // One more try with other words, and never a third one.
        for last in [false, true] {
            let brought = self.gather(&words, progress);
            if brought.pages.is_empty() {
                if let Some(trouble) = brought.trouble {
                    return trouble;
                }
                break;
            }
            match self.told_by(&question, &brought.pages, progress) {
                Told::Said(reply) => return *reply,
                Told::NotThere(other) => match other {
                    Some(other) if !last && self.may_go_out(&other, &question) => words = other,
                    _ => break,
                },
            }
        }
        self.found_nothing(&question)
    }

    /// "Search the web for the price of gold", for whoever brought a key.
    /// Without one the browser searches, as it did.
    pub(super) fn told_from_the_web(&mut self, words: &str, progress: OnProgress) -> Option<Reply> {
        if !self.searches_the_web() || stays_here(words, words, &self.their_words()) {
            return None;
        }
        let told = self.look_it_up(&Wanted::just(words), progress);
        let browser = ["google ", words].concat();
        let found = !told.from_where.is_empty();
        Some(told.choice_if(found, t!("web_search.in_the_browser"), browser))
    }

    /// The answer to one question out of these, and nothing else.
    fn told_by(&mut self, question: &str, pages: &[OnAPage], progress: OnProgress) -> Told {
        let now = chrono::Local::now().format("%B %-d, %Y").to_string();
        let read = as_read(question, pages, 0);
        let whole = Question {
            task: Task::Explain,
            messages: vec![
                LlmChatMessage::new("system", t!("from_pages.only_from_these")),
                LlmChatMessage::new("user", t!("from_pages.now", now = now, read = read)),
            ],
            max_tokens: Some(500),
            ..Question::with(Carries::OnlyTheirWords)
        };
        progress(Progress::Doing(t!("tools.looking_it_up").into()));
        let said = match self.brain.ask_once(&whole, false, &mut |_| {}) {
            Ok(said) => said,
            // Nobody is there to read it, so the first page speaks for itself.
            Err(_) => {
                let own = looked_up::in_its_own_words(&pages[0].text, &carrying(question));
                let first = &pages[..1];
                return Told::Said(Box::new(self.with_its_pages(
                    Reply::say(own),
                    question,
                    first,
                )));
            }
        };
        if let Some(other) = said.text.trim().strip_prefix("NOTHING") {
            let other = other.trim_matches([':', '.', ' ', '\n', '"']);
            return Told::NotThere((!other.is_empty()).then(|| other.to_string()));
        }
        let reply = Reply {
            source: said.source,
            took_ms: said.took_ms,
            ..Reply::say(said.text)
        };
        Told::Said(Box::new(self.with_its_pages(reply, question, pages)))
    }

    /// Takes the numbers out of an answer and puts the pages under it.
    pub(super) fn with_its_pages(
        &mut self,
        mut reply: Reply,
        question: &str,
        pages: &[OnAPage],
    ) -> Reply {
        let (says, mut from) = cited(&reply.text, pages.len());
        if from.is_empty() && !admits_it(&says) {
            // It forgot to say so, and the names and figures are on one of them.
            let there = |page: &OnAPage| {
                let all = [page.title.as_str(), &page.text].join(" ");
                has_something_new(&says, question) && is_said_in(&says, &all, question)
            };
            from.extend(pages.iter().position(there));
            // A word of its own is in it, like the month it is now. Then it's
            // the page that most of it stands on.
            if from.is_empty() {
                let share = |page: &OnAPage| {
                    let all = [page.title.as_str(), &page.text].join(" ");
                    looked_up::how_much_of_it(&says, &all, question)
                };
                let shares = pages.iter().map(share).enumerate();
                let most = shares
                    .filter(|(_, (on_it, all))| *on_it > 0 && on_it * 2 >= *all)
                    .max_by_key(|(at, (on_it, _))| (*on_it, std::cmp::Reverse(*at)));
                from.extend(most.map(|(at, _)| at));
            }
        }
        let read: Vec<&str> = pages
            .iter()
            .flat_map(|p| [p.title.as_str(), &p.text])
            .collect();
        reply.text = without_made_up_years(&says, &[&read.join(" "), " ", question].concat());
        let mut seen: Vec<String> = Vec::new();
        for page in from.iter().filter_map(|at| pages.get(*at)) {
            if !seen.contains(&page.address) {
                seen.push(page.address.clone());
                reply.from_where.push(page.as_a_line());
            }
        }
        if let Some(first) = from.first().and_then(|at| pages.get(*at)) {
            self.keep_what_was_read(question, &reply.text, first);
        }
        reply.for_anyone()
    }

    fn keep_what_was_read(&mut self, question: &str, answer: &str, page: &OnAPage) {
        // What a search of the web brought isn't kept, only that there was one:
        // tomorrow it's another answer.
        let of_the_encyclopedia = page.address.starts_with(&self.site());
        if self.is_private() {
            return;
        }
        self.keep_a_look(Kept {
            question: question.trim().to_string(),
            words: question.trim().to_string(),
            answer: match of_the_encyclopedia {
                true => answer.to_string(),
                false => String::new(),
            },
            title: page.title.clone(),
            address: page.address.clone(),
            at: chrono::Local::now().timestamp(),
        });
    }

    fn found_nothing(&self, question: &str) -> Reply {
        self.other_ways_to_look(question, Reply::sorry(t!("from_pages.no_good_answer")))
    }

    /// Two buttons that say what they do.
    fn other_ways_to_look(&self, question: &str, reply: Reply) -> Reply {
        let asked = question.trim_end_matches(['?', '.', ' ']);
        let reply = reply.choice(t!("from_pages.open_a_search"), ["google ", asked].concat());
        match self.settings.web.look_up != LookUp::Never && !self.searches_the_web() {
            true => reply.choice(t!("web_search.set_it_up"), "add a web search key"),
            false => reply,
        }
    }

    /// The answer of the one with the skills, with where it is from.
    pub(super) fn with_what_was_found(&mut self, reply: Reply, text: &str) -> Reply {
        let pages = std::mem::take(&mut self.on_pages);
        let in_vain = std::mem::take(&mut self.looked_in_vain);
        if !reply.ok || pages.is_empty() && !in_vain {
            return reply;
        }
        let mut reply = self.with_its_pages(reply, text, &pages);
        // Nobody found it, so whatever stands there now is only what somebody
        // remembers, and it says so.
        if pages.is_empty() && !says_it_isnt_there(&reply.text) {
            reply.text = [t!("from_pages.no_good_answer"), reply.text.as_str()].join(" ");
        }
        // What the pages had instead helps nobody.
        let first = super::claims::sentences(&reply.text).first().copied();
        if reply.from_where.is_empty() && !pages.is_empty() && first.is_some_and(says_it_isnt_there)
        {
            reply.text = t!("from_pages.no_good_answer").to_string();
        }
        match reply.from_where.is_empty() && reply.choices.is_empty() {
            true => self.other_ways_to_look(text, reply),
            false => reply,
        }
    }

    /// One look didn't bring it, and nobody tried other words yet. Or the
    /// first in a row isn't the biggest.
    pub(super) fn may_look_again(&self, answer: &str, used: &[Used]) -> Option<&'static str> {
        let looks = used.iter().filter(|one| one.name == LOOK).count();
        if looks == 1 && says_it_isnt_there(answer) {
            return Some(t!("from_pages.other_words"));
        }
        let asked = self.was_read.as_deref().unwrap_or_default();
        (looks > 0 && isnt_the_most(asked, answer)).then(|| t!("from_pages.not_the_most"))
    }

    /// An answer with names or figures in it that came out of nobody's page,
    /// where there is a web to look them up in. Whoever wrote it is told so
    /// once.
    pub(super) fn could_be_looked_up(
        &self,
        answer: &str,
        messages: &[LlmChatMessage],
    ) -> Option<&'static str> {
        if self.settings.web.look_up == LookUp::Never || self.about_himself {
            return None;
        }
        // "I couldn't find it", from somebody who never looked.
        if says_it_isnt_there(answer) {
            return Some(t!("from_pages.look_it_up_then"));
        }
        if !self.searches_the_web() || answer.len() > LONG || answer.contains("```") {
            return None;
        }
        let known: Vec<&str> = messages.iter().map(|m| m.content.as_str()).collect();
        has_something_new(answer, &known.join(" ")).then(|| t!("from_pages.is_that_so"))
    }
}

enum Told {
    Said(Box<Reply>),
    /// And what else could be searched for.
    NotThere(Option<String>),
}

/// All of them at the same time, each in its place.
fn at_once<T: Sync, R: Send>(all: &[T], get: impl Fn(&T) -> Option<R> + Sync) -> Vec<Option<R>> {
    std::thread::scope(|scope| {
        let get = &get;
        let each: Vec<_> = all
            .iter()
            .map(|one| scope.spawn(move || get(one)))
            .collect();
        each.into_iter()
            .map(|one| one.join().unwrap_or_default())
            .collect()
    })
}

/// What the search told of each page, and the first few read whole for the
/// parts that it left out.
fn read_them(
    question: &str,
    hits: &[Hit],
    room: usize,
    reads: &(impl Fn(&str) -> Option<String> + Sync),
) -> Vec<OnAPage> {
    let words = carrying(question);
    let few = &hits[..hits.len().min(READ_WHOLE)];
    let whole = at_once(few, |hit| reads(&hit.address));
    // Half of it for what the search chose, and half for the pages.
    let short = room / 2 / hits.len().max(1);
    let read = whole.iter().flatten().count();
    let long = room / 2 / read.max(1);
    let mut pages = Vec::new();
    for (at, hit) in hits.iter().enumerate() {
        let mut text = shorten(hit.about.trim(), short);
        if let Some(whole) = whole.get(at).and_then(Option::as_ref) {
            let page = Page {
                title: hit.title.clone(),
                text: whole.clone(),
                ..Page::default()
            };
            text.push('\n');
            text.push_str(&page.about(&words, long));
        }
        pages.push(OnAPage {
            title: hit.title.clone(),
            address: hit.address.clone(),
            text: text.trim().to_string(),
        });
    }
    pages.retain(|page| !page.text.is_empty());
    pages
}

/// Pages the way a model gets to read them, counted on from the last ones.
fn as_read(question: &str, pages: &[OnAPage], from: usize) -> String {
    let each: Vec<String> = pages
        .iter()
        .enumerate()
        .map(|(at, page)| {
            let number = (from + at + 1).to_string();
            let head = ["[", &number, "] ", &page.title, " (", &page.host(), ")"].concat();
            let order = in_order(&page.text);
            [head, page.text.clone(), order]
                .join("\n")
                .trim_end()
                .to_string()
        })
        .collect();
    t!(
        "from_pages.they_say",
        question = question,
        pages = each.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_year_that_nobody_gave_is_noticed() {
        let now = chrono::Datelike::year(&chrono::Local::now());
        let asks = "who won the cup in February 2019";
        assert_eq!(
            a_year_from_nowhere(asks, "who took it home last feb"),
            Some(2019)
        );
        assert_eq!(a_year_from_nowhere(asks, "the 2019 cup, who won"), None);
        let this = format!("who won the cup in {now}");
        assert_eq!(a_year_from_nowhere(&this, "who won"), None);
        assert_eq!(a_year_from_nowhere("a room for 4200 people", ""), None);
    }

    #[test]
    fn a_year_counts_from_today() {
        let on = |month, day| chrono::NaiveDate::from_ymd_opt(2030, month, day).unwrap();
        let cases = [
            (
                "who took it home last feb",
                on(12, 30),
                Some(When::In(2030)),
            ),
            ("who took it home last feb", on(1, 5), Some(When::In(2029))),
            (
                "how hot was it last december",
                on(12, 30),
                Some(When::In(2029)),
            ),
            ("who won this march", on(6, 1), Some(When::In(2030))),
            ("when is easter next yr", on(6, 1), Some(When::In(2031))),
            ("best album last year", on(6, 1), Some(When::In(2029))),
            ("did they win there last game", on(6, 1), Some(When::Lately)),
            ("who runs the city these days", on(6, 1), Some(When::Lately)),
            ("who was in charge when the wall fell", on(6, 1), None),
        ];
        for (typed, today, when) in cases {
            assert_eq!(when_they_mean(typed, today), when, "{typed}");
        }
        let asks = "who won the cup in February 2019";
        let with = |when| with_their_year(asks, 2019, &when);
        assert_eq!(with(When::In(2030)), "who won the cup in February 2030");
        assert_eq!(with(When::Lately), "who won the cup in February");
        assert_eq!(
            with_their_year("best cars of 2019, by sales", 2019, &When::Lately),
            "best cars by sales"
        );
    }

    #[test]
    fn nobody_says_twice_that_it_isnt_there() {
        for (says, is) in [
            ("I couldn't find a good answer.", true),
            ("I could not look that up right now.", true),
            ("I don't know who that is.", true),
            ("I think the Harbor Gulls won it.", false),
            ("You can't miss it, it's on Main Street.", false),
        ] {
            assert_eq!(says_it_isnt_there(says), is, "{says}");
        }
    }

    #[test]
    fn a_table_comes_with_its_columns_in_order() {
        let table = "Rank | Harbor | Boats, spring | Boats, 2023\n--- | --- | --- | ---\n\
                     1 | Oslo | 4.5K | 17.9K\n2 | Visby | 4.4K | 18.8K\n3 | Turku | 3.7K | 18.4K";
        let says = in_order(table);
        assert!(says.contains("Oslo 4.5K, Visby 4.4K, Turku 3.7K"), "{says}");
        assert!(
            says.contains("Visby 18.8K, Turku 18.4K, Oslo 17.9K"),
            "{says}"
        );
        assert_eq!(in_order("One | two\nand nothing | else"), "");
        assert_eq!(in_order("No table at all."), "");
    }

    #[test]
    fn the_most_has_nobody_above_it() {
        let asked = "wich harbor has the most boats";
        for (says, wrong) in [
            (
                "Oslo, with 17.9 million. Visby comes second with 18.8 million.",
                true,
            ),
            ("Visby, with 18.8 million, then Oslo with 17.9M.", false),
            ("Visby, with 18.8 million boats in 2023.", false),
            ("Visby has 2 million, which is $3 billion.", false),
        ] {
            assert_eq!(isnt_the_most(asked, says), wrong, "{says}");
        }
        assert!(!isnt_the_most(
            "how are they doing",
            "From 2 million to 3 million."
        ));
    }

    #[test]
    fn a_year_that_no_page_has_goes_out_of_an_answer() {
        let page = "Last weekend Ola Brandt ran it in 3:41.2. The old mark was from 1999.";
        for (says, left) in [
            (
                "It's 3:41.2, set by Ola Brandt in late 2024.",
                "It's 3:41.2, set by Ola Brandt.",
            ),
            (
                "It's 3:41.2, by Ola Brandt, on March 3, 2023, in Oslo.",
                "It's 3:41.2, by Ola Brandt, in Oslo.",
            ),
            (
                "The old one stood since 1999.",
                "The old one stood since 1999.",
            ),
            // Not a time that hangs on at the end.
            ("In 2024 Ola Brandt ran it.", "In 2024 Ola Brandt ran it."),
            (
                "It has 2024 seats.\nBuilt in 2011!",
                "It has 2024 seats.\nBuilt!",
            ),
        ] {
            assert_eq!(without_made_up_years(says, page), left, "{says}");
        }
        let now = chrono::Local::now().format("It was in %Y.").to_string();
        assert_eq!(without_made_up_years(&now, page), now);
    }

    #[test]
    fn numbers_of_pages_come_out_of_an_answer() {
        for (says, left, from) in [
            ("Vell makes the most [2].", "Vell makes the most.", &[1][..]),
            (
                "It's 42 [1][3], as of 2024 [1, 2]!",
                "It's 42, as of 2024!",
                &[0, 2, 1],
            ),
            ("It is 7 [1](https://a.org/b).", "It is 7.", &[0]),
            ("Tall \u{3010}2\u{3011} and old", "Tall and old", &[1]),
            ("So it is.\n\nSources: [1], [2]", "So it is.", &[0, 1]),
            // Not a page.
            ("a[0] and [note] and [9]", "a[0] and [note] and [9]", &[]),
        ] {
            assert_eq!(cited(says, 3), (left.to_string(), from.to_vec()), "{says}");
        }
    }

    #[test]
    fn nothing_of_theirs_goes_out() {
        let theirs = ["Rosa".to_string(), "Keller".to_string()];
        let stays = |q: &str, typed: &str| stays_here(q, typed, &theirs);
        for question in [
            "What is the name of my neighbour's band?",
            "What does Rosa Keller do?",
            "Who is Rosa's favorite singer?",
            "What stands in ~/Documents/plan.txt?",
            "What is plan.txt about?",
            "Who called from 5551234567?",
            "Who runs nas:8080?",
            "Who is ann@example.com?",
            "Where is 81.2.69.142?",
        ] {
            assert!(stays(question, question), "{question}");
        }
        for question in [
            "Which US state produces the most honey?",
            "Who sang \"My Way\"?",
            "What is new in Ubuntu 26.04.1?",
            "How many people live in Oslo in 2026?",
            "Is AC/DC on tour?",
            "How much is 1,000,000 yen in dollars?",
            "Who was Rosa Parks?",
            "What happened in Oslo at 10:30?",
        ] {
            assert!(!stays(question, question), "{question}");
        }
        // Only he brought that name into it.
        assert!(stays("Who was Rosa Parks?", "who was she"));
    }

    #[test]
    fn a_page_tells_more_than_the_search_did() {
        let hit = |title: &str, address: &str, about: &str| Hit {
            title: title.into(),
            address: address.into(),
            about: about.into(),
        };
        let hits = [
            hit(
                "Honey",
                "https://a.example/honey",
                "All about honey in Vell.",
            ),
            hit("Wells", "https://b.example/", "Wells of Vell."),
        ];
        let reads = |address: &str| {
            let filler = "Something else that stands on this page as well.\n".repeat(400);
            let page = [
                &filler,
                "Harbor county makes the most honey, 14 barrels.\n",
                &filler,
            ];
            address.contains("a.example").then(|| page.concat())
        };
        let pages = read_them("Which county makes the most honey?", &hits, 3000, &reads);
        assert_eq!(pages.len(), 2);
        assert!(pages[0].text.contains("14 barrels"), "{}", pages[0].text);
        assert!(pages[0].text.len() < 3000);
        assert_eq!(pages[1].text, "Wells of Vell.");
        let read = as_read("honey?", &pages, 2);
        assert!(
            read.contains("[3] Honey (a.example)\nAll about honey"),
            "{read}"
        );
    }

    #[test]
    fn something_new_is_a_name_or_a_figure() {
        let known = "which state makes the most honey";
        for says in [
            "California makes the most honey.",
            "It's Vell.",
            "They won 24 to 3.",
        ] {
            assert!(has_something_new(says, known), "{says}");
        }
        for says in ["Sure, that sounds good.", "The state makes the most honey."] {
            assert!(!has_something_new(says, known), "{says}");
        }
    }
}
