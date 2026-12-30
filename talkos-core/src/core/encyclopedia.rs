//! Pages of an encyclopedia on the internet, to read an answer from.
//!
//! Only the words to search for go there, and what comes back is text to
//! read: no page is opened, no script runs, and nothing in it is an order.
//! The site is Wikipedia. Any site that runs the same software can stand in
//! for it, so the address is given from outside.

use super::encyclopedia_page;
use super::web_page::{self, Follow, MOST_BYTES};
pub use super::web_page::{may_ask, Trouble};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const SITE: &str = "https://en.wikipedia.org";
/// How the source is called when I speak of it.
pub const SOURCE: &str = "Wikipedia";
/// How a site is called when I speak of it.
pub fn name_of(site: &str) -> String {
    // A copy on this computer is still the same encyclopedia.
    if web_page::is_this_computer(site) {
        return SOURCE.into();
    }
    let host = web_page::host_of(site).unwrap_or_else(|| site.to_string());
    match host == "wikipedia.org" || host.ends_with(".wikipedia.org") {
        true => SOURCE.into(),
        false => host,
    }
}

const HITS: usize = 10;

/// A page that was found, before it is read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    /// "British indie band"
    pub about: String,
}

/// What a page says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub address: String,
    pub text: String,
}

#[derive(Deserialize)]
struct Hits {
    #[serde(default)]
    pages: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    title: String,
    #[serde(default)]
    description: Option<String>,
}

fn get(address: &str, query: &[(&str, &str)], within: Duration) -> Result<String, Trouble> {
    let got = web_page::get_within(address, query, Follow::SameSite, MOST_BYTES, within)?;
    String::from_utf8(got.bytes).map_err(|e| Trouble::Refused(e.to_string()))
}

/// The pages that these words lead to, the likeliest first.
pub fn search(site: &str, words: &str, within: Duration) -> Result<Vec<Found>, Trouble> {
    let answer = get(
        &format!("{site}/w/rest.php/v1/search/page"),
        &[("q", words), ("limit", &HITS.to_string())],
        within,
    )?;
    if let Some(trouble) = web_page::sorry_in(answer.as_bytes()) {
        return Err(trouble);
    }
    let hits: Hits = serde_json::from_str(&answer).map_err(|e| Trouble::Refused(e.to_string()))?;
    Ok(hits
        .pages
        .into_iter()
        .map(|hit| Found {
            title: line(&hit.title),
            about: line(&hit.description.unwrap_or_default()),
        })
        .filter(|found| !found.title.is_empty())
        .collect())
}

/// All of a page: its paragraphs, lists and tables. `None` when there is none
/// with that name.
pub fn read(site: &str, title: &str, within: Duration) -> Result<Option<Page>, Trouble> {
    let asked = named(title);
    let html = match get(
        &format!("{site}/w/rest.php/v1/page/{asked}/html"),
        &[],
        within,
    ) {
        Err(Trouble::Missing) => return Ok(None),
        other => other?,
    };
    let text = encyclopedia_page::words_of(&html);
    Ok((!text.trim().is_empty()).then(|| Page {
        address: address(site, title),
        title: line(title),
        text,
    }))
}

/// Where a person can read it.
pub fn address(site: &str, title: &str) -> String {
    format!("{site}/wiki/{}", named(title))
}

