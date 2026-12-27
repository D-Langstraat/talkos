//! Pictures that anyone may use, from a site that collects them.
//!
//! The site is Wikimedia Commons, and Openverse where that has none or too much
//! to do. Only the words to search for go there. What comes back is a list of
//! pictures, each with who made it and what may be done with it, and one of
//! them is fetched. Openverse finds pictures on many other sites and hands them
//! on itself, so none of those is ever asked.

use serde::Deserialize;
use std::collections::BTreeMap;

use super::web_page::{self, Follow, Trouble, MOST_BYTES};

use crate::t;

pub const SITE: &str = "https://commons.wikimedia.org";
/// Looks through the free pictures of many sites. 20 at a time is the most that
/// it gives to someone without an account.
pub const SECOND_SITE: &str = "https://api.openverse.org";
const SECOND_HITS: &str = "20";

/// Whose list a picture is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Commons,
    Openverse,
}

impl From {
    pub fn name(self) -> &'static str {
        match self {
            From::Commons => t!("get_picture.source"),
            From::Openverse => t!("get_picture.second_source"),
        }
    }
}
const HITS: &str = "30";
/// As wide as most screens, and one of the sizes that the site keeps ready.
const WIDE: &str = "1920";
/// Smaller ones look poor on a screen.
const LEAST: u32 = 900;
const MOST_PICTURE: u64 = 40 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// "Grass field near Oslo"
    pub title: String,
    /// The page that a person can look at.
    pub page: String,
    file: String,
    pub by: String,
    /// "CC BY-SA 4.0"
    pub terms: String,
    pub from: From,
    wide: u32,
    high: u32,
    /// What people who look after the site say it shows: "Red houses in Norway".
    shows: Vec<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    query: Query,
}

#[derive(Default, Deserialize)]
struct Query {
    #[serde(default)]
    pages: BTreeMap<String, One>,
}

#[derive(Deserialize)]
struct One {
    title: String,
    #[serde(default)]
    index: u32,
    #[serde(default)]
    imageinfo: Vec<Info>,
}

