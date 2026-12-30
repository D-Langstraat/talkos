//! "Get me a picture of a grass field."
//!
//! A free picture from the web, with no model needed: only the words of what
//! should be on it go out, and the answer says where it is from and who made
//! it. It is only shown: nothing from the web lands in their folders until they
//! say so. What shows it lies in a place of my own for a while.

use super::engine::{Assistant, OnProgress};
use super::everyday;
use super::looked_up::words_for;
use super::reply::{InSight, Progress, Reply};
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::core::picture_site::{self, From, Picture};
use crate::core::settings::LookUp;
use crate::core::stores;
use crate::core::web_page::{self, Trouble};
use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// As many as one wish may bring.
const MOST: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Wish {
    /// "grass field"
    of: String,
    /// "desktop", "my garden folder"
    place: Option<String>,
    count: usize,
    /// "jpg" or "png", when one was asked for.
    ending: Option<&'static str>,
    /// It becomes the background.
    background: bool,
    /// They may well mean one of their own.
    or_theirs: bool,
    /// They said that it should be kept, and not only seen.
    saves: bool,
}

/// What was found for a wish, for "another one".
#[derive(Debug, Clone)]
pub(super) struct Shown {
    wish: Wish,
    rest: Vec<Picture>,
    /// Where they lie now.
    places: Vec<PathBuf>,
    /// Nothing else was said since.
    fresh: bool,
}

/// For so long, and no more than this altogether.
const DAYS: u64 = 30;
const MOST_BYTES: u64 = 200 * 1024 * 1024;
/// A button that keeps all of them.
const KEEP_ALL: &str = "save all of these pictures to ";

const PICTURES: &[&str] = &[
    "picture",
    "pictures",
    "pic",
    "pics",
    "photo",
    "photos",
    "photograph",
    "photographs",
    "image",
    "images",
    "jpg",
    "jpgs",
    "jpeg",
    "jpegs",
    "png",
    "pngs",
    "wallpaper",
    "wallpapers",
];
const GETS: &[&str] = &[
    "get", "fetch", "grab", "download", "bring", "give", "need", "want", "find", "search", "show",
    "look", "put", "place", "save", "send", "have",
];
/// Somebody has to make these.
const MAKES: &[&str] = &[
    "draw", "paint", "make", "create", "generate", "design", "sketch", "take", "edit", "crop",
    "resize", "rotate", "convert", "turn", "delete", "remove", "move", "rename", "copy", "open",
    "print", "analyze", "describe", "shrink",
];
/// Here something else begins, after what is on the picture.
const THEN: &[&str] = &[
    "and", "from", "on", "onto", "in", "into", "to", "for", "as", "that", "which", "so", "then",
    "please", "with",
];

fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    if text.lines().count() > 1 || text.contains(['/', '~', '|']) {
        return None;
    }
    let own = words_of(text);
    let low: Vec<String> = own.iter().map(|w| w.to_lowercase()).collect();
    if low.len() > 30 {
        return None;
    }
    let is = |w: &String, any: &[&str]| any.contains(&w.as_str());
    let noun = low.iter().position(|w| is(w, PICTURES))?;
    let verb = low[..noun].iter().position(|w| is(w, GETS));
    if low[..noun].iter().any(|w| is(w, MAKES)) || low[..noun].contains(&"how".to_string()) {
        return None;
    }
    // "A jpg image of", "pictures and photos of".
    let mut after = noun + 1;
    while low
        .get(after)
        .is_some_and(|w| is(w, PICTURES) || w == "file")
    {
        after += 1;
    }
    let of = low
        .get(after)
        .is_some_and(|w| w == "of" || w == "showing" || w == "with");
    // "A picture of a barn" alone is a wish too, "get a barn picture" as well.
    let (from, to) = match (of, verb) {
        (true, _) => {
            let end = low[after + 1..]
                .iter()
                .enumerate()
                .position(|(at, w)| at > 0 && is(w, THEN) && !goes_on(&low[after + 1..], at));
            (after + 1, end.map_or(low.len(), |end| after + 1 + end))
        }
        (false, Some(verb)) => (verb + 1, noun),
        (false, None) => return None,
    };
    let small = [
        "a",
        "an",
        "the",
        "some",
        "me",
        "us",
        "nice",
        "good",
        "free",
        "beautiful",
        "pretty",
        "random",
        "any",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "few",
        "couple",
        "of",
        "up",
        "for",
        "jpg",
        "jpeg",
        "png",
        "high",
        "quality",
        "resolution",
        "big",
        "large",
        "hd",
        "4k",
        "cool",
        "stock",
    ];
    let start = (from..to).find(|at| !is(&low[*at], &small) && low[*at].parse::<u32>().is_err())?;
    let of_what = own[start..to].join(" ");
    let theirs = [
        "my", "mine", "our", "ours", "your", "this", "that", "these", "those", "it", "them",
        "screen", "desktop", "me", "myself", "us", "last", "latest", "newest", "all",
    ];
    // "A plain white wallpaper" is a color.
    let plain = [
        "plain", "solid", "dark", "light", "deep", "bright", "pale", "simple", "all", "and",
        "single", "color", "colored", "navy", "sky",
    ];
    let only_a_color = low[start..to]
        .iter()
        .all(|w| is(w, &plain) || everyday::is_a_color(w));
    if of_what.is_empty()
        || only_a_color
        || to - start > 8
        || low[start..to].iter().any(|w| is(w, &theirs))
        // "Find the pictures from May" are theirs.
        || !of && low[..noun].iter().any(|w| ["the", "my", "our", "your", "all", "every", "each"].contains(&w.as_str()))
    {
        return None;
    }
    let all = low.join(" ");
    let web = [
        "web",
        "online",
        "internet",
        "download",
        "free",
        "commons",
        "wikimedia",
    ];
    let number = low[..from.max(noun)].iter().find_map(|w| {
        let names = [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        ];
        w.parse()
            .ok()
            .or_else(|| names.iter().position(|n| n == w).map(|at| at + 1))
    });
    let many = low[noun].ends_with('s') && !low[noun].eq("pics of");
    let count = number.unwrap_or(if many { 3 } else { 1 });
    let background = low
        .iter()
        .any(|w| w.starts_with("wallpaper") || w == "background")
        && (all.contains("as my") || all.contains("as the") || all.contains("it my"));
    let first = verb.map(|at| low[at].as_str()).unwrap_or_default();
    let place = place_in(&own[noun..], &low[noun..]);
    let keeps = ["download", "save", "keep", "store"];
    Some(Wish {
        saves: place.is_some() || low.iter().any(|w| is(w, &keeps)),
        of: of_what,
        place,
        count: count.clamp(1, MOST),
        ending: ending_in(&low),
        background,
        or_theirs: ["find", "show", "search", "look", "send", "have"].contains(&first)
            && !low.iter().any(|w| is(w, &web)),
    })
}

/// "A cat on a roof" goes on, "a cat on the desktop" says where it goes.
fn goes_on(low: &[String], at: usize) -> bool {
    let next = low.get(at + 1).map(String::as_str).unwrap_or_default();
    match low[at].as_str() {
        "and" => {
            GETS.iter()
                .chain(MAKES)
                .chain(&["set", "use", "store"])
                .all(|verb| *verb != next)
                && next != "it"
        }
        "on" | "in" | "with" | "onto" | "to" => {
            let rest = low[at + 1..].join(" ");
            ![
                "my ",
                "the desktop",
                "desktop",
                "the folder",
                "the pictures",
                "documents",
                "pictures",
            ]
            .iter()
            .any(|own| rest.starts_with(own))
                && !rest.contains("folder")
        }
        _ => false,
    }
}

fn ending_in(low: &[String]) -> Option<&'static str> {
    low.iter().find_map(|w| match w.as_str() {
        "jpg" | "jpgs" | "jpeg" | "jpegs" => Some("jpg"),
        "png" | "pngs" => Some("png"),
        _ => None,
    })
}

