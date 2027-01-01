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
use super::goes_on_from;
use super::looked_up::{self, admits_it, carrying, is_said_in, Kept, Wanted};
use super::read_page;
use super::reply::{FromWhere, Progress, Reply};
use super::reserved::Stays;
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

/// Where today is in a table with a day in each row, like games or dates of a
/// tour: the last row that is over and the first one that isn't yet. Which of
/// them somebody asks for is not for code to say.
///
/// Only with this year on the page, since an old table has the same days.
fn around_today(title: &str, text: &str, today: chrono::NaiveDate) -> String {
    let day_in = |row: &str| -> Option<chrono::NaiveDate> {
        row.split('|').find_map(|cell| {
            let of_month = |word: &str| -> Option<chrono::NaiveDate> {
                let mut parts = word.split('/');
                let month = parts.next()?.parse().ok()?;
                let day = parts.next()?.parse().ok()?;
                match parts.next().map(str::parse::<i32>) {
                    Some(Ok(year)) if year > 1000 => {
                        chrono::NaiveDate::from_ymd_opt(year, month, day)
                    }
                    Some(_) => None,
                    None => super::goes_on_from::nearest(month, day, today),
                }
            };
            let by_figures = cell.split_whitespace().find_map(of_month);
            let by_name = || super::goes_on_from::days_in(cell, today).pop();
            by_figures.or_else(by_name)
        })
    };
    let year = chrono::Datelike::year(&today);
    if !years_in(title).contains(&year) && !years_in(text).contains(&year) {
        return String::new();
    }
    let rows = text.lines().filter(|line| line.matches('|').count() >= 2);
    let rows = rows.filter_map(|row| Some((day_in(row)?, row.trim())));
    let rows: Vec<(chrono::NaiveDate, &str)> = rows.collect();
    let over = || rows.iter().filter(|(day, _)| *day < today);
    let last = over().max_by_key(|(day, _)| *day);
    // "And the one before that?" is what people ask next.
    let earlier = over().filter(|(day, _)| last.is_some_and(|(last, _)| day < last));
    let before = earlier.max_by_key(|(day, _)| *day);
    let ahead = rows.iter().filter(|(day, _)| *day >= today);
    let next = ahead.min_by_key(|(day, _)| *day);
    match (last, next) {
        (Some((_, last)), Some((_, next))) if rows.len() >= 3 => {
            let around = t!("from_pages.around_today", last = last, next = next);
            match before {
                Some((_, row)) => format!("{around} {}", t!("from_pages.and_before", row = row)),
                None => around,
            }
        }
        _ => String::new(),
    }
}

/// A year in a question that goes out, and that neither they nor the calendar
/// gave.
fn a_year_from_nowhere(question: &str, known: &str) -> Option<i32> {
    let now = chrono::Datelike::year(&chrono::Local::now());
    let known = years_in(known);
    let strange = |year: &i32| !(now - 1..=now + 1).contains(year) && !known.contains(year);
    years_in(question).into_iter().find(strange)
}

/// All years that a text names.
pub(super) fn years_in(text: &str) -> Vec<i32> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let years = words
        .filter(|word| word.len() == 4)
        .filter_map(|word| word.parse().ok());
    years.filter(|year| (1500..2200).contains(year)).collect()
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