#[derive(Deserialize)]
struct Info {
    #[serde(default)]
    url: String,
    #[serde(default)]
    thumburl: String,
    #[serde(default)]
    descriptionurl: String,
    #[serde(default)]
    mime: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    extmetadata: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Value {
    #[serde(default)]
    value: serde_json::Value,
}

/// What a search gave. `left_out` says what else came and why it can't be used.
#[derive(Debug, Clone, Default)]
pub struct Gave {
    pub pictures: Vec<Picture>,
    pub left_out: BTreeMap<&'static str, usize>,
}

/// Pictures of this, the fitting ones first. When all the words together lead
/// to nothing, those that have one of them.
pub fn search(site: &str, words: &str) -> Result<Gave, Trouble> {
    let gave = search_for(site, words, words)?;
    let each: Vec<&str> = words.split_whitespace().collect();
    if !gave.pictures.is_empty() || each.len() < 2 {
        return Ok(gave);
    }
    let any = search_for(site, &each.join(" OR "), words)?;
    let mut left_out = gave.left_out;
    for (why, count) in any.left_out {
        *left_out.entry(why).or_default() += count;
    }
    Ok(Gave {
        pictures: any.pictures,
        left_out,
    })
}

/// The best of both sites on top.
pub fn together(one: Gave, other: Gave, words: &str) -> Gave {
    let mut gave = one;
    gave.pictures.extend(other.pictures);
    sort(&mut gave.pictures, words);
    for (why, count) in other.left_out {
        *gave.left_out.entry(why).or_default() += count;
    }
    gave
}

/// Whether the first one is likely what they asked for.
pub fn is_good(gave: &Gave, words: &str) -> bool {
    let first = gave.pictures.first();
    first.is_some_and(|picture| fits(&picture.title, &picture.shows, words) >= GOOD)
}

fn sort(all: &mut [Picture], words: &str) {
    all.sort_by_key(|p| {
        let fits = fits(&p.title, &p.shows, words);
        (std::cmp::Reverse(fits), p.high > p.wide)
    });
}

/// The thing itself is on it, by its name or by what others say.
const GOOD: i32 = 6;
/// Here the place begins, or what else is there: "a tulip at the red house".
const THEN: &[&str] = &[
    "in", "at", "on", "near", "of", "from", "by", "with", "beside", "under", "over", "behind",
    "along", "above", "to", "for", "and", "during", "seen",
];

/// How well a picture fits. What it is a picture of counts most: "house" in
/// "a red house by a lake" is the thing, and in "tulip at Myddelton House" it's
/// a part of the name of a place.
fn fits(title: &str, shows: &[String], words: &str) -> i32 {
    let asked = plain_words(words);
    let small = ["a", "an", "the", "some"];
    let asked: Vec<&String> = asked
        .iter()
        .filter(|w| !small.contains(&w.as_str()))
        .collect();
    let end = asked.iter().position(|w| THEN.contains(&w.as_str()));
    let thing = &asked[..end.filter(|end| *end > 0).unwrap_or(asked.len())];
    let Some(head) = thing.last() else {
        return 0;
    };
    let mut score = 0;
    let said = Said::read(title);
    // The thing, with all that was said about it right beside it.
    if said.has_in_a_row(thing) {
        score += 4;
    }
    if said.subject().is_some_and(|w| w == *head) {
        score += 4;
    } else if said.is_only_in_a_name(head) {
        score -= 4;
    }
    let mut best = 0;
    for one in shows {
        let one = Said::read(one);
        let about_it = one.subject().is_some_and(|w| w == *head) && !one.is_only_in_a_name(head);
        best = best.max(match (about_it, one.has_in_a_row(thing)) {
            (true, true) => 6,
            (true, false) => 3,
            _ => 0,
        });
    }
    score += best;
    let everywhere: Vec<String> = shows.iter().flat_map(|one| plain_words(one)).collect();
    let in_title = plain_words(title);
    for word in asked.iter().filter(|w| !THEN.contains(&w.as_str())) {
        score += match (in_title.contains(word), everywhere.contains(word)) {
            (true, _) => 2,
            (_, true) => 1,
            _ => -2,
        };
    }
    score
}

/// A title, word by word.
struct Said {
    /// As it is compared, whether it begins with a capital, and whether it is
    /// one of many: "houses".
    words: Vec<(String, bool, bool)>,
    /// "Red House In The Snow" says nothing with its capitals.
    all_capital: bool,
}

impl Said {
    fn read(text: &str) -> Self {
        // What comes after a comma is where, or a number.
        let words: Vec<(String, bool, bool)> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| {
                let low = w.to_lowercase();
                let root = root(&low);
                let many = root != low;
                (root, w.starts_with(char::is_uppercase), many)
            })
            .collect();
        let long = |w: &&(String, bool, bool)| !THEN.contains(&w.0.as_str()) && w.0 != "the";
        let all_capital = words.len() > 1 && words.iter().filter(long).all(|(_, big, _)| *big);
        Self { words, all_capital }
    }

    /// The last word before the place begins: "red wooden houses in Bergen".
    fn subject(&self) -> Option<&String> {
        let end = self
            .words
            .iter()
            .position(|(w, ..)| THEN.contains(&w.as_str()));
        let front = &self.words[..end.unwrap_or(self.words.len())];
        // "Red barn 2", "Red barn (12345678)".
        let is_word = |w: &&(String, bool, bool)| w.0.chars().all(char::is_alphabetic);
        front.iter().rev().find(is_word).map(|(w, ..)| w)
    }

    fn has_in_a_row(&self, thing: &[&String]) -> bool {
        self.words
            .windows(thing.len())
            .any(|part| part.iter().zip(thing).all(|(have, want)| have.0 == **want))
    }

    /// "Myddelton House": a capital in the middle of plain words, or after a
    /// name that has one too.
    fn is_only_in_a_name(&self, word: &String) -> bool {
        let mut there = self.words.iter().enumerate().filter(|(_, w)| w.0 == *word);
        let in_a_name = |(at, (_, big, many)): (usize, &(String, bool, bool))| {
            let after_a_name = at > 0 && self.words[at - 1].1 && !is_plain(&self.words[at - 1].0);
            *big && !many && at > 0 && (!self.all_capital || after_a_name)
        };
        let first = there.next().map(in_a_name);
        first == Some(true) && there.all(in_a_name)
    }
}

/// Words that say how something is, and that are no name with a capital.
fn is_plain(word: &str) -> bool {
    const PLAIN: &[&str] = &[
        "red",
        "blue",
        "green",
        "yellow",
        "white",
        "black",
        "brown",
        "orange",
        "pink",
        "purple",
        "gray",
        "grey",
        "gold",
        "golden",
        "silver",
        "old",
        "new",
        "big",
        "small",
        "little",
        "wild",
        "wooden",
        "stone",
        "young",
        "tall",
        "long",
        "dark",
        "bright",
        "beautiful",
        "abandoned",
        "the",
        "a",
        "an",
        "two",
        "three",
        "fresh",
        "ripe",
        "baked",
        "sleeping",
        "empty",
        "snowy",
        "sandy",
        "rusty",
        "hot",
        "cold",
        "fried",
        "flying",
        "domestic",
    ];
    PLAIN.contains(&word)
}

