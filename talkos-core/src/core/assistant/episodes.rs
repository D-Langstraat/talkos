// ============================================================================
// File: talkos-core/src/core/assistant/episodes.rs
// Module: Episodes by Title (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds episodes by title, when their files only have numbers. The player
// (playing.rs) uses it for "play the one with the kite".
//
//   - Source: the list of a show's episodes comes from TVmaze, after a yes.
//     Only the name of the show goes there, the list stays on this computer,
//     and from then on a title needs no internet.
//   - Credit: TVmaze shares its data under CC BY-SA and wants to be named as
//     the source, so it is.
//   - Without the list: a number that someone gives for a title is remembered
//     (`Paired`).
// ============================================================================

use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;

use crate::core::files::media::{self, Item, Kind, Wanted};

/// The address of the TVmaze service. Tests put another one in its place.
pub const SITE: &str = "https://api.tvmaze.com";
/// What the source is called when Paco speaks of it.
pub(super) const SOURCE: &str = "TVmaze";
/// So many shows of the same name are looked at. More aren't told apart.
const NAMESAKES: usize = 3;

/// The episodes of one show, as TVmaze counts them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct ShowList {
    pub show: String,
    pub episodes: Vec<Listed>,
}

/// One episode in the list of a show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Listed {
    pub season: u32,
    pub number: u32,
    pub title: String,
}

/// A number that someone gave for a title: "the one with the kite" is number 7.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Paired {
    pub said: String,
    pub group: String,
    pub show: String,
    #[serde(default)]
    pub season: Option<u32>,
    pub number: u32,
}

impl Paired {
    /// Returns whether this file is the episode that was meant.
    pub fn is(&self, item: &Item) -> bool {
        item.group == self.group && item.season == self.season && item.number == Some(self.number)
    }

    /// Says the pair in a sentence, for the list of what Paco remembers.
    pub fn describe(&self) -> String {
        let season = self.season.map(|s| format!("season {s} "));
        t!(
            "episodes.is_episode_of",
            said = self.said,
            season = season.unwrap_or_default(),
            number = self.number,
            show = self.show
        )
    }
}

/// One answer of the TVmaze search, as it comes in JSON.
#[derive(Deserialize)]
struct Hit {
    show: Show,
}

/// The show in such an answer. The number is needed to ask for its episodes.
#[derive(Deserialize)]
struct Show {
    id: u64,
    name: String,
}

/// One episode as TVmaze sends it.
#[derive(Deserialize)]
struct Episode {
    #[serde(default)]
    name: Option<String>,
    season: u32,
    /// Specials have none.
    #[serde(default)]
    number: Option<u32>,
}

impl ShowList {
    /// Returns the title of a file with this season and number. A file without a
    /// season belongs to the only season there is. None when the list has no such
    /// episode, or no title for it.
    pub fn title_of(&self, season: Option<u32>, number: u32) -> Option<&str> {
        let seasons: BTreeSet<u32> = self.episodes.iter().map(|e| e.season).collect();
        let season = season.or_else(|| seasons.first().copied().filter(|_| seasons.len() == 1))?;
        self.episodes
            .iter()
            .find(|e| e.season == season && e.number == number)
            .map(|e| e.title.as_str())
            .filter(|title| !title.is_empty())
    }

    /// Returns how many of these files the list has a title for.
    fn knows(&self, here: &[&Item]) -> usize {
        here.iter()
            .filter(|i| {
                i.number
                    .is_some_and(|n| self.title_of(i.season, n).is_some())
            })
            .count()
    }

    /// Returns whether the files are counted another way than here: for at least
    /// one of them the list has no title.
    pub fn counts_otherwise(&self, here: &[&Item]) -> bool {
        self.knows(here) < here.len()
    }

    /// Returns the episode with this title, whether its file is here or not. None
    /// when no title fits, or more than one.
    pub fn named(&self, name: &str) -> Option<&Listed> {
        // The search for files is good at titles, so each episode is dressed up
        // as a file. Its path is made up and is never opened.
        let items: Vec<Item> = self
            .episodes
            .iter()
            .map(|e| Item {
                path: format!("{}/{}", e.season, e.number).into(),
                kind: Kind::Video,
                of: String::new(),
                also: String::new(),
                group: String::new(),
                by: String::new(),
                season: Some(e.season),
                disc: None,
                number: Some(e.number),
                last: None,
                title: e.title.clone(),
                empty_marker: false,
            })
            .collect();
        match media::find(&items, &Wanted::read(name)) {
            media::Match::One(item) => self
                .episodes
                .iter()
                .find(|e| Some(e.season) == item.season && Some(e.number) == item.number),
            _ => None,
        }
    }
}

