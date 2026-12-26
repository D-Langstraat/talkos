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

/// How many of these words its name lacks.
pub fn lacks(picture: &Picture, words: &str) -> usize {
    let title = plain_words(&picture.title);
    let words = plain_words(words);
    words.iter().filter(|w| !title.contains(w)).count()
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
            ("iiextmetadatafilter", "Artist|LicenseShortName"),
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
    // The site finds a word in long descriptions too. A picture of a thing has
    // it in its name, and most screens are wide.
    let mut all: Vec<Picture> = all.into_iter().map(|(_, p)| p).collect();
    all.sort_by_key(|p| (lacks(p, words), p.high > p.wide));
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
    gave.pictures
        .sort_by_key(|p| (lacks(p, words), p.high > p.wide));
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
        })
    }
}

fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.strip_suffix('s').filter(|w| w.len() > 2).unwrap_or(w))
        .map(str::to_string)
        .collect()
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