fn search_for(site: &str, asked: &str, words: &str) -> Result<Gave, Trouble> {
    let got = web_page::get(
        &format!("{site}/w/api.php"),
        &[
            ("action", "query"),
            ("format", "json"),
            ("generator", "search"),
            ("gsrnamespace", "6"),
            ("gsrlimit", HITS),
            ("gsrsearch", &format!("filetype:bitmap {asked}")),
            ("prop", "imageinfo"),
            ("iiprop", "url|size|mime|extmetadata"),
            ("iiextmetadatafilter", "Artist|LicenseShortName|Categories"),
            ("iiurlwidth", WIDE),
        ],
        Follow::SameSite,
        MOST_BYTES,
    )?;
    if let Some(trouble) = web_page::sorry_in(&got.bytes) {
        return Err(trouble);
    }
    let answer: Answer =
        serde_json::from_slice(&got.bytes).map_err(|e| Trouble::Refused(e.to_string()))?;
    let mut all: Vec<(u32, Picture)> = Vec::new();
    let mut left_out: BTreeMap<&'static str, usize> = BTreeMap::new();
    for one in answer.query.pages.into_values() {
        let at = one.index;
        match picture(one, site) {
            Ok(picture) => all.push((at, picture)),
            Err(why) => *left_out.entry(why).or_default() += 1,
        }
    }
    all.sort_by_key(|(at, _)| *at);
    // The site finds a word in long descriptions too, and most screens are wide.
    let mut all: Vec<Picture> = all.into_iter().map(|(_, p)| p).collect();
    sort(&mut all, words);
    Ok(Gave {
        pictures: all,
        left_out,
    })
}

#[derive(Deserialize)]
struct Found {
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    title: Option<String>,
    thumbnail: Option<String>,
    foreign_landing_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    license_version: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    #[serde(default)]
    tags: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
}

/// The same from the other site.
pub fn search_second(site: &str, words: &str) -> Result<Gave, Trouble> {
    let got = web_page::get(
        &format!("{site}/v1/images/"),
        &[("q", words), ("page_size", SECOND_HITS), ("format", "json")],
        Follow::SameSite,
        MOST_BYTES,
    )?;
    let found: Found =
        serde_json::from_slice(&got.bytes).map_err(|e| Trouble::Refused(e.to_string()))?;
    let mut gave = Gave::default();
    for hit in found.results {
        match hit.picture(site) {
            Ok(picture) => gave.pictures.push(picture),
            Err(why) => *gave.left_out.entry(why).or_default() += 1,
        }
    }
    sort(&mut gave.pictures, words);
    Ok(gave)
}

impl Hit {
    fn picture(self, site: &str) -> Result<Picture, &'static str> {
        let (wide, high) = (self.width.unwrap_or(0), self.height.unwrap_or(0));
        if wide.max(high) < LEAST {
            return Err("too small");
        }
        // Theirs, never the one of the site where they found it.
        let handed_on = self.thumbnail.filter(|file| is_of(file, site));
        let file = handed_on.ok_or("on another site")?;
        let code = self.license.unwrap_or_default().to_uppercase();
        let version = self.license_version.unwrap_or_default();
        let terms = match code.as_str() {
            "" => return Err("without a license"),
            "PDM" => t!("get_picture.public_domain").to_string(),
            "CC0" => ["CC0", &version].join(" "),
            code => ["CC", code, &version].join(" "),
        };
        Ok(Picture {
            title: plain(&self.title.unwrap_or_default()),
            page: self
                .foreign_landing_url
                .filter(|page| page.starts_with("https://"))
                .unwrap_or_default(),
            file: format!("{file}?full_size=true"),
            by: plain(&self.creator.unwrap_or_default()),
            terms: plain(&terms),
            from: From::Openverse,
            wide,
            high,
            shows: self.tags.iter().map(|tag| plain(&tag.name)).collect(),
        })
    }
}

fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(root)
        .collect()
}