// ============================================================================
// Integration Points: TVmaze
// ============================================================================

/// Gets the list of a show from the internet.
///
/// `site` is the address of the service, `name` the show and `here` the files
/// that are on this computer. Ok(None) means that there is no such show, or
/// one without episodes. An error says in words what went wrong.
pub(super) fn fetch(site: &str, name: &str, here: &[&Item]) -> Result<Option<ShowList>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("TalkOS")
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let get = |address: &str, query: &[(&str, &str)]| {
        // The address holds the name of the show. `without_url` keeps it out of
        // the error, which ends up in the log.
        let answer = client
            .get(address)
            .query(query)
            .send()
            .map_err(|e| e.without_url().to_string())?;
        match answer.status() {
            status if status.is_success() => Ok(answer),
            status => Err(format!("it answered {status}")),
        }
    };
    let hits: Vec<Hit> = get(&format!("{site}/search/shows"), &[("q", name)])?
        .json()
        .map_err(|e| e.without_url().to_string())?;
    // The best hit may be another show whose name only sounds like it.
    let own = media::plain(name);
    let same = |show: &Show| {
        let theirs = media::plain(&show.name);
        theirs == own || own.len() > 1 && own.iter().all(|w| theirs.contains(w))
    };
    let mut shows: Vec<Show> = hits.into_iter().map(|hit| hit.show).filter(same).collect();
    let exact = |show: &Show| media::plain(&show.name) == own;
    if shows.iter().any(exact) {
        shows.retain(exact);
    }
    let mut best: Option<(usize, ShowList)> = None;
    for show in shows.into_iter().take(NAMESAKES) {
        let episodes: Vec<Episode> = get(&format!("{site}/shows/{}/episodes", show.id), &[])?
            .json()
            .map_err(|e| e.without_url().to_string())?;
        let list = ShowList {
            show: clean(&show.name),
            episodes: episodes
                .into_iter()
                .filter_map(|e| {
                    Some(Listed {
                        season: e.season,
                        number: e.number?,
                        title: clean(&e.name.unwrap_or_default()),
                    })
                })
                .collect(),
        };
        // Two shows of one name: the one whose seasons look like the files.
        let known = list.knows(here);
        if best.as_ref().is_none_or(|(most, _)| known > *most) {
            best = Some((known, list));
        }
    }
    Ok(best
        .map(|(_, list)| list)
        .filter(|list| !list.episodes.is_empty()))
}

/// Keeps a name from outside a plain name: no control characters, and at most
/// 120 letters.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(120).collect()
}

// ============================================================================
// Public API: Reading a Number
// ============================================================================

/// Reads the season, if there is one, and the number from an answer like "7",
/// "episode 7", "the 7th", "s4e7" or "season 4 episode 7". Returns None when
/// the answer says anything else, like "7 days".
pub(super) fn number_in(answer: &str) -> Option<(Option<u32>, u32)> {
    let low = answer.trim().to_lowercase();
    let low = low.trim_end_matches(['.', '!', '?']);
    let words: Vec<String> = low
        .split_whitespace()
        .filter(|w| {
            ![
                "it's", "its", "is", "it", "the", "number", "no", "one", "i", "think", "play",
            ]
            .contains(w)
        })
        .map(str::to_string)
        .collect();
    let bare = |w: &str| {
        let digits = w
            .trim_start_matches('#')
            .trim_end_matches("st")
            .trim_end_matches("nd")
            .trim_end_matches("rd")
            .trim_end_matches("th");
        digits.parse::<u32>().ok().filter(|n| *n < 1000)
    };
    if let [only] = words.as_slice() {
        if let Some(number) = bare(only) {
            return Some((None, number));
        }
    }
    let wanted = Wanted::read(&words.join(" "));
    let rest = wanted.words.iter().filter(|w| *w != "episode").count();
    match wanted.number {
        Some(number) if rest == 0 => Some((wanted.season, number)),
        _ => None,
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that the usual ways to say a number are read, and that other
    /// sentences give none.
    #[test]
    fn a_number_is_said_in_many_ways() {
        for (said, number) in [
            ("7", Some((None, 7))),
            ("number 7", Some((None, 7))),
            ("the 7th", Some((None, 7))),
            ("Episode 7.", Some((None, 7))),
            ("it's episode 7", Some((None, 7))),
            ("season 4 episode 7", Some((Some(4), 7))),
            ("s04e07", Some((Some(4), 7))),
            ("open the calculator", None),
            ("7 days", None),
        ] {
            assert_eq!(number_in(said), number, "{said}");
        }
    }
}

// END OF FILE