/// "Desktop", "garden" of "in my garden folder".
fn place_in(own: &[String], low: &[String]) -> Option<String> {
    let at = (1..low.len()).rev().find(|at| {
        ["on", "onto", "in", "into", "to"].contains(&low[*at].as_str()) && !goes_on(low, *at)
    })?;
    let skip = [
        "my",
        "the",
        "folder",
        "called",
        "named",
        "please",
        "directory",
    ];
    let name: Vec<&str> = own[at + 1..]
        .iter()
        .take_while(|w| !["and", "then", "as", "so"].contains(&w.to_lowercase().as_str()))
        .map(String::as_str)
        .filter(|w| !skip.contains(&w.to_lowercase().as_str()))
        .collect();
    (!name.is_empty() && name.len() <= 4).then(|| name.join(" "))
}

/// Whether pictures he gets open right away: "always open the pictures you
/// get", "just show me pictures here, don't open them".
pub(super) fn open_or_only_show(text: &str) -> Option<bool> {
    let low = words_of(text).join(" ").to_lowercase();
    let words: Vec<&str> = low.split(' ').collect();
    let has = |any: &[&str]| words.iter().any(|word| any.contains(word));
    let part = |any: &[&str]| any.iter().any(|part| low.contains(part));
    // "Open pictures with that program from now on" is another setting.
    if has(&["with", "using"]) {
        return None;
    }
    // All of them are meant, and none in particular.
    if words.len() > 16 || !has(&["pictures", "photos", "images"]) || !has(OPENS) {
        return None;
    }
    let from_now_on = has(&["always", "never", "don't", "stop", "instead", "immediately"])
        || part(&[
            "right away",
            "every time",
            "each time",
            "from now on",
            "you get",
            "you fetch",
            "you download",
        ]);
    let here = part(&[
        "in the chat",
        "in the answer",
        "in your answer",
        "right here",
    ]);
    let not = has(&["don't", "never", "stop", "without", "instead"]) || part(&["do not"]);
    if !from_now_on && !here {
        return None;
    }
    let show_only = !words
        .iter()
        .any(|w| w.starts_with("open") || *w == "viewer");
    // "The images you get in Downloads" are some that are there.
    if show_only && !here
        || low.contains(" in my ")
        || low.replace("instead of", "").contains(" of ")
    {
        return None;
    }
    // "Open pictures instead of only showing them."
    let open_first = low.starts_with("open") || low.starts_with("always open");
    Some(open_first || !here && !not)
}

const OPENS: &[&str] = &[
    "open", "opens", "opening", "opened", "show", "showing", "viewer",
];

/// "Another one", right after a picture. Later on it has to name a picture,
/// because by then it may be another one of anything.
fn wants_another(text: &str, fresh: bool) -> bool {
    let low = words_of(text).join(" ").to_lowercase();
    let low = low.strip_suffix(" please").unwrap_or(&low);
    [
        "another one",
        "another",
        "a different one",
        "different one",
        "another picture",
        "a different picture",
        "one more",
        "not that one",
        "i don't like it",
        "try another",
        "try another one",
        "show me another one",
        "get me another one",
        "get another one",
    ]
    .contains(&low)
        && (fresh || low.contains("picture"))
}

impl Assistant {
    /// "Another picture", while there is a wish to find another one for.
    pub(super) fn wants_another_picture(&self, text: &str) -> bool {
        self.pictures_found.is_some() && wants_another(text, false)
    }

