//! Music, films and shows, played by their name.
//!
//! What there is comes from [`media`], from the home folder and from the
//! places someone said yes to: a stick, a drive, a shared folder. It plays in
//! the program this computer uses for it, and "playing" is only said when
//! that program says so too.

use crate::t;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::engine::{ask_permission, Assistant, OnProgress, Pending, Session};
use super::episodes::{self, Paired, ShowList, SOURCE};
use super::everyday;
use super::reply::Reply;
use super::suggest::in_a_sentence;
use super::Progress;
use crate::core::desktop::apps::{self, App};
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::media::{self, Item, Kind, Look, Match, Wanted};
use crate::core::files::tags;
use crate::core::paths;

/// What someone wants to hear or see.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// The name, as they said it.
    pub name: String,
    pub kind: Option<Kind>,
    /// The album or everything by someone, and no single song.
    pub whole: bool,
    pub step: Step,
    /// Whether the words can mean anything else.
    pub sure: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    #[default]
    None,
    Next,
    Before,
    First,
    Last,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Wish {
    Play(Play),
    /// "My movies are on the shared folder."
    TheyAreIn(String),
    /// "Don't look for music on the stick any more."
    NotIn(String),
    /// "What song is this?"
    WhatPlays,
    /// "What can you play?"
    WhatIsThere,
    /// "That's not the one with the kite."
    NotThat(String),
}

/// Where to look besides the home folder, and how far someone got.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    places: Vec<PathBuf>,
    /// The last episode, by show.
    #[serde(default)]
    seen: BTreeMap<String, PathBuf>,
    #[serde(default)]
    last_show: String,
    /// The episodes of shows whose files only have numbers.
    #[serde(default)]
    lists: BTreeMap<String, ShowList>,
    /// Titles that someone gave a number for.
    #[serde(default)]
    paired: Vec<Paired>,
    /// What was offered already, and isn't a second time.
    #[serde(default)]
    offered: Vec<String>,
    /// How big things usually are on the screen that was there last, in percent.
    #[serde(default)]
    usual_scale: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Shelf {
    path: PathBuf,
}

impl Shelf {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    fn read(&self) -> Kept {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Keeps how big things usually are on this screen, and says what that was
    /// the last time.
    pub(super) fn usual_scale(&self, now: u32) -> Option<u32> {
        let mut kept = self.read();
        let before = kept.usual_scale.replace(now);
        if before != Some(now) {
            let _ = self.save(&kept);
        }
        before
    }