/// "Houses" is "house", "cherries" "cherry" and "foxes" "fox".
fn root(word: &str) -> String {
    let long = |w: &&str| w.len() > 2;
    if let Some(start) = word.strip_suffix("ies").filter(long) {
        return format!("{start}y");
    }
    let hisses = ["xes", "ches", "shes", "sses", "toes"];
    if hisses.iter().any(|end| word.ends_with(end)) {
        return word[..word.len() - 2].to_string();
    }
    let one = word.strip_suffix('s').filter(long);
    one.filter(|w| !w.ends_with('s'))
        .unwrap_or(word)
        .to_string()
}

/// Or why it can't be used.
fn picture(one: One, site: &str) -> Result<Picture, &'static str> {
    let info = one.imageinfo.into_iter().next();
    let info = info.ok_or("without a file")?;
    if !["image/jpeg", "image/png"].contains(&info.mime.as_str()) {
        return Err("of another kind");
    }
    if info.width.max(info.height) < LEAST {
        return Err("too small");
    }
    // One that is not much wider than asked for comes as it is.
    let file = [info.thumburl, info.url]
        .into_iter()
        .find(|file| is_of(file, site))
        .ok_or("on another site")?;
    let of = |name: &str| {
        let value = info.extmetadata.get(name).map(|v| &v.value);
        plain(value.and_then(|v| v.as_str()).unwrap_or_default())
    };
    let categories = info.extmetadata.get("Categories");
    let categories = categories
        .and_then(|v| v.value.as_str())
        .unwrap_or_default();
    let categories = categories.split('|').map(plain).collect();
    let title = one.title.trim_start_matches("File:");
    let title = title.rsplit_once('.').map_or(title, |(name, _)| name);
    Ok(Picture {
        title: plain(&title.replace('_', " ")),
        page: Some(info.descriptionurl)
            .filter(|page| is_of(page, site))
            .unwrap_or_default(),
        file,
        by: of("Artist"),
        terms: of("LicenseShortName"),
        shows: categories,
        from: From::Commons,
        wide: info.width,
        high: info.height,
    })
}

/// Its files stand on another computer of the same house.
fn is_of(address: &str, site: &str) -> bool {
    let (Some(there), Some(here)) = (web_page::host_of(address), web_page::host_of(site)) else {
        return false;
    };
    web_page::may_ask(address)
        && (there == here || here.ends_with(".wikimedia.org") && there.ends_with(".wikimedia.org"))
}

/// Without marks of a web page, on one line.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if inside => {}
            c if c.is_control() || c.is_whitespace() => out.push(' '),
            c => out.push(c),
        }
    }
    let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
    line.replace("&amp;", "&").chars().take(80).collect()
}

/// The picture itself, and how its name ends. What it is stands in its first
/// bytes, whatever the site calls it.
pub fn fetch(picture: &Picture) -> Result<(Vec<u8>, &'static str), Trouble> {
    let got = web_page::get(&picture.file, &[], Follow::SameSite, MOST_PICTURE)?;
    let ending = match got.bytes.as_slice() {
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        _ => return Err(Trouble::Refused("it isn't a picture".into())),
    };
    Ok((got.bytes, ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each line of the table: the wish, and titles with what they show. The
    /// first is the one that fits.
    fn wrong_first(table: &str) -> Vec<String> {
        let mut wrong = Vec::new();
        for line in table
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let mut parts = line.split('\t');
            let words = parts.next().unwrap();
            let score = |one: &str| {
                let (title, shows) = one.split_once('|').unwrap_or((one, ""));
                let shows: Vec<String> = shows.split('|').map(str::to_string).collect();
                (fits(title, &shows, words), title.to_string())
            };
            let all: Vec<(i32, String)> = parts.map(score).collect();
            let best = all[1..].iter().max().unwrap();
            if best.0 >= all[0].0 {
                wrong.push(format!("{words}: {:?} before {:?}", best, all[0]));
            }
        }
        wrong
    }

    #[test]
    fn what_it_is_a_picture_of_comes_first() {
        let wrong = wrong_first(include_str!("../../tests/people/pictures_shown.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn names_from_outside_are_only_names() {
        assert_eq!(
            plain("<a href=\"//x.org/wiki/User:Ada\">Ada\n Low</a> &amp; Bo"),
            "Ada Low & Bo"
        );
        assert!(is_of("https://upload.wikimedia.org/a.jpg", SITE));
        for other in [
            "https://upload.wikimedia.org.example.com/a.jpg",
            "http://upload.wikimedia.org/a.jpg",
            "https://example.com/a.jpg",
            "file:///etc/passwd",
        ] {
            assert!(!is_of(other, SITE), "{other}");
        }
    }
}
