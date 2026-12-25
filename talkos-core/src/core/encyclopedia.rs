//! Pages of an encyclopedia on the internet, to read an answer from.
//!
//! Only the words to search for go there, and what comes back is text to
//! read: no page is opened, no script runs, and nothing in it is an order.
//! The site is Wikipedia. Any site that runs the same software can stand in
//! for it, so the address is given from outside.

use std::io::Read;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const SITE: &str = "https://en.wikipedia.org";
/// How the source is called when I speak of it.
pub const SOURCE: &str = "Wikipedia";
/// How a site is called when I speak of it.
pub fn name_of(site: &str) -> String {
    let url = reqwest::Url::parse(site).ok();
    // A copy on this computer is still the same encyclopedia.
    if url.as_ref().is_some_and(is_here) {
        return SOURCE.into();
    }
    let host = url
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| site.to_string());
    match host == "wikipedia.org" || host.ends_with(".wikipedia.org") {
        true => SOURCE.into(),
        false => host,
    }
}

/// Whether anything may be asked at this address: over a line nobody else
/// reads, or on this computer itself.
pub fn may_ask(site: &str) -> bool {
    reqwest::Url::parse(site).is_ok_and(|url| safe(&url))
}

fn safe(url: &reqwest::Url) -> bool {
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => is_here(url),
        _ => false,
    }
}

fn is_here(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        let host = host.trim_matches(['[', ']']);
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

/// More than any answer is long. Without an end, one could fill the memory.
const MOST_BYTES: u64 = 2 * 1024 * 1024;
/// As much of a page as a small model reads in a reasonable time.
const READ: usize = 24_000;
const HITS: usize = 5;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// No connection, or no answer.
    Unreachable(String),
    /// It answered, with something else than a page.
    Refused(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(why) | Self::Refused(why) => f.write_str(why),
        }
    }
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

#[derive(Deserialize)]
struct Answer {
    query: Option<Query>,
}

#[derive(Deserialize)]
struct Query {
    #[serde(default)]
    pages: Vec<Text>,
}

#[derive(Deserialize)]
struct Text {
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    missing: bool,
}

fn get(address: &str, query: &[(&str, &str)]) -> Result<String, Trouble> {
    let away = |e: reqwest::Error| Trouble::Unreachable(e.without_url().to_string());
    if !may_ask(address) {
        return Err(Trouble::Refused("the line there is open to others".into()));
    }
    // The words go to the site that was named, and to no other one.
    let stays = reqwest::redirect::Policy::custom(|next| {
        let same = next.previous().first().is_some_and(|first| {
            first.host_str() == next.url().host_str()
                && first.port_or_known_default() == next.url().port_or_known_default()
        });
        match same && safe(next.url()) && next.previous().len() < 5 {
            true => next.follow(),
            false => next.stop(),
        }
    });
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("TalkOS/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .redirect(stays)
        .build()
        .map_err(away)?;
    let answer = client.get(address).query(query).send().map_err(away)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(Trouble::Refused(format!("it answered {status}")));
    }
    let mut text = Vec::new();
    answer
        .take(MOST_BYTES + 1)
        .read_to_end(&mut text)
        .map_err(|e| Trouble::Unreachable(e.to_string()))?;
    if text.len() as u64 > MOST_BYTES {
        return Err(Trouble::Refused("it answered with too much".into()));
    }
    String::from_utf8(text).map_err(|e| Trouble::Refused(e.to_string()))
}

/// The pages that these words lead to, the likeliest first.
pub fn search(site: &str, words: &str) -> Result<Vec<Found>, Trouble> {
    let answer = get(
        &format!("{site}/w/rest.php/v1/search/page"),
        &[("q", words), ("limit", &HITS.to_string())],
    )?;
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

/// The text of a page, without pictures and tables.
pub fn read(site: &str, title: &str) -> Result<Option<Page>, Trouble> {
    let answer = get(
        &format!("{site}/w/api.php"),
        &[
            ("action", "query"),
            ("prop", "extracts"),
            ("explaintext", "1"),
            ("redirects", "1"),
            ("format", "json"),
            ("formatversion", "2"),
            ("titles", title),
        ],
    )?;
    let answer: Answer =
        serde_json::from_str(&answer).map_err(|e| Trouble::Refused(e.to_string()))?;
    let page = answer.query.and_then(|q| q.pages.into_iter().next());
    Ok(page
        .filter(|page| !page.missing && !page.extract.trim().is_empty())
        .map(|page| Page {
            address: address(site, &page.title),
            text: clean(&page.extract),
            title: line(&page.title),
        }))
}

/// Where a person can read it.
pub fn address(site: &str, title: &str) -> String {
    let mut out = format!("{site}/wiki/");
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

fn clean(text: &str) -> String {
    let mut out: String = text
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    if out.len() > READ {
        let mut end = READ;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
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
    /// with its beginning always first.
    pub fn about(&self, words: &[String], room: usize) -> String {
        let parts: Vec<&str> = self
            .text
            .split('\n')
            .map(str::trim)
            .filter(|part| part.len() > 30)
            .collect();
        let Some((first, rest)) = parts.split_first() else {
            return self.text.chars().take(room).collect();
        };
        let score = |part: &str| {
            let low = part.to_lowercase();
            words.iter().filter(|w| low.contains(w.as_str())).count()
        };
        let mut best: Vec<(usize, usize)> = rest
            .iter()
            .enumerate()
            .map(|(at, part)| (at, score(part)))
            .collect();
        best.sort_by_key(|(at, score)| (std::cmp::Reverse(*score), *at));
        let mut left = room.saturating_sub(first.len());
        let mut chosen: Vec<usize> = Vec::new();
        for (at, _) in best {
            if rest[at].len() < left {
                left -= rest[at].len() + 1;
                chosen.push(at);
            }
        }
        chosen.sort_unstable();
        let mut out: String = first.chars().take(room).collect();
        for at in chosen {
            out.push('\n');
            out.push_str(rest[at]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let open = search("http://en.wikipedia.org", "tin roofs");
        assert!(matches!(open, Err(Trouble::Refused(_))), "{open:?}");
    }

    /// Answers once with this, and says what was asked.
    fn answers(with: String) -> (String, std::thread::JoinHandle<String>) {
        use std::io::Write;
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
        let got = search(&site, "tin roofs");
        assert!(matches!(got, Err(Trouble::Refused(_))), "{got:?}");
        assert!(asked.join().unwrap().contains("tin"));
        assert!(other.accept().is_err(), "someone else was asked");
    }

    #[test]
    fn an_answer_has_an_end() {
        let body = "x".repeat(MOST_BYTES as usize + 10);
        let (site, asked) = answers(format!("HTTP/1.1 200 OK\r\n\r\n{body}"));
        let got = search(&site, "tin roofs");
        assert_eq!(
            got,
            Err(Trouble::Refused("it answered with too much".into()))
        );
        asked.join().unwrap();
    }
}