    fn save(&self, kept: &Kept) -> Result<(), String> {
        let text = serde_json::to_string_pretty(kept).map_err(|e| e.to_string())?;
        if let Some(folder) = self.path.parent() {
            paths::create_private_dir(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, text).map_err(|e| e.to_string())
    }
}

const SURE: &[&str] = &[
    "let's watch ",
    "lets watch ",
    "i want to watch ",
    "i wanna watch ",
    "i'd like to watch ",
    "i want to listen to ",
    "i wanna listen to ",
    "i want to hear ",
    "i wanna hear ",
    "play me ",
    "play ",
    "start playing ",
    "put on some ",
];
/// So many shows are asked about at once, and not more.
const MOST_SHOWS: usize = 3;
const UNSURE: &[&str] = &[
    "watch ",
    "i want to see the ",
    "listen to ",
    "put on ",
    "continue watching ",
    "continue with ",
    "go on with ",
    "keep watching ",
    "continue ",
    "resume ",
];

/// Said of the player and not of a name.
const PLAYER: &[&str] = &[
    "music",
    "it",
    "that",
    "this",
    "again",
    "something",
    "anything",
    "sound",
    "a song",
    "song",
    "the song",
    "the music",
    "some music",
    "my music",
    "a movie",
    "a film",
    "a video",
    "a game",
    "games",
    "video",
    "tv",
    "audio",
    "on",
    "along",
    "back",
    "it again",
    "that again",
    "next",
    "next song",
    "next track",
    "last song",
    "the video",
    "the movie",
    "songs",
    "some songs",
    "movies",
    "videos",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let text = text.trim().replace('\u{2019}', "'");
    let text = text.trim_end_matches(['.', '!', '?', ' ']);
    let low = text.to_lowercase();
    // The same places in both, or the name would be cut wrong.
    if low.len() != text.len() {
        return None;
    }
    if [
        "play my music",
        "what can you play",
        "what can i play",
        "what can i watch",
        "what music do i have",
        "what movies do i have",
        "what shows do i have",
        "what do i have to watch",
        "show my music",
        "show my movies",
        "show my albums",
    ]
    .contains(&low.as_str())
    {
        return Some(Wish::WhatIsThere);
    }
    let said = low.replace("what's", "what is").replace("whats", "what is");
    let said = said
        .replace("who's", "who is")
        .replace("this is", "is this");
    if [
        "what is playing",
        "what is playing now",
        "what is playing right now",
        "what is this song",
        "what song is this",
        "which song is this",
        "what song is playing",
        "what is the song",
        "what is this song called",
        "what is the name of this song",
        "who is this by",
        "who sings this",
        "who is playing",
        "who is singing",
        "now playing",
    ]
    .contains(&said.as_str())
    {
        return Some(Wish::WhatPlays);
    }
    if let Some(wish) = about_places(text, &low) {
        return Some(wish);
    }
    let not = ["that's not ", "thats not ", "that isn't ", "this isn't "]
        .iter()
        .find(|start| low.starts_with(**start));
    if let Some(start) = not {
        return Some(Wish::NotThat(text[start.len()..].trim().to_string()));
    }
    let (sure, start) = (SURE.iter().map(|s| (true, s)))
        .chain(UNSURE.iter().map(|s| (false, s)))
        .find(|(_, start)| low.starts_with(**start))
        .map(|(sure, start)| (sure, start.len()))?;
    let rest = text[start..].trim();
    let low = low[start..].trim();
    // Somewhere else than on this computer.
    let elsewhere = [
        " youtube",
        " spotify",
        " netflix",
        " browser",
        " web",
        " internet",
        " online",
        " radio",
    ];
    if elsewhere.iter().any(|place| low.ends_with(place)) || PLAYER.contains(&low) || low.is_empty()
    {
        return None;
    }
    let mut play = Play {
        sure,
        ..Play::default()
    };
    let mut words: Vec<&str> = rest.split_whitespace().collect();
    let is = |word: Option<&&str>, any: &[&str]| {
        word.is_some_and(|w| any.contains(&w.to_lowercase().as_str()))
    };
    const WHOLE: &[&str] = &["album", "record", "ep", "cd"];
    const SONG: &[&str] = &["song", "track", "tune"];
    const FILM: &[&str] = &["movie", "film", "show", "series", "video", "clip"];
    loop {
        if is(
            words.first(),
            &["the", "my", "some", "whole", "entire", "a"],
        ) && words.get(1).is_some_and(|w| {
            let w = w.to_lowercase();
            let w = w.as_str();
            WHOLE.contains(&w)
                || SONG.contains(&w)
                || FILM.contains(&w)
                || [
                    "next", "first", "last", "latest", "newest", "previous", "whole", "entire",
                    "episode",
                ]
                .contains(&w)
        }) {
            words.remove(0);
        } else if is(words.first(), WHOLE) && words.len() > 1 && !is(words.get(1), &["of"]) {
            (play.whole, play.kind) = (true, Some(Kind::Audio));
            words.remove(0);
        } else if is(words.first(), SONG) && words.len() > 1 && words[1].parse::<u32>().is_err() {
            play.kind = Some(Kind::Audio);
            words.remove(0);
        } else if is(words.first(), FILM) && words.len() > 1 {
            play.kind = Some(Kind::Video);
            words.remove(0);
        } else if is(
            words.first(),
            &[
                "songs",
                "music",
                "something",
                "everything",
                "all",
                "some",
                "anything",
            ],
        ) && is(words.get(1), &["by", "from", "of"])
        {
            play.whole = true;
            words.drain(..2);
        } else if is(words.first(), &["some"]) && words.len() > 1 {
            words.remove(0);
        } else if let Some(step) = words
            .first()
            .and_then(|w| step_of(w))
            .filter(|_| is(words.get(1), &["episode", "one"]))
        {
            play.step = step;
            play.kind = Some(Kind::Video);
            words.drain(..2);
            if is(words.first(), &["of", "from", "in"]) {
                words.remove(0);
            }
        } else {
            break;
        }
    }
    if words.len() > 1 {
        if is(words.last(), &["album"]) {
            (play.whole, play.kind) = (true, Some(Kind::Audio));
            words.pop();
        } else if is(words.last(), &["movie", "film", "show", "series"]) {
            play.kind = Some(Kind::Video);
            words.pop();
        }
    }
    let from_the_start = [["from", "the", "beginning"], ["from", "the", "start"]];
    if words.len() > 3 {
        let end: Vec<String> = words[words.len() - 3..]
            .iter()
            .map(|w| w.to_lowercase())
            .collect();
        if from_the_start.iter().any(|f| f[..] == end[..]) {
            words.truncate(words.len() - 3);
            play.step = Step::First;
        }
    }
    play.name = words
        .join(" ")
        .trim_matches(['"', '\'', '\u{201c}', '\u{201d}'])
        .to_string();
    let named = !play.name.is_empty() && !PLAYER.contains(&play.name.to_lowercase().as_str());
    (named || play.step != Step::None).then_some(Wish::Play(play))
}

fn step_of(word: &str) -> Option<Step> {
    Some(match word.to_lowercase().as_str() {
        "next" => Step::Next,
        "previous" => Step::Before,
        "first" => Step::First,
        "last" | "latest" | "newest" => Step::Last,
        _ => return None,
    })
}

/// "My movies are in the shared folder", "look for music on the stick too".
fn about_places(text: &str, low: &str) -> Option<Wish> {
    const WHAT: &[&str] = &[
        "music",
        "songs",
        "albums",
        "movies",
        "films",
        "shows",
        "tv shows",
        "series",
        "videos",
        "media",
        "cds",
        "music and movies",
        "movies and music",
        "movies and shows",
    ];
    let place = |from: usize| {
        let place = text[from..].trim();
        let place = ["my ", "the ", "a "]
            .iter()
            .find_map(|w| {
                place
                    .to_lowercase()
                    .starts_with(w)
                    .then(|| &place[w.len()..])
            })
            .unwrap_or(place);
        (!place.is_empty() && place.split_whitespace().count() <= 6).then(|| place.to_string())
    };
    for what in WHAT {
        for (start, stop) in [
            (format!("my {what} are "), false),
            (format!("my {what} is "), false),
            (format!("look for {what} "), false),
            (format!("don't look for {what} "), true),
            (format!("dont look for {what} "), true),
            (format!("stop looking for {what} "), true),
        ] {
            let Some(rest) = low.strip_prefix(&start) else {
                continue;
            };
            for on in ["in ", "on ", "inside "] {
                if !rest.starts_with(on) {
                    continue;
                }
                let place = place(start.len() + on.len())?;
                let place = [" too", " as well", " any more", " anymore"]
                    .iter()
                    .fold(place, |p, end| {
                        p.strip_suffix(end).map_or(p.clone(), str::to_string)
                    });
                return Some(if stop {
                    Wish::NotIn(place)
                } else {
                    Wish::TheyAreIn(place)
                });
            }
        }
    }
    None
}

/// Drives, sticks and shared folders that are connected right now. Only the
/// list of them is read. Looking into one could take minutes.
pub fn connected_places() -> Vec<PathBuf> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    places_in(&mounts)
}

fn places_in(mounts: &str) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = mounts
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(|place| place.replace("\\040", " "))
        .filter(|place| {
            ["/media/", "/run/media/", "/mnt/"]
                .iter()
                .any(|under| place.starts_with(under))
                || place == "/mnt"
                || place.starts_with("/run/user/") && place.ends_with("/gvfs")
        })
        .map(PathBuf::from)
        .collect();
    places.dedup();
    places
}

/// What only a disc or stick has that installs a system or starts one, and what
/// the discs with drivers for a virtual machine have.
const INSTALLS: &[&str] = &[
    ".disk/info",
    "casper",
    "isolinux",
    "live/filesystem.squashfs",
    "LiveOS",
    "images/install.img",
    "arch/boot",
    "sources/boot.wim",
    "sources/install.wim",
    "sources/install.esd",
    "VBoxLinuxAdditions.run",
    "vmware-tools-upgrader-64",
    "virtio-win_license.txt",
];