    pub(super) fn about_getting_a_picture(
        &mut self,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if let Some(mut shown) = self.pictures_found.take() {
            if wants_another(text, shown.fresh) {
                return Some(self.bring_pictures(shown.wish, shown.rest, progress));
            }
            if let Some(place) = text.strip_prefix(KEEP_ALL) {
                let reply = self.save_all(&shown.places, place.trim_matches('"'));
                self.pictures_found = Some(shown);
                return Some(reply);
            }
            shown.fresh = false;
            self.pictures_found = Some(shown);
        }
        let once = text.strip_prefix(ONCE).map(str::trim);
        let wish = understand(once.unwrap_or(text))?;
        if once.is_none() && wish.or_theirs && self.has_one_like(&wish.of) {
            return None;
        }
        let theirs: Vec<String> = self.their_words();
        let Some(words) = words_for(&wish.of, &theirs) else {
            return Some(Reply::sorry(t!("looked_up.that_stays_here")));
        };
        if once.is_none() && self.settings.web.look_up != LookUp::Always {
            return Some(
                Reply::say(t!(
                    "get_picture.i_can_get",
                    source = From::Commons.name(),
                    second = From::Openverse.name(),
                    words = words
                ))
                .choice(t!("get_picture.get_it"), [ONCE, text].join(" "))
                .choice(
                    t!("looked_up.always"),
                    "always look things up without asking me",
                ),
            );
        }
        progress(Progress::Doing(t!(
            "looked_up.searching",
            source = From::Commons.name(),
            words = words
        )));
        let site = self.parts.pictures_from.clone();
        let busy = t!("get_picture.still_at_it", source = From::Commons.name());
        let gave = web_page::patiently(
            &site,
            || progress(Progress::Doing(busy.clone())),
            || picture_site::search(&site, &words),
        );
        // One yes was for both, and the other one hears the same words. It is
        // asked too when none of these looks like it.
        let gave = match gave {
            Ok(gave) if picture_site::is_good(&gave, &words) => Ok(gave),
            // Without a line there is no other site either.
            Err(Trouble::Unreachable(e)) => Err(Trouble::Unreachable(e)),
            first => {
                let second = self.parts.pictures_second.clone();
                progress(Progress::Doing(t!(
                    "looked_up.searching",
                    source = From::Openverse.name(),
                    words = words
                )));
                match picture_site::search_second(&second, &words) {
                    Ok(other) if !other.pictures.is_empty() => Ok(match first {
                        Ok(first) => picture_site::together(first, other, &words),
                        Err(_) => other,
                    }),
                    other => {
                        if let Err(e) = other {
                            self.log("WARN", &format!("no pictures from the second: {e}"));
                        }
                        first
                    }
                }
            }
        };
        let gave = match gave {
            Ok(gave) => gave,
            Err(trouble) => {
                let reply = self.no_pictures(&trouble);
                let again = match self.settings.web.look_up {
                    LookUp::Always => once.unwrap_or(text).to_string(),
                    _ => [ONCE, once.unwrap_or(text)].join(" "),
                };
                return Some(reply.choice(t!("cloud_voice.try_again"), again).choice(
                    t!("looked_up.search_the_web"),
                    format!("search the web for {} pictures", wish.of),
                ));
            }
        };
        if !gave.left_out.is_empty() {
            self.log("INFO", &format!("pictures left out: {:?}", gave.left_out));
        }
        Some(self.bring_pictures(wish, gave.pictures, progress))
    }

    /// One of their own that is called like that.
    fn has_one_like(&self, of: &str) -> bool {
        let words: Vec<String> = words_of(of).iter().map(|w| w.to_lowercase()).collect();
        let Some(folder) = self.known_folder("pictures") else {
            return false;
        };
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        files.take(5000).any(|file| {
            let name = file.file_name().to_string_lossy().to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        })
    }

    fn no_pictures(&mut self, trouble: &Trouble) -> Reply {
        self.log("WARN", &format!("no pictures: {trouble}"));
        Reply::sorry(match trouble {
            Trouble::Unreachable(_) => {
                t!("get_picture.cant_reach", source = From::Commons.name())
            }
            Trouble::Busy(_) => t!("get_picture.too_busy", source = From::Commons.name()),
            _ => t!("get_picture.no_answer", source = From::Commons.name()),
        })
    }