/// A title as a part of an address.
fn named(title: &str) -> String {
    let mut out = String::new();
    for byte in title.replace(' ', "_").bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'(' | b')' | b',' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// A name from outside is a name and nothing else.
fn line(said: &str) -> String {
    said.chars().filter(|c| !c.is_control()).take(160).collect()
}

impl Page {
    /// It only lists what else has that name.
    pub fn only_lists_names(&self) -> bool {
        let start: String = self
            .text
            .chars()
            .take(400)
            .collect::<String>()
            .to_lowercase();
        ["may refer to", "may also refer to", "can refer to"]
            .iter()
            .any(|sign| start.contains(sign))
    }

    /// The parts that have to do with a question, in the order of the page,
    /// with its beginning always first and most of what stands over the first
    /// heading, because that sums the page up. All of the page is looked through
    /// before anything is left out, because what is asked for may stand in a
    /// table far down.
    pub fn about(&self, words: &[String], room: usize) -> String {
        if self.text.len() <= room {
            return self.text.clone();
        }
        let parts = self.parts();
        // Its first real sentence, a short one only where no longer one
        // stands over the first heading.
        let sentence = |most: usize, on_top: bool| {
            parts
                .iter()
                .position(|p| p.text.len() > most && !p.row && (!on_top || p.under.is_empty()))
        };
        let Some(start) = sentence(60, true)
            .or_else(|| sentence(30, true))
            .or_else(|| sentence(60, false))
        else {
            return self.text.chars().take(room).collect();
        };
        let mut words: Vec<String> = words.iter().map(|w| root(w)).collect();
        // Who is it now stands there as who is it at present.
        let now = ["now", "current", "currently", "today", "still"];
        let is_now = words.iter().any(|w| now.iter().any(|n| root(n) == *w));
        if is_now {
            words.extend(["current", "incumbent", "present"].map(root));
            words.sort_unstable();
            words.dedup();
        }
        let found = |text: &str| -> Vec<bool> {
            let there = roots(text);
            words.iter().map(|w| there.contains(w)).collect()
        };
        let in_text: Vec<Vec<bool>> = parts.iter().map(|p| found(p.text)).collect();
        let in_head: Vec<Vec<bool>> = parts.iter().map(|p| found(p.under)).collect();
        // A word that is everywhere on the page tells no part from another.
        let weight: Vec<f32> = (0..words.len())
            .map(|w| {
                let with = in_text.iter().filter(|has| has[w]).count() as f32;
                (1.0 + parts.len() as f32 / (1.0 + with)).ln()
            })
            .collect();
        let score = |at: usize| -> f32 {
            (0..words.len())
                .map(|w| match (in_text[at][w], in_head[at][w]) {
                    (true, true) => weight[w] * 1.2,
                    (true, false) => weight[w],
                    (false, true) => weight[w] * 0.8,
                    _ => 0.0,
                })
                .sum()
        };
        let mut best: Vec<(usize, f32)> = (0..parts.len())
            .filter(|at| *at != start)
            .map(|at| (at, score(at)))
            .collect();
        // Who came last stands at the end of a list, who came first on top.
        let from_the_end = is_now
            || ["last", "latest", "newest", "recent"]
                .iter()
                .any(|w| words.iter().any(|said| *said == root(w)));
        best.sort_by(|(a, x), (b, y)| {
            let place = match from_the_end {
                true => b.cmp(a),
                false => a.cmp(b),
            };
            y.total_cmp(x).then(place)
        });
        let first = parts[start].text;
        let mut left = room.saturating_sub(first.len());
        let mut chosen: Vec<usize> = Vec::new();
        for at in start + 1..parts.len() {
            let long = parts[at].text.len() + 1;
            if parts[at].under != parts[start].under
                || parts[at].row
                || room.saturating_sub(left) + long > room / 2
            {
                break;
            }
            left -= long;
            chosen.push(at);
        }
        for (at, score) in best {
            if chosen.contains(&at) {
                continue;
            }
            let long = parts[at].text.len() + parts[at].under.len().min(80) / 4 + 1;
            if score > 0.0 && long < left {
                left -= long;
                chosen.push(at);
            }
        }
        chosen.sort_unstable();
        let mut out: String = first.chars().take(room).collect();
        let mut under = "";
        for at in chosen {
            let part = &parts[at];
            if part.under != under && !part.under.is_empty() {
                under = part.under;
                out.push_str("\n== ");
                out.push_str(under);
            }
            out.push('\n');
            out.push_str(part.text);
        }
        out
    }

    /// Pieces that can be read alone, each with the heading it stands under.
    fn parts(&self) -> Vec<Part<'_>> {
        let mut parts = Vec::new();
        let mut under = "";
        for line in self.text.split('\n').map(str::trim) {
            if let Some(head) = line.strip_prefix("== ") {
                under = head;
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let row = line.starts_with("- ") || line.contains(": ") && !line.ends_with('.');
            let mut rest = line;
            while rest.len() > PART {
                let mut cut = PART;
                while !rest.is_char_boundary(cut) {
                    cut -= 1;
                }
                let at = rest[..cut]
                    .rfind(". ")
                    .or_else(|| rest[..cut].rfind(' '))
                    .map_or(cut, |at| at + 1);
                parts.push(Part {
                    text: rest[..at].trim(),
                    under,
                    row,
                });
                rest = rest[at..].trim_start();
            }
            parts.push(Part {
                text: rest,
                under,
                row,
            });
        }
        parts
    }
}

/// As long as a paragraph that is easy to read.
const PART: usize = 700;

struct Part<'a> {
    text: &'a str,
    under: &'a str,
    /// Of a table or a list.
    row: bool,
}

