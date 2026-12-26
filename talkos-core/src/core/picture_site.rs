//! Pictures that anyone may use, from a site that collects them.
//!
//! The site is Wikimedia Commons. Only the words to search for go there. What
//! comes back is a list of pictures, each with who made it and what may be
//! done with it, and one of them is fetched.

use serde::Deserialize;
use std::collections::BTreeMap;

use super::web_page::{self, Follow, Trouble, MOST_BYTES};

use crate::t;

pub const SITE: &str = "https://commons.wikimedia.org";
pub fn source() -> &'static str {
    t!("get_picture.source")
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

/// Pictures of this, the fitting ones first.
pub fn search(site: &str, words: &str) -> Result<Vec<Picture>, Trouble> {
    let got = web_page::get(
        &format!("{site}/w/api.php"),
        &[
            ("action", "query"),
            ("format", "json"),
            ("generator", "search"),
            ("gsrnamespace", "6"),
            ("gsrlimit", HITS),
            ("gsrsearch", &format!("filetype:bitmap {words}")),
            ("prop", "imageinfo"),
            ("iiprop", "url|size|mime|extmetadata"),
            ("iiextmetadatafilter", "Artist|LicenseShortName"),
            ("iiurlwidth", WIDE),
        ],
        Follow::SameSite,
        MOST_BYTES,
    )?;
    let answer: Answer =
        serde_json::from_slice(&got.bytes).map_err(|e| Trouble::Refused(e.to_string()))?;
    let mut all: Vec<(u32, Picture)> = answer
        .query
        .pages
        .into_values()
        .filter_map(|one| Some((one.index, picture(one, site)?)))
        .collect();
    all.sort_by_key(|(at, _)| *at);
    let words: Vec<String> = plain_words(words);
    // The site finds a word in long descriptions too. A picture of a thing has
    // it in its name, and most screens are wide.
    let lacks = |p: &Picture| {
        let title = plain_words(&p.title);
        words.iter().filter(|w| !title.contains(w)).count()
    };
    let mut all: Vec<Picture> = all.into_iter().map(|(_, p)| p).collect();
    all.sort_by_key(|p| (lacks(p), p.high > p.wide));
    Ok(all)
}

fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.strip_suffix('s').filter(|w| w.len() > 2).unwrap_or(w))
        .map(str::to_string)
        .collect()
}

fn picture(one: One, site: &str) -> Option<Picture> {
    let info = one.imageinfo.into_iter().next()?;
    let good = ["image/jpeg", "image/png"].contains(&info.mime.as_str())
        && info.width.max(info.height) >= LEAST;
    // One that is not much wider than asked for comes as it is.
    let file = match info.thumburl.is_empty() {
        true => info.url,
        false => info.thumburl,
    };
    if !good || !is_of(&file, site) {
        return None;
    }
    let of = |name: &str| {
        let value = info.extmetadata.get(name).map(|v| &v.value);
        plain(value.and_then(|v| v.as_str()).unwrap_or_default())
    };
    let title = one.title.trim_start_matches("File:");
    let title = title.rsplit_once('.').map_or(title, |(name, _)| name);
    Some(Picture {
        title: plain(&title.replace('_', " ")),
        page: Some(info.descriptionurl)
            .filter(|page| is_of(page, site))
            .unwrap_or_default(),
        file,
        by: of("Artist"),
        terms: of("LicenseShortName"),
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