/// A year in an answer that stands on no page: small models add one where a
/// page only says last week.
fn a_year_of_its_own(says: &str, read: &str) -> Option<i32> {
    let mut there = years_in(read);
    there.push(chrono::Datelike::year(&chrono::Local::now()));
    // "2024 seats" is no year, so only what a page could have said counts.
    let mut said = years_in(says).into_iter();
    said.find(|year| !there.contains(year))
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

/// The pages in what a look handed back, with their numbers.
fn read_again(result: &str, known: &[&FromWhere]) -> Vec<(usize, OnAPage)> {
    let mut all: Vec<(usize, OnAPage)> = Vec::new();
    for line in result.lines() {
        let head = line.strip_prefix('[').and_then(|rest| {
            let (number, name) = rest.split_once("] ")?;
            let number: usize = number.parse().ok().filter(|n| (1..=999).contains(n))?;
            let is_it = |page: &&&FromWhere| {
                name.strip_prefix(page.title.as_str())
                    .is_some_and(|host| host == [" (", &page.host, ")"].concat())
            };
            Some((number, known.iter().find(is_it)?))
        });
        match (head, all.last_mut()) {
            (Some((number, page)), _) => all.push((
                number,
                OnAPage {
                    title: page.title.clone(),
                    address: page.address.clone(),
                    text: String::new(),
                },
            )),
            (None, Some((_, page))) => {
                page.text.push_str(line);
                page.text.push('\n');
            }
            (None, None) => {}
        }
    }
    all
}

/// A figure as it stands in a text, and what it is worth.
struct Figure {
    said: String,
    worth: f64,
    /// Digits behind the point.
    digits: i32,
    /// One half of "24-20", which belongs to two names at once.
    is_half: bool,
}

/// Amounts, scores and shares. Not the years, days and places in a row, which
/// are said in many ways.
fn amounts(text: &str) -> Vec<Figure> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '|')
        .collect();
    let is_month = |word: Option<&&str>| {
        word.is_some_and(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            word.len() > 2 && word.parse::<chrono::Month>().is_ok()
        })
    };
    let mut all = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let beside_a_month =
            is_month(at.checked_sub(1).and_then(|at| words.get(at))) || is_month(words.get(at + 1));
        // "24-20" is two of them.
        for part in word.split(['-', '\u{2013}', '/', ':']) {
            let bare = part.trim_matches(|c: char| !c.is_alphanumeric());
            let end = bare.find(|c: char| !(c.is_ascii_digit() || [',', '.'].contains(&c)));
            let (number, unit) = bare.split_at(end.unwrap_or(bare.len()));
            let Ok(worth) = number.replace(',', "").parse::<f64>() else {
                continue;
            };
            let is_plain = unit.is_empty() && !number.contains(['.', ',']);
            let a_year = is_plain && (1500.0..2200.0).contains(&worth);
            let a_place = ["st", "nd", "rd", "th"].contains(&unit);
            let small = is_plain && worth < 10.0 && !part.contains(['$', '%']) && part == *word;
            if a_year || a_place || small || is_plain && beside_a_month {
                continue;
            }
            let digits = number.split_once('.').map_or(0, |(_, after)| after.len());
            all.push(Figure {
                said: bare.to_string(),
                worth,
                digits: digits.min(6) as i32,
                is_half: part.len() < word.len(),
            });
        }
    }
    all
}

/// Whether the one figure is the other, said shorter or in other units:
/// "18.8 million", "18,772,000", "over 18 million".
fn is_the_same(said: &Figure, there: &Figure) -> bool {
    let round = 10f64.powi(said.digits);
    (-3..=3).any(|thousands| {
        let worth = there.worth * 1000f64.powi(thousands);
        let near = (worth - said.worth).abs() <= worth.abs() * 0.005;
        let shorter = [worth.floor(), worth.ceil()];
        near || said.digits == 0 && shorter.contains(&said.worth)
            || ((worth * round).round() - said.worth * round).abs() < 1e-6
    })
}

/// The names in a text, in small letters: "Utah", "Pale".
fn names_in(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words
        .filter(|w| w.starts_with(char::is_uppercase) && w.chars().count() > 2)
        .map(str::to_lowercase)
        .filter(|w| !super::stays_here::is_an_ordinary_word(w))
        .collect()
}

/// In a list the figure belongs to the name before it: "Ohio 14.2 million,
/// Iowa 13.4 million". Whether this one stands there with other names only.
/// Where a page isn't a list, nobody can tell, and it isn't said.
fn is_of_another<'a>(
    figure: &Figure,
    claim: &str,
    asked: &str,
    pages: impl Iterator<Item = &'a str>,
) -> bool {
    const BETWEEN: [&str; 8] = ["with", "had", "has", "at", "about", "of", "by", "made"];
    let about: Vec<String> = [names_in(claim), names_in(asked)].concat();
    if about.is_empty() || figure.is_half {
        return false;
    }
    let is_it = |word: &str| amounts(word).iter().any(|one| is_the_same(figure, one));
    let mut with_others = false;
    for line in pages.flat_map(str::lines) {
        let words: Vec<&str> = line.split_whitespace().collect();
        for at in (0..words.len()).filter(|at| is_it(words[*at])) {
            let owners = match line.contains("; ") {
                // A row of a table is about whatever stands in it.
                true => names_in(line),
                false => {
                    let before = words[..at].iter().rev();
                    let next = before.take(3).find(|word| {
                        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
                        !bare.is_empty() && !BETWEEN.contains(&bare)
                    });
                    next.map(|word| names_in(word)).unwrap_or_default()
                }
            };
            if owners.is_empty() || owners.iter().any(|one| about.contains(one)) {
                return false;
            }
            with_others = true;
        }
    }
    with_others
}