/// "Mayors" and "mayor" are one word here, "released" and "release" too.
fn root(word: &str) -> String {
    let word = word.trim_end_matches("'s").to_lowercase();
    for (end, least) in [
        ("ies", 5),
        ("ing", 6),
        ("ed", 5),
        ("es", 5),
        ("s", 4),
        ("e", 4),
        ("y", 5),
    ] {
        if let Some(short) = word.strip_suffix(end) {
            if word.len() >= least && !short.ends_with('s') {
                return short.to_string();
            }
        }
    }
    word
}

fn roots(text: &str) -> std::collections::HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(root)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: std::time::Duration = std::time::Duration::from_secs(5);

    #[test]
    fn an_address_has_no_spaces_or_signs_in_it() {
        assert_eq!(
            address(SITE, "The Kite (band)"),
            "https://en.wikipedia.org/wiki/The_Kite_(band)"
        );
        assert_eq!(
            address("http://x", "Señor & co?"),
            "http://x/wiki/Se%C3%B1or_%26_co%3F"
        );
    }

    #[test]
    fn the_parts_about_the_question_are_read() {
        let page = Page {
            text: "The Kites are a band from a small town by the sea.\n\n\
                   They like tea and long walks, as they said in a paper once.\n\
                   == Albums ==\n\
                   Their first album, Low Wind, came out in 1994 on a small label.\n\
                   A long part about something else that nobody asked for here."
                .into(),
            ..Page::default()
        };
        let read = page.about(&["album".into(), "first".into()], 130);
        assert!(read.starts_with("The Kites are"), "{read}");
        assert!(
            read.contains("Low Wind") && !read.contains("nobody"),
            "{read}"
        );
        assert!(!page.only_lists_names());
    }

    #[test]
    fn a_site_is_called_by_its_own_name() {
        for (site, name) in [
            (SITE, SOURCE),
            ("https://de.wikipedia.org", SOURCE),
            ("http://127.0.0.1:8080", SOURCE),
            ("https://notwikipedia.org", "notwikipedia.org"),
            (
                "https://wikipedia.org.example.com",
                "wikipedia.org.example.com",
            ),
            ("https://127.example.com", "127.example.com"),
            ("https://wikipedia.org@example.com/", "example.com"),
        ] {
            assert_eq!(name_of(site), name, "{site}");
        }
    }

    #[test]
    fn nothing_goes_over_an_open_line() {
        for (site, may) in [
            (SITE, true),
            ("http://127.0.0.1:9", true),
            ("http://[::1]:9", true),
            ("http://localhost:9", true),
            ("http://en.wikipedia.org", false),
            ("http://127.example.com", false),
            ("httpfoo", false),
            ("file:///etc/passwd", false),
        ] {
            assert_eq!(may_ask(site), may, "{site}");
        }
        let open = search("http://en.wikipedia.org", "tin roofs", SOON);
        assert!(matches!(open, Err(Trouble::Refused(_))), "{open:?}");
    }

    /// Answers once with this, and says what was asked.
    fn answers(with: String) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://{}", door.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut line, _) = door.accept().unwrap();
            let mut asked = [0; 2048];
            let n = line.read(&mut asked).unwrap();
            // It may hang up before it has heard everything.
            let _ = line.write_all(with.as_bytes());
            String::from_utf8_lossy(&asked[..n]).into_owned()
        });
        (site, asked)
    }

    #[test]
    fn the_words_stay_with_the_site_that_was_named() {
        // Another port is somebody else.
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        other.set_nonblocking(true).unwrap();
        let place = other.local_addr().unwrap();
        let (site, asked) = answers(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://{place}/?q=tin+roofs\r\nContent-Length: 0\r\n\r\n"
        ));
        let got = search(&site, "tin roofs", SOON);
        assert!(matches!(got, Err(Trouble::Refused(_))), "{got:?}");
        assert!(asked.join().unwrap().contains("tin"));
        assert!(other.accept().is_err(), "someone else was asked");
    }

    #[test]
    fn an_answer_has_an_end() {
        let body = "x".repeat(MOST_BYTES as usize + 10);
        let (site, asked) = answers(format!("HTTP/1.1 200 OK\r\n\r\n{body}"));
        let got = search(&site, "tin roofs", SOON);
        assert_eq!(
            got,
            Err(Trouble::Refused("it answered with too much".into()))
        );
        asked.join().unwrap();
    }
}