    fn bring_pictures(
        &mut self,
        wish: Wish,
        mut found: Vec<Picture>,
        progress: OnProgress,
    ) -> Reply {
        if found.is_empty() {
            return Reply::say(t!("get_picture.nothing_there", of = wish.of)).choice(
                t!("looked_up.search_the_web"),
                format!("search the web for {} pictures", wish.of),
            );
        }
        let folder = match (&wish.place, wish.saves && !wish.background) {
            (_, false) => match a_place_to_show(self.is_private()) {
                Ok(folder) => Some(folder),
                Err(e) => return Reply::sorry(t!("get_picture.not_saved", e = e)),
            },
            (Some(place), true) => self.the_folder(place),
            // Where everything goes that he keeps for them.
            (None, true) => self.save_button().map(|(_, folder)| folder),
        };
        let Some(folder) = folder else {
            let place = wish.place.unwrap_or_default();
            return Reply::missed(t!("make.i_cant_find_a_folder_called", place = place));
        };
        if let Some(no) = self.shut_out(&folder, false) {
            return no;
        }
        let mut kept: Vec<(PathBuf, Picture)> = Vec::new();
        let mut trouble = None;
        while kept.len() < wish.count && !found.is_empty() {
            let next = found.remove(0);
            progress(Progress::Doing(t!(
                "get_picture.fetching",
                title = next.title
            )));
            let (bytes, ending) = match picture_site::fetch(&next) {
                Ok(got) => got,
                // The next one may come. Without a line none does.
                Err(e @ (Trouble::Unreachable(_) | Trouble::Busy(_))) => {
                    trouble = Some(e);
                    break;
                }
                Err(e) => {
                    trouble = Some(e);
                    continue;
                }
            };
            if wish.ending.is_some_and(|wanted| wanted != ending) {
                continue;
            }
            match save_beside(&folder, &wish.of, ending, &bytes) {
                Ok(path) => kept.push((path, next)),
                Err(e) => return Reply::sorry(t!("get_picture.not_saved", e = e)),
            }
        }
        if kept.is_empty() {
            return match trouble {
                Some(trouble) => self.no_pictures(&trouble),
                None => Reply::say(t!("get_picture.nothing_there", of = wish.of)),
            };
        }
        self.here_they_are(wish, kept, found)
    }

    fn here_they_are(
        &mut self,
        wish: Wish,
        kept: Vec<(PathBuf, Picture)>,
        rest: Vec<Picture>,
    ) -> Reply {
        let first = kept[0].0.clone();
        let shown = paths::friendly(&first);
        let folder = first.parent().map(paths::friendly).unwrap_or_default();
        let saved = wish.saves && !wish.background;
        let says = match kept.as_slice() {
            [_] if !saved => t!("get_picture.only_shown").to_string(),
            many if !saved => t!("get_picture.they_are_only_shown", count = many.len()),
            [_] => t!("get_picture.here_it_is", shown = shown),
            many => t!(
                "get_picture.here_they_are",
                count = many.len(),
                folder = folder
            ),
        };
        // Whose it is stays in sight.
        let mut whose: Vec<String> = kept.iter().map(|(_, one)| one.by_whom()).collect();
        whose.retain(|one| !one.is_empty());
        whose.dedup();
        let credit = [&[kept[0].1.from.name().to_string()], whose.as_slice()].concat();
        let in_sight: Vec<InSight> = kept
            .iter()
            .map(|(path, one)| InSight {
                path: path.to_string_lossy().into_owned(),
                what: one.title.clone(),
            })
            .collect();
        let about: Vec<String> = kept
            .iter()
            .map(|(path, one)| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let name = if saved { &*name } else { "" };
                [name, &one.title, &one.by, &one.terms, &one.page]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n  ")
            })
            .collect();
        let mut reply = match saved {
            true => {
                let undo = kept
                    .iter()
                    .map(|(path, _)| format!("gio trash -- {}", quote(&path.to_string_lossy())))
                    .collect();
                self.remember_change(&says, format!("got {shown}"), Vec::new(), undo)
            }
            // There is nothing to take back.
            false => Reply::say(says),
        };
        if !reply.ok {
            return reply;
        }
        reply = reply.for_anyone();
        // Behind the line that says whose it is.
        reply.all_details = Some(about.join("\n\n"));
        reply.credit = Some(credit.join(" \u{b7} "));
        reply.pictures = in_sight;
        for (path, _) in kept.iter().rev() {
            self.at_hand.note(path);
        }
        if wish.background {
            let set = self.use_picture(&first);
            let mut whole = reply;
            whole.ok = set.ok;
            whole.text = set.text;
            whole.choices = set.choices;
            return whole;
        }
        if kept.len() == 1 {
            let opened = self.settings.web.open_pictures
                && self.launch_target(&shown, &first.to_string_lossy()).ok;
            reply.step_aside = opened;
            // The two ways to save it come beside this one by themselves.
            let open = format!("open {}", first.display());
            reply = reply.choice(t!("get_picture.open_it"), open);
        } else if let Some((name, folder)) = self.save_button().filter(|_| !saved) {
            reply = reply.choice(
                t!("get_picture.save_all_to", folder = name),
                format!("{KEEP_ALL}\"{}\"", paths::friendly(&folder)),
            );
        }
        self.pictures_found = Some(Shown {
            wish,
            rest,
            places: kept.into_iter().map(|(path, _)| path).collect(),
            fresh: true,
        });
        reply
    }

    fn save_all(&mut self, places: &[PathBuf], folder: &str) -> Reply {
        let folder = paths::expand_home(folder);
        if let Some(no) = self.shut_out(&folder, false) {
            return no;
        }
        let mut kept = Vec::new();
        for place in places {
            match super::save_it::copy_into(place, &folder) {
                Ok(copy) => kept.push(copy),
                Err(e) => return Reply::sorry(t!("get_picture.not_saved", e = e)),
            }
        }
        let undo = kept.iter().map(|copy| super::as_background::without(copy));
        let undo = undo.collect();
        let folder = paths::friendly(&folder);
        let says = t!(
            "get_picture.here_they_are",
            count = kept.len(),
            folder = folder
        );
        self.remember_change(
            &says,
            format!("saved pictures in {folder}"),
            Vec::new(),
            undo,
        )
    }

    pub(super) fn set_open_pictures(&mut self, open: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.web.open_pictures = open;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match open {
            true => t!("get_picture.they_open"),
            false => t!("get_picture.they_stay_here"),
        })
    }

    /// Other sites, for tests.
    pub fn gets_pictures_from(&mut self, site: &str) {
        self.parts.pictures_from = site.to_string();
    }

    pub fn then_gets_pictures_from(&mut self, site: &str) {
        self.parts.pictures_second = site.to_string();
    }
}