/// Figures in an answer that aren't on the page named for them, each with the
/// place of that page.
fn figures_off(answer: &str, pages: &[OnAPage], asked: &str) -> Vec<(String, usize)> {
    let theirs = amounts(asked);
    let mut off = Vec::new();
    let mut rest = answer;
    while let Some(at) = rest.find('[') {
        let claim = &rest[..at];
        let run = &rest[at..];
        // "[1][3]" and "[1, 3]" are for the same words.
        let end = run
            .find(|c: char| !(c.is_ascii_digit() || "[], ".contains(c)))
            .unwrap_or(run.len());
        let (_, named) = cited(&run[..end], pages.len());
        rest = &run[end.max(1)..];
        // What stands before the sentence is somebody else's.
        let claim = super::claims::sentences(claim)
            .last()
            .copied()
            .unwrap_or(claim);
        let named: Vec<usize> = named
            .into_iter()
            .filter(|at| pages.get(*at).is_some_and(|page| !page.text.is_empty()))
            .collect();
        if named.is_empty() {
            continue;
        }
        let there: Vec<Figure> = named
            .iter()
            .flat_map(|at| {
                let page = &pages[*at];
                amounts(&[page.title.as_str(), &page.text].join(" "))
            })
            .chain(amounts(asked))
            .collect();
        for figure in amounts(claim) {
            let is_theirs = theirs.iter().any(|one| one.said == figure.said);
            let is_there = there.iter().any(|one| is_the_same(&figure, one));
            let of_another = || {
                let texts = named.iter().map(|at| pages[*at].text.as_str());
                is_of_another(&figure, claim, asked, texts)
            };
            if !is_theirs && (!is_there || of_another()) {
                off.extend(named.iter().map(|at| (figure.said.clone(), *at)));
            }
        }
    }
    off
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
pub(super) fn has_something_new(answer: &str, known: &str) -> bool {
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
        let last = self.last_looked_up().unwrap_or_default();
        // "And the year before": a year that nobody said, and still theirs.
        let beside: Vec<i32> = years_in(&last)
            .iter()
            .flat_map(|y| [y - 1, y + 1])
            .collect();
        let beside: Vec<String> = beside.iter().map(i32::to_string).collect();
        let known: Vec<&str> = chat
            .chain([typed.as_str()])
            .chain(beside.iter().map(String::as_str))
            .collect();
        let known = known.join("\n");
        let today = chrono::Local::now().date_naive();
        // Whoever searches doesn't know this chat.
        let is_loose = goes_on_from::points_at_nothing(&question);
        if is_loose && !std::mem::replace(&mut self.told_of_that, true) {
            return Err(t!("from_pages.write_it_out").to_string());
        }
        if let Some(year) = a_year_from_nowhere(&question, &known) {
            if !std::mem::replace(&mut self.told_of_a_year, true) {
                let now = today.format("%B %-d, %Y").to_string();
                let theirs = match when_they_mean(&typed, today) {
                    Some(When::In(year)) => t!("from_pages.they_mean", year = year),
                    Some(When::Lately) => t!("from_pages.they_mean_now").to_string(),
                    None => String::new(),
                };
                let says = t!("from_pages.whose_year", year = year, now = now);
                return Err([says, theirs].concat());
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
        // The numbers go on from those of earlier looks, so that one number is
        // one page in the whole chat.
        let first = self.pages_before.len() + self.on_pages.len();
        let mut facts = as_read(&question, &brought.pages, first);
        facts.push_str(t!("from_pages.how_to_use"));
        if let Some(why) = trouble {
            facts.push_str(&t!("from_pages.also", why = why));
        }
        let read = brought.pages.iter().map(OnAPage::as_a_line).collect();
        self.on_pages.extend(brought.pages);
        Ok(Found {
            read,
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
        let room = match true {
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
            let got =
                web_page::get_within(address, &[], Follow::OnlyOutThere, MOST_BYTES, FOR_A_PAGE);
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
                    0,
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
        Told::Said(Box::new(self.with_its_pages(reply, question, pages, 0)))
    }

    /// Takes the numbers out of an answer and puts the pages under it. Those
    /// before `new` are from earlier looks, and only count when they're named.
    pub(super) fn with_its_pages(
        &mut self,
        mut reply: Reply,
        question: &str,
        pages: &[OnAPage],
        new: usize,
    ) -> Reply {
        let (says, mut from) = self.cited_and_there(&reply.text, pages);
        if from.is_empty() && !admits_it(&says) {
            // It forgot to say so, and the names and figures are on one of them.
            let there = |page: &OnAPage| {
                let all = [page.title.as_str(), &page.text].join(" ");
                has_something_new(&says, question) && is_said_in(&says, &all, question)
            };
            let found = pages.iter().skip(new).position(there);
            from.extend(found.map(|at| at + new));
            // A word of its own is in it, like the month it is now. Then it's
            // the page that most of it stands on.
            if from.is_empty() {
                let share = |page: &OnAPage| {
                    let all = [page.title.as_str(), &page.text].join(" ");
                    looked_up::how_much_of_it(&says, &all, question)
                };
                let shares = pages.iter().map(share).enumerate().skip(new);
                let most = shares
                    .filter(|(_, (on_it, all))| *on_it > 0 && on_it * 2 >= *all)
                    .max_by_key(|(at, (on_it, _))| (*on_it, std::cmp::Reverse(*at)));
                from.extend(most.map(|(at, _)| at));
            }
        }
        reply.text = says;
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

    /// The pages that an answer names, without one that doesn't have the
    /// figures that it is named for.
    fn cited_and_there(&self, text: &str, pages: &[OnAPage]) -> (String, Vec<usize>) {
        // A number that no page has isn't shown to anybody either.
        const FOR_A_PAGE_AT_MOST: usize = 99;
        let (says, mut from) = cited(text, pages.len().max(FOR_A_PAGE_AT_MOST));
        let off = figures_off(text, pages, self.was_read.as_deref().unwrap_or_default());
        from.retain(|at| {
            let is_there = pages.get(*at).is_some_and(|page| !page.address.is_empty());
            is_there && !off.iter().any(|(_, number)| number == at)
        });
        (says, from)
    }

    /// All pages that were read in this chat so far, each at the place of its
    /// number. What isn't known any more leaves an empty place.
    pub(super) fn looked_up_here(&self) -> Vec<OnAPage> {
        let mut all: Vec<OnAPage> = Vec::new();
        for turn in &self.turns {
            for used in turn.things.used.iter().filter(|used| used.name == LOOK) {
                let known = used.pages.iter().chain(&turn.things.from_where);
                let known: Vec<&FromWhere> = known.collect();
                for (number, page) in read_again(&used.result, &known) {
                    if all.len() < number {
                        all.resize(number, OnAPage::default());
                    }
                    all[number - 1] = page;
                }
            }
        }
        all
    }

    /// Which page the last answer stood on, while the talk is still about it.
    /// "That list" is the one on it, and no mix of all that was found.
    pub(super) fn the_page_from_before(&self) -> Option<String> {
        const STILL_THE_SAME_TALK: usize = 6;
        // A page that had to make room isn't there any more.
        let reads = self.who_reads();
        let near = self.turns.iter().rev().take(STILL_THE_SAME_TALK);
        let shown = near
            .filter(|turn| turn.kept.of(reads) == Stays::Whole)
            .filter_map(|turn| turn.things.from_where.first())
            .next()?;
        let pages = &self.pages_before;
        let at = pages
            .iter()
            .rposition(|page| page.address == shown.address)?;
        let when = self.last_looked_up().unwrap_or_default();
        let when = goes_on_from::when_it_was(&when, chrono::Local::now().date_naive());
        let when = when.map_or_else(String::new, |day| t!("from_pages.it_was_about", day = day));
        let says = t!("from_pages.still_there", number = at + 1, host = shown.host);
        Some([says, when, "\n".into()].concat())
    }

    /// Nobody looked anything up for this answer. When it stands on a page from
    /// before, that page is under it as it was the first time.
    fn on_a_page_from_before(
        &mut self,
        mut reply: Reply,
        question: &str,
        before: &[OnAPage],
    ) -> Reply {
        // In code such a bracket means something else.
        if before.is_empty() || reply.text.contains("```") {
            return reply;
        }
        let (says, mut from) = self.cited_and_there(&reply.text, before);
        if from.is_empty() && !admits_it(&says) {
            let there = |page: &OnAPage| {
                let all = [page.title.as_str(), &page.text].join(" ");
                !page.address.is_empty()
                    && has_something_new(&says, question)
                    && is_said_in(&says, &all, question)
            };
            from.extend(before.iter().rposition(there));
        }
        reply.text = says;
        for page in from.iter().filter_map(|at| before.get(*at)) {
            if reply
                .from_where
                .iter()
                .all(|one| one.address != page.address)
            {
                reply.from_where.push(page.as_a_line());
            }
        }
        reply
    }

    /// A figure that isn't on the page that the answer names for it. Whoever
    /// wrote it is told so once.
    pub(super) fn isnt_on_its_page(&self, answer: &str) -> Option<String> {
        let all = self.pages_before.iter().chain(&self.on_pages);
        let all: Vec<OnAPage> = all.cloned().collect();
        let asked = self.was_read.as_deref().unwrap_or_default();
        let off = figures_off(answer, &all, asked);
        if let Some((figure, at)) = off.first() {
            return Some(t!("from_pages.not_on_it", figure = figure, number = at + 1));
        }
        if self.on_pages.is_empty() {
            return None;
        }
        let read = all.iter().flat_map(|p| [p.title.as_str(), &p.text]);
        let read: Vec<&str> = read.chain([asked]).collect();
        let year = a_year_of_its_own(answer, &read.join(" "))?;
        Some(t!("from_pages.no_page_has_it", year = year))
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
        let before = std::mem::take(&mut self.pages_before);
        let in_vain = std::mem::take(&mut self.looked_in_vain);
        if !reply.ok {
            return reply;
        }
        if pages.is_empty() && !in_vain {
            return self.on_a_page_from_before(reply, text, &before);
        }
        let new = before.len();
        let all: Vec<OnAPage> = before.into_iter().chain(pages.iter().cloned()).collect();
        let mut reply = self.with_its_pages(reply, text, &all, new);
        // Nobody found it, so whatever stands there now is only what somebody
        // remembers, and it says so.
        if pages.is_empty() && !says_it_isnt_there(&reply.text) {
            reply.text = [t!("from_pages.no_good_answer"), reply.text.as_str()].join(" ");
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
        // The number of a page is no figure.
        let (answer, _) = cited(answer, usize::MAX);
        has_something_new(&answer, &known.join(" ")).then(|| t!("from_pages.is_that_so"))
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
            let today = chrono::Local::now().date_naive();
            let around = around_today(&page.title, &page.text, today);
            let under = [order, around].join("\n");
            [&head, &page.text, under.trim()]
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
    fn a_table_of_days_says_where_today_is() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let rows = "Date | Opponent | Result\nSun 12/13 | @ Terns | W, 24-22\n\
                    Fri 12/25 | Herons | L, 24-20\nSun 1/3 | @ Gulls | 8:20 PM\n\
                    Sun 1/10 | Kites |";
        let says = around_today("Puffins 2026 schedule", rows, today);
        assert!(says.contains("Herons | L, 24-20"), "{says}");
        assert!(says.contains("Gulls") && !says.contains("Kites"), "{says}");
        assert!(says.contains("before the last one: Sun 12/13"), "{says}");
        assert_eq!(around_today("Puffins 2019 schedule", rows, today), "");
        let by_name = "Tour 2026\nDec 5 | Oslo | sold out\nDec 28 | Visby | sold out\n\
                       Jan 9 | Turku | tickets";
        let says = around_today("The tour", by_name, today);
        assert!(says.contains("Visby") && says.contains("Turku"), "{says}");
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
    fn a_year_that_no_page_has_is_noticed() {
        let page = "Last weekend Ola Brandt ran it in 3:41.2. The old mark was from 1999.";
        let of_its_own = |says: &str| a_year_of_its_own(says, page);
        assert_eq!(of_its_own("It's 3:41.2, set in late 2024."), Some(2024));
        assert_eq!(of_its_own("The old one stood since 1999."), None);
        let now = chrono::Local::now().format("It was in %Y.").to_string();
        assert_eq!(of_its_own(&now), None);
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