/// Whether someone's own music and films could be here. Only asked of what is
/// plugged in: a share on a network may take minutes to say anything.
fn may_hold_media(place: &Path) -> bool {
    is_shared(place) || !INSTALLS.iter().any(|sign| place.join(sign).exists())
}

fn is_shared(place: &Path) -> bool {
    place.ends_with("hgfs") || place.ends_with("gvfs") || place.starts_with("/mnt")
}

fn called_all(places: &[PathBuf]) -> String {
    let names: Vec<String> = places.iter().map(|p| called(p)).collect();
    everyday::together(&names)
}

/// How a place is called when I speak of it.
fn called(place: &Path) -> String {
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    match name.as_ref() {
        "hgfs" => "the shared folder".into(),
        "gvfs" => "your network folders".into(),
        name => format!("\"{name}\""),
    }
}

/// What the found things are, for picking one.
fn say_for(item: &Item) -> String {
    match (item.season, item.number) {
        (Some(season), Some(number)) if item.kind == Kind::Video => {
            format!("play season {season} episode {number} of {}", item.of)
        }
        _ if item.title.is_empty() || item.of.is_empty() => format!("play {}", item.path.display()),
        _ => format!("play {} from {}", item.title, item.of),
    }
}

/// "Harbor Lights, season 4, episode 7: The Lost Kite"
pub(super) fn in_full(item: &Item) -> String {
    match item.of.is_empty() || item.number.is_none() && item.kind == Kind::Video {
        true => item.in_words(),
        false => format!("{}, {}", item.of, item.in_words()),
    }
}