/// In front of a wish that got its yes.
const ONCE: &str = "yes, from the web:";

impl Picture {
    fn by_whom(&self) -> String {
        match (self.by.is_empty(), self.terms.is_empty()) {
            (false, false) => format!("{}, {}", self.by, self.terms),
            (false, true) => self.by.clone(),
            (true, _) => self.terms.clone(),
        }
    }
}

/// In front of a folder that goes with its private chat.
const PRIVATE: &str = "private-";

/// What was shown in a private chat is gone when the chat is.
pub(super) fn forget_private_ones() {
    let all = std::fs::read_dir(stores::at("shown"));
    for one in all.into_iter().flatten().flatten() {
        if one.file_name().to_string_lossy().starts_with(PRIVATE) {
            let _ = std::fs::remove_dir_all(one.path());
        }
    }
}

/// A new folder of my own, so that a picture has a plain name in it. Those
/// from long ago go first.
fn a_place_to_show(private: bool) -> std::io::Result<PathBuf> {
    let all = stores::at("shown");
    paths::create_private_dir(&all)?;
    tidy(&all, DAYS, MOST_BYTES);
    if !private {
        // Left by one that was cut off.
        forget_private_ones();
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let name = now.as_millis().to_string();
    let folder = all.join(match private {
        true => [PRIVATE, &name].concat(),
        false => name,
    });
    paths::create_private_dir(&folder)?;
    Ok(folder)
}

/// Only what lies in there, and that is all mine.
fn tidy(all: &Path, days: u64, most: u64) {
    let mut folders: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(all)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let files = std::fs::read_dir(entry.path()).ok()?.flatten();
            let size = files.filter_map(|f| Some(f.metadata().ok()?.len())).sum();
            Some((entry.metadata().ok()?.modified().ok()?, size, entry.path()))
        })
        .collect();
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.0));
    let mut together = 0;
    for (when, size, folder) in folders {
        together += size;
        let old = when
            .elapsed()
            .is_ok_and(|age| age > Duration::from_secs(days * 24 * 3600));
        if old || together > most {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Never on top of something that is there.
fn save_beside(folder: &Path, of: &str, ending: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let name: String = of
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -'".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(60)
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    for n in 1..1000 {
        let file = match n {
            1 => format!("{name}.{ending}"),
            n => format!("{name} ({n}).{ending}"),
        };
        let path = folder.join(file);
        let new = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        match new {
            Ok(mut file) => {
                if let Err(e) = std::io::Write::write_all(&mut file, bytes) {
                    // Half a picture is none. It was made a moment ago, here.
                    let _ = std::fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_only_shown_goes_after_a_while() {
        let all = tempfile::tempdir().unwrap();
        for name in ["1", "2", "3"] {
            std::fs::create_dir(all.path().join(name)).unwrap();
            std::fs::write(all.path().join(name).join("a.png"), [0; 100]).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        tidy(all.path(), DAYS, 250);
        let left = |name: &str| all.path().join(name).is_dir();
        assert!(!left("1") && left("2") && left("3"));
        tidy(all.path(), 0, MOST_BYTES);
        std::thread::sleep(Duration::from_millis(1100));
        tidy(all.path(), 0, MOST_BYTES);
        assert!(!left("2") && !left("3"));
    }

    #[test]
    fn only_who_says_so_gets_a_file() {
        for (said, saves) in [
            ("find a picture of a red barn", false),
            ("get me a picture of a red barn", false),
            ("show me pictures of a harbor", false),
            ("download a picture of a red barn", true),
            ("save a picture of a red barn", true),
            ("put a picture of a sailboat on my desktop", true),
        ] {
            assert_eq!(understand(said).unwrap().saves, saves, "{said}");
        }
    }

    #[test]
    fn a_wish_for_a_picture_is_understood_however_it_is_said() {
        for (text, of) in [
            ("get me a picture of a grass field", "grass field"),
            (
                "download a jpg of an old lighthouse to my desktop",
                "old lighthouse",
            ),
            ("can you find some nice photos of red pandas", "red pandas"),
            (
                "i need three pictures of clouds in my pictures folder",
                "clouds",
            ),
            (
                "could you grab an image of a steam train please",
                "steam train",
            ),
            ("put a picture of a sailboat on my desktop", "sailboat"),
            (
                "a photo of the northern lights as my background",
                "northern lights",
            ),
            ("fetch me a beach picture", "beach"),
            ("i want a wallpaper of the milky way", "milky way"),
            ("pic of a hedgehog", "hedgehog"),
        ] {
            let wish = understand(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(wish.of, of, "{text}: {wish:?}");
        }
    }

    #[test]
    fn whether_they_open_right_away_is_theirs_to_say() {
        for (text, open) in [
            ("always open the pictures you get", true),
            ("open pictures right away", true),
            ("open pictures instead of only showing them", true),
            ("I want photos to open in the viewer every time", true),
            ("don't open pictures right away", false),
            ("stop opening the images you download", false),
            ("show me the pictures in the chat instead", false),
            ("just show pictures right here", false),
        ] {
            assert_eq!(open_or_only_show(text), Some(open), "{text}");
        }
        for text in [
            "open my pictures",
            "open the pictures in my downloads right away",
            "always show me pictures of cats",
            "show me pictures of boats",
            "don't delete my photos",
            "open the photo",
        ] {
            assert_eq!(open_or_only_show(text), None, "{text}");
        }
    }

    #[test]
    fn what_is_about_their_own_is_no_wish_for_one() {
        for text in [
            "open my pictures",
            "delete the picture of the dog",
            "draw me a picture of a cat",
            "send the photo to anna",
            "find my photos from june",
            "show my pictures",
            "what's in this picture",
            "move the picture of the lake to documents",
            "how do i take a picture of my screen",
            "get rid of the picture on my desktop",
            "i have a picture of my sister on the desktop",
            "put my pictures on the desktop",
            "search for a file called photo of us",
            "i want a plain white wallpaper",
            "give me a dark blue wallpaper",
            "i want every jpg in there twice",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