impl Assistant {
    pub(super) fn playing(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            Wish::Play(play) => self.play(session, play, progress),
            Wish::WhatIsThere => self.what_is_there(progress),
            Wish::WhatPlays => self.what_plays(),
            Wish::NotThat(said) => self.not_that_one(session, &said),
            Wish::TheyAreIn(place) => match self.media_place(&place) {
                Some(folder) => self.look_there_too(&folder, progress),
                None => Reply::sorry(t!("playing.i_cant_find_a_folder_or", place = place)),
            },
            Wish::NotIn(place) => {
                let mut kept = self.parts.shelf.read();
                let folder = self.media_place(&place);
                let low = place.to_lowercase();
                let before = kept.places.len();
                kept.places.retain(|p| {
                    Some(p) != folder.as_ref() && !called(p).to_lowercase().contains(&low)
                });
                if kept.places.len() == before {
                    return Reply::say(t!("playing.i_wasnt_looking_there"));
                }
                match self.parts.shelf.save(&kept) {
                    Ok(()) => Reply::say(t!("playing.okay_i_dont_look_there_any")),
                    Err(e) => Reply::sorry(t!("playing.i_couldnt_save_that", e = e)),
                }
            }
        }
    }

    /// A folder that someone names: by its path, its name, or what it is.
    pub(super) fn media_place(&self, said: &str) -> Option<PathBuf> {
        if said.starts_with(['/', '~']) {
            let path = said.replacen('~', &self.parts.home.to_string_lossy(), 1);
            return Some(PathBuf::from(path)).filter(|p| p.is_dir());
        }
        let low = said.to_lowercase();
        let places = (self.parts.drives)();
        let is_a = |words: &[&str]| words.iter().any(|w| low.contains(w));
        let shared = places
            .iter()
            .find(|p| p.ends_with("hgfs") || p.ends_with("gvfs"));
        let named = places.iter().find(|p| {
            p.file_name()
                .is_some_and(|n| low.contains(&n.to_string_lossy().to_lowercase()))
        });
        let stick = places
            .iter()
            .find(|p| p.to_string_lossy().contains("media/"));
        named
            .or(shared.filter(|_| is_a(&["share", "network"])))
            .or(stick.filter(|_| is_a(&["stick", "usb", "drive", "disk", "disc"])))
            .cloned()
            .or_else(|| self.folder(said.trim_end_matches(" folder")))
    }

    fn look_there_too(&mut self, folder: &Path, progress: OnProgress) -> Reply {
        progress(Progress::Doing(t!("playing.looking_whats_there").into()));
        let name = called(folder);
        let found = match media::look_in(folder) {
            Look::Found(items) => items,
            Look::NoAnswer => {
                return Reply::sorry(t!("playing.doesnt_answer_right_now", name = capital(&name)))
            }
            Look::NotThere => {
                return Reply::sorry(t!("playing.isnt_there_right_now", name = capital(&name)))
            }
        };
        let mut kept = self.parts.shelf.read();
        if !kept.places.contains(&folder.to_path_buf()) && !folder.starts_with(&self.parts.home) {
            kept.places.push(folder.to_path_buf());
            if let Err(e) = self.parts.shelf.save(&kept) {
                return Reply::sorry(t!("playing.i_couldnt_save_that", e = e));
            }
        }
        let there = summary(&found);
        match there.is_empty() {
            true => Reply::say(t!("playing.okay_i_look_in_too_theres", name = name)),
            false => Reply::say(t!("playing.okay_i_look_in_too", name = name, there = there)),
        }
    }

    /// Everything that can be played, and the places that didn't answer.
    pub(super) fn media(&self) -> (Vec<Item>, Vec<String>) {
        let mut roots = vec![self.parts.home.clone()];
        roots.extend(self.parts.shelf.read().places);
        let (mut items, mut away) = (Vec::new(), Vec::new());
        // All at the same time, so that a slow one costs no more than itself.
        let looks: Vec<(PathBuf, Look)> = std::thread::scope(|all| {
            let looking: Vec<_> = roots
                .iter()
                .map(|root| all.spawn(move || (root.clone(), media::look_in(root))))
                .collect();
            looking
                .into_iter()
                .filter_map(|look| look.join().ok())
                .collect()
        });
        for (root, look) in looks {
            match look {
                Look::Found(found) => items.extend(found),
                Look::NoAnswer | Look::NotThere => away.push(called(&root)),
            }
        }
        (items, away)
    }

    fn what_is_there(&mut self, progress: OnProgress) -> Reply {
        progress(Progress::Doing(t!("playing.looking_whats_there").into()));
        let (items, away) = self.media();
        let there = summary(&items);
        let mut reply = match there.is_empty() {
            true => Reply::say(t!("playing.i_dont_see_any_music_or")),
            false => Reply::say(format!("{there}.")).details(names(&items).join("\n")),
        };
        if !away.is_empty() {
            reply.text.push_str(&t!(
                "playing.i_cant_reach_right_now",
                away = everyday::together(&away)
            ));
        }
        let more = self.places_not_asked_about();
        if let Some(place) = more.first() {
            let name = called(place);
            reply = reply.choice(
                t!("playing.look_in_too", name = name),
                format!("look for music in {}", place.display()),
            );
        }
        reply
    }

    /// The likeliest first: what was put there to be shared, then the rest.
    fn places_not_asked_about(&self) -> Vec<PathBuf> {
        let kept = self.parts.shelf.read();
        let mut places: Vec<PathBuf> = (self.parts.drives)()
            .into_iter()
            .filter(|place| !kept.places.contains(place) && may_hold_media(place))
            .collect();
        places.sort();
        places.sort_by_key(|place| !is_shared(place));
        places
    }

    pub(super) fn play(
        &mut self,
        session: &mut Session,
        mut play: Play,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("playing.looking_for_it").into()));
        let kept = self.parts.shelf.read();
        // One that was picked from a list.
        if play.name.starts_with('/') {
            let path = PathBuf::from(&play.name);
            let item = path.parent().and_then(|folder| media::one(folder, &path));
            return match item.filter(|_| path.exists()) {
                Some(item) => self.start_playing(session, vec![item], &play),
                None => Reply::sorry(t!("playing.that_file_isnt_there_any_more")),
            };
        }
        if play.name.is_empty() {
            if kept.last_show.is_empty() {
                return Reply::ask_back(t!("playing.of_which_show"));
            }
            play.name = kept.last_show.clone();
        }
        let (mut items, away) = self.media();
        for (group, list) in kept.lists.iter().chain(&session.episodes) {
            for item in items.iter_mut().filter(|i| i.group == *group) {
                let title = item.number.and_then(|n| list.title_of(item.season, n));
                if let Some(title) = title.filter(|_| item.title.is_empty()) {
                    item.title = title.to_string();
                }
            }
        }
        // Someone said before which one this is.
        let name = media::plain(&play.name);
        if let Some(pair) = kept.paired.iter().find(|p| media::plain(&p.said) == name) {
            if let Some(item) = items.iter().find(|i| pair.is(i)) {
                return self.start_playing(session, vec![item.clone()], &play);
            }
        }
        let mut wanted = Wanted::read(&play.name);
        (wanted.kind, wanted.whole) = (play.kind, play.whole);
        // "Episode 7" of what was on before.
        if wanted.words.is_empty() && wanted.number.is_some() && !kept.last_show.is_empty() {
            wanted.words = media::plain(&kept.last_show);
        }
        let found = match (media::find(&items, &wanted), &play.step) {
            (Match::One(item), step) if *step != Step::None => {
                match items.iter().filter(|i| i.group == item.group).count() {
                    1 => Match::One(item),
                    _ => Match::Show(
                        items
                            .iter()
                            .filter(|i| i.group == item.group)
                            .cloned()
                            .collect(),
                    ),
                }
            }
            (found, _) => found,
        };
        match found {
            Match::One(item) => self.start_playing(session, vec![item], &play),
            Match::All(all) if all[0].kind == Kind::Video => self.next_of(session, all, &play),
            Match::All(all) => self.start_playing(session, all, &play),
            Match::Show(all) => self.next_of(session, all, &play),
            Match::Several(some) => {
                let mut reply = Reply::ask_back(match some.len() {
                    n if n > 6 => t!("playing.things_fit_that_which_one", count = n),
                    _ => t!("playing.which_one").to_string(),
                });
                for item in some.iter().take(6) {
                    reply = reply.choice(in_full(item), say_for(item));
                }
                reply
            }
            Match::Nothing => self.nothing_to_play(session, play, &items, &away),
        }
    }

    /// "Watch out" isn't about a film. So words that can mean something else
    /// only count when there is something of that name.
    pub(super) fn play_if_there(
        &mut self,
        session: &mut Session,
        play: Play,
        progress: OnProgress,
    ) -> Option<Reply> {
        let reply = self.play(session, play, progress);
        (!reply.missed).then_some(reply)
    }

    fn nothing_to_play(
        &mut self,
        session: &mut Session,
        play: Play,
        items: &[Item],
        away: &[String],
    ) -> Reply {
        let name = &play.name;
        // A game is played too.
        let installed = (self.parts.apps)();
        if let Some(app) = apps::only_a_name(name, &installed) {
            if let Some(app) = installed.iter().find(|a| a.name == app) {
                return self.launch_app(&app.clone());
            }
        }
        if !play.sure {
            return Reply::missed(t!("playing.i_dont_see_in_your_music", name = name));
        }
        let places = self.places_not_asked_about();
        if !places.is_empty() {
            let text = t!(
                "playing.isnt_in_your_own_folders_should",
                name = name,
                places = called_all(&places)
            );
            session.pending = Some(Pending::LookThere(places, Box::new(play)));
            return Reply::ask(text, "yes");
        }
        if let Some(reply) = self.a_share_to_connect(session, &play) {
            return reply;
        }
        let mut lead = t!("playing.i_dont_see_in_your_music", name = name);
        if !away.is_empty() {
            lead.push_str(&t!(
                "playing.i_cant_reach_right_now",
                away = everyday::together(away)
            ));
        }
        // It may be there, under a number.
        let mut shows: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
        for item in items.iter().filter(|i| i.number.is_some()) {
            shows.entry(&item.group).or_default().push(item);
        }
        let kept = self.parts.shelf.read();
        let known = |group: &str| kept.lists.get(group).or(session.episodes.get(group));
        // The list has it, and the files don't.
        let elsewhere = shows.keys().find_map(|group| {
            let list = known(group)?;
            Some((list.show.clone(), list.named(name)?.clone()))
        });
        if let Some((show, listed)) = elsewhere {
            return Reply::sorry(t!(
                "playing.thats_season_episode_of_and_i",
                season = listed.season,
                number = listed.number,
                show = show
            ));
        }
        let numbered: Vec<String> = shows
            .iter()
            .filter(|(_, all)| all.iter().all(|i| i.title.is_empty()))
            .map(|(group, _)| group.to_string())
            .collect();
        let video = |group: &&String| shows[group.as_str()][0].kind == Kind::Video;
        // Who asked for a song wants no titles of episodes.
        let to_get: Vec<String> = numbered
            .iter()
            .filter(|_| play.kind != Some(Kind::Audio))
            .filter(video)
            .filter(|group| !group.is_empty() && known(group).is_none())
            .take(MOST_SHOWS)
            .cloned()
            .collect();
        if !to_get.is_empty() {
            let names: Vec<String> = to_get
                .iter()
                .map(|group| shows[group.as_str()][0].of.clone())
                .collect();
            let here = match to_get.as_slice() {
                [one] => t!(
                    "playing.of_here",
                    episodes = capital(&count(shows[one.as_str()].len(), "episode")),
                    names = names[0],
                    count = shows[one.as_str()].len()
                ),
                _ => t!(
                    "playing.episodes_of_are_here",
                    names = everyday::together(&names)
                ),
            };
            let text = t!(
                "playing.but_their_files_only_have_numbers",
                lead = lead,
                here = here,
                source = SOURCE
            );
            session.pending = Some(Pending::GetEpisodes(to_get, Box::new(play)));
            return Reply::ask(text, "yes");
        }
        if !numbered.is_empty() {
            return self.which_number(session, &numbered, play, &lead);
        }
        Reply::sorry(lead)
    }

    /// Nobody here knows the titles, so the person has to.
    pub(super) fn which_number(
        &mut self,
        session: &mut Session,
        groups: &[String],
        play: Play,
        lead: &str,
    ) -> Reply {
        let (items, _) = self.media();
        let mut all: Vec<&Item> = items.iter().filter(|i| groups.contains(&i.group)).collect();
        // The one that was on last is the likeliest.
        let last = self.parts.shelf.read().last_show;
        let show = all
            .iter()
            .find(|i| i.of == last)
            .or(all.first())
            .map(|i| i.group.clone());
        all.retain(|i| Some(&i.group) == show.as_ref());
        let Some(first) = all.first() else {
            return Reply::sorry(lead.to_string());
        };
        let what = if first.kind == Kind::Video {
            "episode"
        } else {
            "song"
        };
        let text = t!(
            "playing.of_here_by_number_which_number",
            lead = lead,
            what = capital(&count(all.len(), what)),
            of = first.of,
            count = all.len(),
            name = play.name
        );
        session.pending = Some(Pending::WhichNumber(first.group.clone(), Box::new(play)));
        Reply::ask_back(text)
    }

    /// The number that someone gave for a title.
    pub(super) fn it_is_number(
        &mut self,
        session: &mut Session,
        group: &str,
        play: Play,
        (season, number): (Option<u32>, u32),
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("playing.looking_for_it").into()));
        let (items, _) = self.media();
        let fitting: Vec<&Item> = items
            .iter()
            .filter(|i| i.group == group && i.number == Some(number))
            .filter(|i| season.is_none() || i.season == season)
            .collect();
        let item = match fitting.as_slice() {
            [] => {
                session.pending = Some(Pending::WhichNumber(group.to_string(), Box::new(play)));
                return Reply::ask_back(t!(
                    "playing.theres_no_number_here_which_one",
                    number = number
                ));
            }
            [one] => (*one).clone(),
            several => {
                let seasons: Vec<String> = several
                    .iter()
                    .filter_map(|i| i.season)
                    .map(|s| s.to_string())
                    .collect();
                session.pending = Some(Pending::WhichNumber(group.to_string(), Box::new(play)));
                return Reply::ask_back(t!(
                    "playing.of_which_season_say_it_like",
                    seasons = everyday::together(&seasons),
                    tring = seasons.first().map_or("1", String::as_str),
                    number = number
                ));
            }
        };
        let mut reply = self.start_playing(session, vec![item.clone()], &play);
        if reply.ok && !reply.asks && !self.is_private() {
            let mut kept = self.parts.shelf.read();
            kept.paired
                .retain(|p| media::plain(&p.said) != media::plain(&play.name));
            kept.paired.push(Paired {
                said: play.name.clone(),
                group: item.group.clone(),
                show: item.of.clone(),
                season: item.season,
                number,
            });
            if self.parts.shelf.save(&kept).is_ok() {
                reply.text.push_str(&t!(
                    "playing.i_know_now_if_this_isnt",
                    name = play.name,
                    name2 = play.name
                ));
            }
        }
        reply
    }

    pub(super) fn get_episodes(
        &mut self,
        session: &mut Session,
        groups: &[String],
        play: Play,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("playing.getting_the_titles").into()));
        let (items, _) = self.media();
        let mut got = BTreeMap::new();
        let mut otherwise = false;
        let mut trouble = None;
        let mut unknown = Vec::new();
        for group in groups {
            let here: Vec<&Item> = items.iter().filter(|i| i.group == *group).collect();
            let Some(first) = here.first() else { continue };
            match episodes::fetch(&self.parts.episodes_from, &first.of, &here) {
                Ok(Some(list)) => {
                    otherwise |= list.counts_otherwise(&here);
                    got.insert(group.clone(), list);
                }
                Ok(None) => unknown.push(first.of.clone()),
                Err(e) => trouble = Some(e),
            }
        }
        if let Some(e) = &trouble {
            self.log("WARN", &format!("no list of episodes: {e}"));
        }
        if got.is_empty() {
            let lead = match trouble {
                Some(_) => t!("playing.i_cant_reach_right_now_2", source = SOURCE),
                None => t!(
                    "playing.doesnt_know",
                    source = SOURCE,
                    names = everyday::together(&unknown)
                ),
            };
            return self.which_number(session, groups, play, &lead);
        }
        if self.is_private() {
            session.episodes.extend(got.clone());
        } else {
            let mut kept = self.parts.shelf.read();
            // The list knows better than a number that was only guessed.
            kept.paired.retain(|pair| {
                let listed = got.get(&pair.group).and_then(|list| list.named(&pair.said));
                listed.is_none()
            });
            kept.lists.extend(got.clone());
            if let Err(e) = self.parts.shelf.save(&kept) {
                self.log("WARN", &format!("episodes not kept: {e}"));
                session.episodes.extend(got.clone());
            }
        }
        let named = got.values().any(|list| list.named(&play.name).is_some());
        if !named {
            let shows: Vec<String> = got.values().map(|list| list.show.clone()).collect();
            let lead = t!(
                "playing.i_have_the_titles_from_now",
                source = SOURCE,
                shows = everyday::together(&shows),
                name = play.name
            );
            return self.which_number(session, groups, play, &lead);
        }
        let mut reply = self.play(session, play, progress);
        if reply.ok && !reply.asks {
            reply
                .text
                .push_str(&t!("playing.the_titles_are_from", source = SOURCE));
            if otherwise {
                reply
                    .text
                    .push_str(t!("playing.your_files_may_be_counted_another"));
            }
        }
        reply
    }

    /// Another place for lists of episodes, for tests.
    pub fn episodes_come_from(&mut self, site: &str) {
        self.parts.episodes_from = site.to_string();
    }

    pub(super) fn titles_they_gave(&self) -> Vec<String> {
        let kept = self.parts.shelf.read();
        kept.paired.iter().map(Paired::describe).collect()
    }

    pub(super) fn forget_titles_they_gave(&self) {
        let mut kept = self.parts.shelf.read();
        if kept.paired.is_empty() {
            return;
        }
        kept.paired.clear();
        if let Err(e) = self.parts.shelf.save(&kept) {
            self.log("WARN", &format!("titles not forgotten: {e}"));
        }
    }

    /// "That's not the one with the kite."
    pub(super) fn not_that_one(&mut self, session: &mut Session, said: &str) -> Reply {
        let mut kept = self.parts.shelf.read();
        let name = media::plain(said);
        let Some(at) = kept
            .paired
            .iter()
            .position(|p| media::plain(&p.said) == name)
        else {
            return Reply::missed(t!("playing.i_have_no_number_for", said = said));
        };
        let pair = kept.paired.remove(at);
        if let Err(e) = self.parts.shelf.save(&kept) {
            return Reply::sorry(t!("playing.i_couldnt_save_that", e = e));
        }
        let play = Play {
            name: pair.said.clone(),
            sure: true,
            ..Play::default()
        };
        session.pending = Some(Pending::WhichNumber(pair.group, Box::new(play)));
        Reply::ask_back(t!("playing.okay_forgotten_which_number_is_it"))
    }

    /// Whether to offer this now. Only the first time.
    pub(super) fn offers_once(&self, what: &str) -> bool {
        let mut kept = self.parts.shelf.read();
        if kept.offered.iter().any(|o| o == what) {
            return false;
        }
        kept.offered.push(what.to_string());
        self.parts.shelf.save(&kept).is_ok()
    }

    pub(super) fn was_offered(&self, what: &str) -> bool {
        self.parts.shelf.read().offered.iter().any(|o| o == what)
    }

    /// The folder that a virtual machine shares with the computer around it
    /// is gone after each restart, until someone connects it again.
    fn a_share_to_connect(&mut self, session: &mut Session, play: &Play) -> Option<Reply> {
        let shares = self.look_up("command -v vmhgfs-fuse >/dev/null && vmware-hgfsclient");
        let there = shares.success() && !shares.stdout.trim().is_empty();
        if !there || (self.parts.drives)().iter().any(|p| p.ends_with("hgfs")) {
            return None;
        }
        let commands = vec![
            "sudo mkdir -p /mnt/hgfs".to_string(),
            "sudo vmhgfs-fuse .host:/ /mnt/hgfs -o allow_other".to_string(),
        ];
        let plan = Plan::new(t!("playing.connect_the_shared_folder"), commands);
        let text = t!("playing.i_dont_see_in_your_folders", name = play.name);
        Some(self.first_this(session, text, plan, play))
    }

    /// Something has to be done first, and then it plays.
    fn first_this(
        &mut self,
        session: &mut Session,
        text: String,
        plan: Plan,
        play: &Play,
    ) -> Reply {
        let (plan, notes) = match self.fit(session, plan) {
            Ok(fitting) => fitting,
            Err((_, problem)) => return Reply::sorry(problem.meaning),
        };
        let text = format!("{text} {notes}");
        let reply = ask_permission(text.trim_end(), &plan, &self.where_i_am(session))
            .details(plan.commands.join("\n"));
        session.pending = Some(Pending::PlayAfter(plan, Box::new(play.clone())));
        reply
    }

    pub(super) fn look_there_and_play(
        &mut self,
        session: &mut Session,
        places: &[PathBuf],
        play: Play,
        progress: OnProgress,
    ) -> Reply {
        let looked: Vec<Reply> = places
            .iter()
            .map(|place| self.look_there_too(place, progress))
            .collect();
        // One that doesn't answer is no reason to leave out the others.
        match looked.iter().any(|reply| reply.ok) {
            true => self.play(session, play, progress),
            false => looked
                .into_iter()
                .next()
                .unwrap_or_else(|| Reply::sorry(t!("playing.there_is_nowhere_else_to_look"))),
        }
    }

    /// A drive that was only just connected was asked about with it.
    pub(super) fn after_that(
        &mut self,
        session: &mut Session,
        plan: &Plan,
        play: Play,
        progress: OnProgress,
    ) -> Reply {
        let new = self.places_not_asked_about().into_iter().find(|place| {
            let place = place.to_string_lossy();
            plan.commands.iter().any(|c| c.contains(place.as_ref()))
        });
        match new {
            Some(place) => self.look_there_and_play(session, &[place], play, progress),
            None => self.play(session, play, progress),
        }
    }

    /// One of a show: the one after the last, or the one that was asked for.
    fn next_of(&mut self, session: &mut Session, all: Vec<Item>, play: &Play) -> Reply {
        let kept = self.parts.shelf.read();
        let last = kept
            .seen
            .get(&all[0].group)
            .and_then(|path| all.iter().position(|i| i.path == *path));
        let at = match (play.step, last) {
            (Step::First, _) => 0,
            (Step::Last, _) => all.len() - 1,
            (Step::Before, Some(last)) => last.saturating_sub(1),
            (_, Some(last)) if last + 1 < all.len() => last + 1,
            (_, Some(_)) => {
                return Reply::ask_back(t!("playing.that_was_the_last_one_of", of = all[0].of))
                    .choice(
                        t!("playing.from_the_beginning"),
                        format!("play the first episode of {}", all[0].of),
                    )
            }
            (Step::Next, None) => 0,
            // Nobody knows how far they are.
            (_, None) => {
                let mut reply = Reply::ask_back(t!(
                    "playing.of_are_here_which_one",
                    all = capital(&count(all.len(), "episode")),
                    of = all[0].of
                ));
                for item in all.iter().take(4) {
                    reply = reply.choice(capital(&item.in_words()), say_for(item));
                }
                if all.len() > 4 {
                    reply = reply.choice(
                        t!("playing.the_newest"),
                        format!("play the last episode of {}", all[0].of),
                    );
                }
                return reply;
            }
        };
        self.start_playing(session, vec![all[at].clone()], play)
    }

    pub(super) fn start_playing(
        &mut self,
        session: &mut Session,
        items: Vec<Item>,
        play: &Play,
    ) -> Reply {
        let (empty, items): (Vec<Item>, Vec<Item>) =
            items.into_iter().partition(|i| i.empty_marker);
        let Some(first) = items.first().cloned() else {
            return Reply::sorry(t!(
                "playing.theres_no_music_in_only_a",
                of = match empty[0].of.is_empty() {
                    true => "those files".to_string(),
                    false => format!("\"{}\"", empty[0].of),
                },
                files = count(empty.len(), "file"),
                count = empty.len()
            ));
        };
        let target = first.path.to_string_lossy().into_owned();
        let Some(app) = self.usual_app_for(&target) else {
            return self.offer_a_player(session, first.kind, play);
        };
        if items
            .iter()
            .take(30)
            .any(|i| tags::needs_more_codecs(&i.path))
            && self.lacks_codecs(&app)
        {
            let plan = Plan::new(
                t!("playing.install_what_plays_these_files"),
                vec![format!("sudo apt-get install -y {CODECS}")],
            );
            let (what, are, them) = match items.len() {
                1 => (t!("playing.this_file"), "is", "it"),
                _ => (t!("playing.these_files"), "are", "them"),
            };
            let text = t!(
                "playing.packed_in_a_way_that_this",
                what = what,
                are = are,
                them = them
            );
            return self.first_this(session, text, plan, play);
        }
        let name = match items.len() {
            // The song and the band first, and the album after them.
            1 => in_a_sentence(&first),
            n if items.iter().any(|i| i.of != first.of) => count(n, "song"),
            n => match first.by.is_empty() {
                true => format!("{}, {}", first.of, count(n, "song")),
                false => t!(
                    "playing.by",
                    of = first.of,
                    by = first.by,
                    songs = count(n, "song")
                ),
            },
        };
        let targets: Vec<String> = items
            .iter()
            .map(|i| i.path.to_string_lossy().into_owned())
            .collect();
        // Two at once is noise.
        self.look_up("playerctl -a pause 2>/dev/null");
        let opened = match targets.len() {
            1 => self.launch_target(&name, &target),
            _ => self.launch_many(&name, &app, &targets),
        };
        // An error comes with its words. Without them it may only be slow.
        let library = app.id.contains("Rhythmbox");
        if !opened.ok && opened.details.is_some() {
            return opened;
        }
        let plays = self.is_it_playing(&first);
        if !opened.ok && !plays {
            return opened;
        }
        if first.kind == Kind::Video && first.number.is_some() && !self.is_private() {
            let mut kept = self.parts.shelf.read();
            kept.seen.insert(first.group.clone(), first.path.clone());
            kept.last_show = first.of.clone();
            if let Err(e) = self.parts.shelf.save(&kept) {
                self.log("WARN", &format!("episode not kept: {e}"));
            }
        }
        // Its window shows a library and not what plays, so it stays behind.
        if plays && library {
            let open = self.windows();
            for window in open.iter().filter(|w| w.is_showing() && w.app == app.name) {
                self.act_on(window.id, "minimize");
            }
            return Reply::say(t!("playing.playing", name = name))
                .choice(t!("playing.pause"), "pause the music")
                .choice(t!("playing.next_song"), "next song")
                .choice(
                    t!("playing.show_the_player"),
                    format!("switch to {}", app.name),
                );
        }
        let text = match plays {
            true => t!("playing.playing", name = name),
            false => t!(
                "playing.is_open_in_press_play_there",
                of = if items.len() == 1 { &name } else { &first.of },
                name = app.name
            ),
        };
        Reply {
            text,
            ..Reply::say("").stepping_aside()
        }
    }

    /// The player's own word for it. It may take a moment to begin.
    fn is_it_playing(&self, item: &Item) -> bool {
        let started = Instant::now();
        let patience = Duration::from_secs(6).min(self.patience);
        loop {
            let said = self.look_up(
                "playerctl -a metadata --format '{{status}} {{xesam:url}} {{title}}' 2>/dev/null",
            );
            let file = item.path.file_name().unwrap_or_default().to_string_lossy();
            let mine = |line: &str| {
                let line = percent_decoded(line);
                line.contains(file.as_ref()) || !item.title.is_empty() && line.contains(&item.title)
            };
            let on: Vec<&str> = said
                .stdout
                .lines()
                .filter(|l| l.starts_with("Playing"))
                .collect();
            // Some players tell nothing but that they play.
            if on.iter().any(|l| mine(l) || l.trim() == "Playing") {
                return true;
            }
            if started.elapsed() >= patience {
                return false;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// A name that stands on the person's own albums, films or shows. That is
    /// all it says, and it says so.
    pub(super) fn known_from_media(&self, question: &str) -> Option<Reply> {
        let asked = super::told::name_asked(question)?;
        let plain = |text: &str| {
            let low = text.to_lowercase();
            low.trim_start_matches("the ").trim().to_string()
        };
        let name = plain(&asked);
        let (items, _) = self.media();
        let theirs: Vec<&Item> = items.iter().filter(|i| plain(&i.by) == name).collect();
        let more = t!("playing.thats_all_i_know_about_them");
        let reply = if let Some(first) = theirs.first() {
            let mut albums: Vec<&str> = theirs.iter().map(|i| i.of.as_str()).collect();
            albums.retain(|album| !album.is_empty());
            albums.sort_unstable();
            albums.dedup();
            let has = match albums.as_slice() {
                [] => count(theirs.len(), "song"),
                [one] => format!("the album {one}, {}", count(theirs.len(), "song")),
                many => t!(
                    "playing.albums",
                    count = many.len(),
                    songs = count(theirs.len(), "song")
                ),
            };
            Reply::say(t!(
                "playing.is_in_your_music",
                by = first.by,
                has = has,
                more = more
            ))
            .choice(t!("playing.play_it"), format!("play {}", first.by))
        } else {
            let of: Vec<&Item> = items.iter().filter(|i| plain(&i.of) == name).collect();
            let first = of.first()?;
            let what = match first.kind {
                Kind::Audio if first.by.is_empty() => "an album in your music".to_string(),
                Kind::Audio => format!("an album by {} in your music", first.by),
                Kind::Video => "in your videos".to_string(),
            };
            Reply::say(t!(
                "playing.is_thats_all_i_know_about",
                of = first.of,
                what = what
            ))
            .choice(t!("playing.play_it"), format!("play {}", first.of))
        };
        Some(reply.choice(
            t!("playing.search_the_web"),
            format!("search the web for {asked}"),
        ))
    }

    /// The song that is on, as the player tells it.
    fn what_plays(&mut self) -> Reply {
        let said = self.look_up(
            "playerctl -a metadata --format '{{status}}\t{{title}}\t{{artist}}\t{{album}}' 2>/dev/null",
        );
        let all: Vec<Vec<&str>> = said
            .stdout
            .lines()
            .map(|line| line.split('\t').map(str::trim).collect())
            .collect();
        let with = |status: &str| {
            all.iter()
                .find(|one| one.len() == 4 && one[0] == status && !one[1].is_empty())
        };
        let (one, paused) = match (with("Playing"), with("Paused")) {
            (Some(one), _) => (one, false),
            (None, Some(one)) => (one, true),
            _ => return Reply::say(t!("playing.nothing_is_playing_right_now")),
        };
        let known = |part: &str| !part.is_empty() && !part.eq_ignore_ascii_case("unknown");
        let mut text = one[1].to_string();
        if known(one[2]) {
            text += &format!(" by {}", one[2]);
        }
        if known(one[3]) {
            text += &format!(", from {}", one[3]);
        }
        let reply = Reply::say(format!(
            "{text}{}.",
            if paused { ". It's paused" } else { "" }
        ));
        match paused {
            true => reply.choice(t!("playing.go_on"), "play the music"),
            false => reply
                .choice(t!("playing.pause"), "pause the music")
                .choice(t!("playing.next_song"), "next song"),
        }
    }

    fn lacks_codecs(&self, app: &App) -> bool {
        // These bring their own.
        let own = ["vlc", "mpv", "celluloid", "haruna", "smplayer", "kodi"];
        let low = app.id.to_lowercase();
        if own.iter().any(|name| low.contains(name)) || low.contains('_') {
            return false;
        }
        let state = self
            .look_up("dpkg-query -W -f='${db:Status-Status}' gstreamer1.0-libav 2>/dev/null; echo");
        state.success() && state.stdout.trim() != "installed"
    }

    fn offer_a_player(&mut self, session: &mut Session, kind: Kind, play: &Play) -> Reply {
        let (what, package) = match kind {
            Kind::Audio => ("music", "rhythmbox"),
            Kind::Video => ("films", "showtime"),
        };
        let plan = Plan::new(
            t!("playing.install_a_player_for", what = what),
            vec![format!("sudo apt-get install -y {package} {CODECS}")],
        );
        let text = t!("playing.i_found_it_but_this_computer", what = what);
        self.first_this(session, text, plan, play)
    }

    /// An album goes to the player at once, in its order.
    fn launch_many(&mut self, name: &str, app: &App, targets: &[String]) -> Reply {
        // Given many files, this one plays the last of them. The first plays
        // now and the others wait behind it.
        if app.id.contains("Rhythmbox") {
            let all: Vec<String> = targets.iter().map(|t| quote(t)).collect();
            let command = format!(
                "rhythmbox-client --clear-queue --play-uri={} --enqueue {}",
                all[0],
                all[1..].join(" ")
            );
            return self.launch_own(name, app, &command);
        }
        if let Some(command) = apps::own_command_for(app, targets) {
            return self.launch_own(name, app, &command);
        }
        let list = std::env::var_os("XDG_RUNTIME_DIR")
            .map_or_else(std::env::temp_dir, Into::into)
            .join("talkos-playing.m3u");
        match std::fs::write(&list, targets.join("\n")) {
            Ok(()) => self.launch_target(name, &list.to_string_lossy()),
            Err(e) => Reply::sorry(t!("playing.i_couldnt_make_a_list_of", e = e)),
        }
    }
}

const CODECS: &str = "gstreamer1.0-libav gstreamer1.0-plugins-ugly";

fn count(n: usize, what: &str) -> String {
    match what {
        "song" => t!("counted.songs", count = n),
        "episode" => t!("counted.episodes", count = n),
        _ => t!("counted.files", count = n),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Shows, albums and films, by name.
fn names(items: &[Item]) -> Vec<String> {
    let mut groups: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    let mut names = Vec::new();
    for item in items.iter().filter(|i| !i.empty_marker) {
        match item.number.is_some() || item.kind == Kind::Audio && !item.of.is_empty() {
            true => groups.entry(&item.group).or_default().push(item),
            false => names.push(item.in_words()),
        }
    }
    let kind = |all: &[&Item]| {
        if all[0].kind == Kind::Video {
            "episode"
        } else {
            "song"
        }
    };
    names.extend(
        groups
            .values()
            .map(|all| format!("{} ({})", all[0].of, count(all.len(), kind(all)))),
    );
    names.sort_by_key(|name| name.to_lowercase());
    names
}

fn summary(items: &[Item]) -> String {
    let some = |kind: Kind, numbered: Option<bool>| {
        items
            .iter()
            .filter(|i| {
                !i.empty_marker
                    && i.kind == kind
                    && numbered.is_none_or(|n| i.number.is_some() == n)
            })
            .count()
    };
    let parts: Vec<String> = [
        (some(Kind::Audio, None), "song"),
        (some(Kind::Video, Some(true)), "episode"),
        (some(Kind::Video, Some(false)), "film"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| count(n, what))
    .collect();
    match () {
        _ if parts.is_empty() => String::new(),
        _ if parts[0].starts_with("1 ") => {
            t!("playing.there_is", parts = everyday::together(&parts))
        }
        _ => t!("playing.there_are", parts = everyday::together(&parts)),
    }
}
