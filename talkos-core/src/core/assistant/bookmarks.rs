// ============================================================================
// File: talkos-core/src/core/assistant/bookmarks.rs
// Module: Bookmarks in Files
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lists and changes the bookmarks in the side of Files: "add the shared folder
// as a bookmark", "pin that folder to the sidebar", "what are my bookmarks".
// It also connects the folder that a virtual machine shares.
//
//   - The file: Files keeps them in a small file, one on a line: where it is,
//     and what it is called when that is not the folder's own name.
//   - Careful: lines that are not about what was asked stay as they are, also
//     when they point to somewhere else.
//   - How it fits in: the engine calls understand() and bookmarks(), and for
//     the shared folder connects_the_share() and connect_the_share(). Each
//     change to the bookmarks can be undone.
//   - Limit: a request with a word like "page" or "tab" is left to others,
//     because browsers have bookmarks too.
// ============================================================================

use super::engine::{ask_permission, Assistant, OnProgress, Pending, Session};
use super::reply::Reply;
use crate::core::exec::plan::{quote, Plan, Undo};
use crate::t;
use std::path::{Path, PathBuf};

/// What they want with the bookmarks.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    /// To see all of them.
    List,
    /// A new one for this folder, in their words, with a name if they gave one.
    Add {
        folder: String,
        name: Option<String>,
    },
    /// The one to take away, in their words.
    Remove(String),
    Rename {
        what: String,
        to: String,
    },
}

/// What people call the side of a file manager, here and elsewhere.
const THE_SIDE: &[&str] = &[
    "side bar of the file manager",
    "side bar of files",
    "sidebar of the file manager",
    "sidebar of files",
    "sidebar in files",
    "side bar in files",
    "files sidebar",
    "files' sidebar",
    "file manager sidebar",
    "file manager's sidebar",
    "left side of the file manager",
    "left side of files",
    "side of files",
    "side of the file manager",
    "sidebar",
    "side bar",
    "side panel",
    "quick access",
    "favorites",
    "favourites",
    "bookmarks bar",
    "bookmark list",
    "list of bookmarks",
    "bookmarks list",
    "bookmarks",
    "bookmark",
];
// What may stand before the order without changing it.
const POLITE: &[&str] = &[
    "please",
    "hey",
    "paco",
    "ok",
    "okay",
    "can you",
    "could you",
    "would you",
    "will you",
    "can i",
    "could i",
    "can we",
    "help me",
    "i want to",
    "i'd like to",
    "id like to",
    "i would like to",
    "i need to",
    "i want",
    "i'd like",
    "i need",
    "let's",
    "lets",
    "just",
    "now",
    "to",
];
/// Sites and pages have bookmarks of their own, in the browser.
const IN_A_BROWSER: &[&str] = &[
    "page", "tab", "site", "website", "browser", "firefox", "chrome", "chromium", "url", "http",
    "https", "webpage", "link", "article", "video",
];

// ============================================================================
// Internal Helpers: Reading
// ============================================================================

/// Returns the text without any of these words at its beginning. It goes on
/// until none fits any more. `starts` has to be in small letters.
fn off_the_front<'a>(mut text: &'a str, starts: &[&str]) -> &'a str {
    loop {
        text = text.trim_start_matches([' ', ',', ':']);
        let rest = starts.iter().find_map(|start| {
            let head = text.get(..start.len())?;
            let rest = &text[start.len()..];
            let whole = rest.is_empty() || rest.starts_with([' ', ',', ':']);
            (head.eq_ignore_ascii_case(start) && whole).then_some(rest)
        });
        match rest {
            Some(rest) => text = rest,
            None => return text,
        }
    }
}

/// Where a phrase stands as whole words, whatever the case.
///
/// Returns its beginning and its end, in bytes. `words` has to be in small
/// letters.
fn find_words(text: &str, words: &str) -> Option<(usize, usize)> {
    // Only ASCII letters change here, so the places in `low` are the same as in
    // `text`.
    let low = text.to_ascii_lowercase();
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    low.match_indices(words).map(|(at, _)| at).find_map(|at| {
        let end = at + words.len();
        let fits = edge(low[..at].chars().next_back()) && edge(low[end..].chars().next());
        fits.then_some((at, end))
    })
}

/// Without the words for the side of Files, and what leads up to them.
///
/// None when the text names no such place.
fn without_the_side(text: &str) -> Option<String> {
    let (at, end) = THE_SIDE.iter().find_map(|name| find_words(text, name))?;
    let mut before = text[..at].trim_end();
    loop {
        let last = before.rsplit(' ').next().unwrap_or_default().to_lowercase();
        let glue = [
            "a", "an", "the", "my", "as", "to", "in", "on", "into", "onto", "from", "of", "new",
            "at", "it", "its", "like",
        ];
        // "Bookmark it" and "put it in the sidebar" keep their "it".
        if last.is_empty() || last == "it" || !glue.contains(&last.as_str()) {
            break;
        }
        before = before[..before.len() - last.len()].trim_end();
    }
    let after = off_the_front(
        &text[end..],
        &[
            "for",
            "to",
            "of",
            "in files",
            "in the file manager",
            "that goes to",
            "which goes to",
        ],
    );
    Some(format!("{before} {}", after.trim()).trim().to_string())
}

/// A folder as it was said, without the words that only say that it is one.
fn bare(folder: &str) -> String {
    let text = off_the_front(folder.trim(), &["for", "to", "the", "my", "a", "of"]);
    text.trim_end_matches(['.', '!', '?', ',', ' '])
        .trim_matches(['"', '\''])
        .trim()
        .to_string()
}

/// "called Work", "and name it Work", "as Work".
///
/// Returns the folder and the name. Without such words the whole text is the
/// folder.
fn take_name(text: &str) -> (String, Option<String>) {
    for lead in [
        "and call it",
        "and name it",
        "call it",
        "name it",
        "with the name",
        "called",
        "named",
        "as",
    ] {
        if let Some((at, end)) = find_words(text, lead) {
            let name = bare(&text[end..]);
            if at > 0 && !name.is_empty() {
                let folder = text[..at].trim_end_matches([' ', ',']);
                return (folder.to_string(), Some(name));
            }
        }
    }
    (text.to_string(), None)
}

/// Reads a request about bookmarks, or returns None when the message is about
/// something else.
///
/// The first word decides which kind it is. Then the words for the sidebar and
/// the small words are taken off, and what is left is the folder.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let text = text.trim().replace('\u{2019}', "'");
    let text = text.trim_end_matches(['.', '!', '?', ' ']);
    if text.len() > 200 || text.contains('\n') {
        return None;
    }
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| IN_A_BROWSER.contains(w)) {
        return None;
    }
    let side = THE_SIDE.iter().find_map(|name| find_words(text, name))?;
    let said_bookmark = low.contains("bookmark");
    let order = off_the_front(text, POLITE);
    let first = order.split(' ').next()?.to_ascii_lowercase();
    match first.as_str() {
        "what" | "which" | "show" | "list" | "do" | "see" | "what's" | "whats" => {
            // "Show the music folder in the sidebar" adds one.
            let left = without_the_side(order)?;
            let left = off_the_front(
                &left,
                &[
                    "what", "which", "show", "list", "me", "all", "are", "do", "i", "have", "is",
                    "see", "what's", "whats", "there", "my", "the", "folders", "in", "on", "of",
                    "files", "got", "any",
                ],
            );
            match left.is_empty() {
                true => Some(Wish::List),
                false if first == "show" => add(left),
                false => None,
            }
        }
        "bookmarks" if words.len() == 1 => Some(Wish::List),
        "my" if low == "my bookmarks" => Some(Wish::List),
        "remove" | "delete" | "take" | "drop" | "unpin" | "unbookmark" | "get" | "clear" => {
            let rest = off_the_front(
                &order[first.len()..],
                &["rid of", "off", "out", "away", "the", "my"],
            );
            let what = bare(&without_the_side(rest)?);
            let what = off_the_end(&what, &["out of", "off", "from", "away", "out"]);
            (!what.is_empty()).then_some(Wish::Remove(what))
        }
        "rename" | "call" | "change" => {
            let rest = off_the_front(&order[first.len()..], &["the name of", "the", "my"]);
            let by = [" to ", " into ", " as "].iter().find_map(|to| {
                rest.to_ascii_lowercase()
                    .find(to)
                    .map(|at| (at, at + to.len()))
            });
            let (what, to) = match by {
                Some((at, end)) => {
                    let what = &rest[..at];
                    let what = without_the_side(what).unwrap_or_else(|| what.to_string());
                    (bare(&what), bare(&rest[end..]))
                }
                // "Call the share bookmark Films"
                None => {
                    let before = bare(text.get(..side.0)?);
                    let what = bare(off_the_front(off_the_front(&before, POLITE), &["call"]));
                    (what, bare(&text[side.1..]))
                }
            };
            (!what.is_empty() && !to.is_empty()).then_some(Wish::Rename { what, to })
        }
        "bookmark" => add(&order[first.len()..]),
        "add" | "put" | "pin" | "make" | "create" | "save" | "set" | "stick" | "keep" | "place"
        | "have" | "get's" | "turn" | "include" | "use" => {
            let rest = without_the_side(&order[first.len()..])?;
            let rest = off_the_front(&rest, &["up"]);
            add(&off_the_end(rest, &["into", "show up", "up", "there"]))
        }
        // "I want my music in the sidebar"
        _ if text.len() != order.len() && (said_bookmark || side.0 > 0) => {
            add(&without_the_side(order)?)
        }
        _ => None,
    }
}

/// Returns the text without any of these words at its end. It goes on until
/// none fits any more.
fn off_the_end(text: &str, ends: &[&str]) -> String {
    let mut text = text.trim();
    while let Some(rest) = ends.iter().find_map(|end| {
        let at = text.len().checked_sub(end.len())?;
        let same = text.get(at..)?.eq_ignore_ascii_case(end);
        (same && (at == 0 || text[..at].ends_with(' '))).then(|| text[..at].trim_end())
    }) {
        text = rest;
    }
    text.to_string()
}

/// Returns the wish to add what is left of the text, or None when that is no
/// folder: nothing, or more than six words.
fn add(rest: &str) -> Option<Wish> {
    let (folder, name) = take_name(rest);
    let folder = bare(&folder);
    (!folder.is_empty() && folder.split(' ').count() <= 6).then_some(Wish::Add { folder, name })
}

// ============================================================================
// Internal Helpers: The File
// ============================================================================

/// One line of the file.
#[derive(Debug, Clone, PartialEq)]
struct Bookmark {
    /// Its address, like "file:///home/sam/Music".
    place: String,
    /// None when it has the name of the folder.
    name: Option<String>,
}

impl Bookmark {
    /// Reads one line, or returns None when it is no address.
    fn read(line: &str) -> Option<Self> {
        let line = line.trim_end();
        let (place, name) = match line.split_once(' ') {
            Some((place, name)) => (place, Some(name.trim().to_string())),
            None => (line, None),
        };
        place.contains(":/").then(|| Bookmark {
            place: place.to_string(),
            name: name.filter(|n| !n.is_empty()),
        })
    }

    /// Returns the line for the file.
    fn line(&self) -> String {
        match &self.name {
            Some(name) => format!("{} {name}", self.place),
            None => self.place.clone(),
        }
    }

    /// Returns the name that people see: its own, or else the name of the
    /// folder.
    fn called(&self) -> String {
        self.name.clone().unwrap_or_else(|| {
            let place = decoded(&self.place);
            let last = place.trim_end_matches('/').rsplit('/').next();
            last.unwrap_or_default().to_string()
        })
    }
}

/// Returns a path as an address, the way Files writes it: every byte that is
/// not a plain sign becomes % and two hexadecimal digits.
fn encoded(path: &Path) -> String {
    let mut place = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => place.push(byte as char),
            // What a path may have in it as it is.
            b'/' | b'-' | b'_' | b'.' | b'~' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*'
            | b'+' | b',' | b';' | b'=' | b':' | b'@' => place.push(byte as char),
            _ => place.push_str(&format!("%{byte:02X}")),
        }
    }
    place
}

/// Returns an address with those signs put back.
fn decoded(place: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = place.bytes();
    while let Some(byte) = rest.next() {
        // clone() looks at the next two bytes without using them up. nth(1)
        // then skips them.
        let hex = (byte == b'%').then(|| rest.clone().take(2).collect::<Vec<u8>>());
        let read = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(&h).ok()?, 16).ok());
        match read {
            Some(value) => {
                bytes.push(value);
                rest.nth(1);
            }
            None => bytes.push(byte),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Ubuntu puts nothing there itself, so the file may not be there yet.
const KEPT_IN: &str = ".config/gtk-3.0/bookmarks";

/// Returns the command that writes these lines there, for undo. The file is
/// kept, and only what is in it changes.
fn write_command(file: &Path, lines: &[String]) -> String {
    let file = quote(&file.to_string_lossy());
    match lines.is_empty() {
        true => format!("printf '' > {file}"),
        false => {
            let lines: Vec<String> = lines.iter().map(|l| quote(l)).collect();
            format!("printf '%s\\n' {} > {file}", lines.join(" "))
        }
    }
}

// Where VMware's tools connect what the computer around this one shares.
const SHARES: &str = "/mnt/hgfs";
/// The line in /etc/fstab that connects the shared folder at every start.
const AT_EVERY_START: &str = ".host:/ /mnt/hgfs fuse.vmhgfs-fuse defaults,allow_other,nofail 0 0";

/// "Connect my shared folder", and with `true` at every start.
///
/// Returns None when the message does not ask to connect it.
pub(super) fn connects_the_share(text: &str) -> Option<bool> {
    let low = text.trim().to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |some: &[&str]| words.iter().any(|w| some.contains(w));
    let connects = has(&["connect", "reconnect", "mount", "remount", "attach"]);
    let share = low.contains("shared folder") || has(&["share", "shares", "hgfs"]);
    let asks = ["is", "are", "why", "how", "what", "did", "does"].contains(words.first()?);
    let always = has(&[
        "always",
        "automatically",
        "every",
        "each",
        "startup",
        "boot",
    ]);
    let other = has(&["don't", "stop", "never", "not", "bookmark", "with"]);
    (connects && share && !asks && !other && words.len() <= 16).then_some(always)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the path of the file with the bookmarks.
    fn bookmarks_file(&self) -> PathBuf {
        self.parts.home.join(KEPT_IN)
    }

    /// Returns the lines of that file as they are. No file means no lines.
    fn bookmark_lines(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.bookmarks_file()).unwrap_or_default();
        text.lines().map(str::to_string).collect()
    }

    /// Carries out the wish and returns the answer. When no bookmark fits, the
    /// answer says which ones there are.
    pub(super) fn bookmarks(&mut self, session: &mut Session, wish: Wish) -> Option<Reply> {
        let lines = self.bookmark_lines();
        match wish {
            Wish::List => Some(self.list_bookmarks(&lines)),
            Wish::Add { folder, name } => self.add_bookmark(session, &lines, &folder, name),
            Wish::Remove(what) => {
                let Some(at) = self.which_bookmark(&lines, &what) else {
                    return Some(self.no_such_bookmark(&lines, &what));
                };
                let gone = Bookmark::read(&lines[at])?.called();
                let mut left = lines.clone();
                left.remove(at);
                Some(self.write_bookmarks(
                    &lines,
                    &left,
                    t!("bookmarks.is_out", name = gone),
                    &gone,
                ))
            }
            Wish::Rename { what, to } => {
                let Some(at) = self.which_bookmark(&lines, &what) else {
                    return Some(self.no_such_bookmark(&lines, &what));
                };
                let mut one = Bookmark::read(&lines[at])?;
                let was = one.called();
                one.name = Some(to.clone());
                let mut new = lines.clone();
                new[at] = one.line();
                let says = t!("bookmarks.is_called", was = was, name = to);
                Some(self.write_bookmarks(&lines, &new, says, &to))
            }
        }
    }

    /// Returns the answer with all bookmarks, and says which folder is not
    /// there now.
    fn list_bookmarks(&self, lines: &[String]) -> Reply {
        let all: Vec<String> = lines
            .iter()
            .filter_map(|l| Bookmark::read(l))
            .map(|b| {
                let place = decoded(b.place.trim_start_matches("file://"));
                let gone = place.starts_with('/') && !Path::new(&place).exists();
                let line = format!("- {}: {place}", b.called());
                match gone {
                    true => format!("{line} {}", t!("bookmarks.not_there_now")),
                    false => line,
                }
            })
            .collect();
        match all.is_empty() {
            true => Reply::say(t!("bookmarks.none_yet")),
            false => Reply::say(t!("bookmarks.these", list = all.join("\n"))),
        }
    }

    /// By its name, or by the folder that it opens.
    ///
    /// Returns its line number, or None. A name that fits exactly goes first,
    /// then the folder, and then a part of a name.
    fn which_bookmark(&self, lines: &[String], said: &str) -> Option<usize> {
        let low = said.to_lowercase();
        let low = low.trim_end_matches(" folder");
        let all: Vec<(usize, Bookmark)> = lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| Some((at, Bookmark::read(line)?)))
            .collect();
        let named = |test: &dyn Fn(&str) -> bool| {
            all.iter()
                .find(|(_, b)| test(&b.called().to_lowercase()))
                .map(|(at, _)| *at)
        };
        let whole = said.to_lowercase();
        named(&|name| name == low || name == whole)
            .or_else(|| {
                let place = encoded(&self.folder_meant(said)?);
                all.iter()
                    .find(|(_, b)| b.place.trim_end_matches('/') == place)
                    .map(|(at, _)| *at)
            })
            .or_else(|| named(&|name| name.contains(low)))
    }

    /// Says that there is no bookmark by that name, with buttons to remove up
    /// to four that there are.
    fn no_such_bookmark(&self, lines: &[String], said: &str) -> Reply {
        let names: Vec<String> = lines
            .iter()
            .filter_map(|l| Some(Bookmark::read(l)?.called()))
            .collect();
        let reply = Reply::sorry(match names.is_empty() {
            true => t!("bookmarks.none_yet").to_string(),
            false => t!("bookmarks.none_called", name = said),
        });
        names.iter().take(4).fold(reply, |reply, name| {
            reply.choice(name.clone(), format!("remove the {name} bookmark"))
        })
    }

    /// "That folder", "the shared folder", "my invoices".
    ///
    /// Returns the path of a folder in their words, or None when there is none.
    /// "That" is the folder that came up last.
    pub(super) fn folder_meant(&self, said: &str) -> Option<PathBuf> {
        let low = said.to_lowercase();
        if [
            "it",
            "that",
            "this",
            "that folder",
            "this folder",
            "this one",
            "that one",
            "here",
            "the folder",
            "folder",
        ]
        .contains(&low.as_str())
        {
            return self.at_hand.newest(|p| p.is_dir());
        }
        let found = self.media_place(said)?;
        // What a virtual machine shares lies one deeper, each under its name.
        if found.ends_with("hgfs") {
            let mut inside = std::fs::read_dir(&found)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir());
            return match (inside.next(), inside.next()) {
                (Some(one), None) => Some(one),
                _ => Some(found),
            };
        }
        Some(found)
    }

    /// Adds a bookmark, and returns the answer.
    ///
    /// `lines` are the ones that are there, `said` is the folder in their
    /// words, and `name` is the name to show. A shared folder that is not
    /// connected yet is offered to be connected first.
    fn add_bookmark(
        &mut self,
        session: &mut Session,
        lines: &[String],
        said: &str,
        name: Option<String>,
    ) -> Option<Reply> {
        let low = said.to_lowercase();
        let shared = low.contains("shared folder") || ["share", "my share"].contains(&low.as_str());
        let connected = (self.parts.drives)()
            .iter()
            .any(|p| p.ends_with("hgfs") || p.ends_with("gvfs"));
        if shared && !connected && self.has_a_share() {
            return Some(self.connect_first(session, said, name));
        }
        let Some(folder) = self.folder_meant(said) else {
            return Some(match shared {
                true => Reply::sorry(t!("bookmarks.no_share_here")),
                false => Reply::sorry(t!("bookmarks.no_folder_called", name = said)),
            });
        };
        let name = name.or_else(|| shared.then(|| t!("bookmarks.shared_folder").to_string()));
        let own = folder.file_name().map(|n| n.to_string_lossy().into_owned());
        let one = Bookmark {
            place: encoded(&folder),
            name: name.filter(|n| Some(n) != own.as_ref()),
        };
        let there = lines
            .iter()
            .filter_map(|l| Bookmark::read(l))
            .find(|b| b.place.trim_end_matches('/') == one.place);
        if let Some(there) = there {
            return Some(Reply::say(t!(
                "bookmarks.is_there_already",
                name = there.called()
            )));
        }
        self.at_hand.note(&folder);
        let called = one.called();
        let mut new = lines.to_vec();
        new.push(one.line());
        let says = t!("bookmarks.is_in", name = called);
        Some(self.write_bookmarks(lines, &new, says, &called))
    }

    /// Writes the new lines and puts the change on the undo list. `was` are the
    /// lines from before, and `says` is the answer when it worked.
    fn write_bookmarks(
        &mut self,
        was: &[String],
        new: &[String],
        says: String,
        name: &str,
    ) -> Reply {
        let file = self.bookmarks_file();
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let mut text = new.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        if let Err(e) = crate::core::keep::write(&file, text) {
            return Reply::sorry(t!("bookmarks.couldnt_write", e = e));
        }
        let undo = write_command(&file, was);
        self.remember_change(
            &says,
            t!("bookmarks.the_bookmark", name = name),
            Vec::new(),
            vec![undo],
        )
    }

    /// Whether the computer around this one shares a folder with it.
    pub(super) fn has_a_share(&self) -> bool {
        // vmhgfs-fuse connects the folder and vmware-hgfsclient lists what is
        // shared. Both come with VMware's tools.
        let shares = self.look_up("command -v vmhgfs-fuse >/dev/null && vmware-hgfsclient");
        shares.success() && !shares.stdout.trim().is_empty()
    }

    /// Returns the plan that connects the shared folder now, until the computer
    /// goes off.
    pub(super) fn connect_plan() -> Plan {
        Plan::new(
            t!("playing.connect_the_shared_folder"),
            vec![
                format!("sudo mkdir -p {SHARES}"),
                format!("sudo vmhgfs-fuse .host:/ {SHARES} -o allow_other"),
            ],
        )
    }

    /// Asks whether to connect the shared folder, and keeps the request for the
    /// bookmark until after the yes.
    fn connect_first(&mut self, session: &mut Session, said: &str, name: Option<String>) -> Reply {
        let plan = Self::connect_plan();
        let then = match name {
            Some(name) => format!("bookmark {said} as {name}"),
            None => format!("bookmark {said}"),
        };
        let reply = ask_permission(t!("bookmarks.connect_it_first"), &plan, &self.here(session))
            .details(plan.commands.join("\n"));
        session.pending = Some(Pending::First(plan, then));
        reply
    }

    /// What was asked for, now that it is connected, and once the offer to
    /// have it so at every start.
    pub(super) fn after_connecting(
        &mut self,
        session: &mut Session,
        plan: &Plan,
        said: &str,
        progress: OnProgress,
    ) -> Reply {
        let reply = self.answer(session, said, progress);
        let share = plan.commands.iter().any(|c| c.contains("vmhgfs-fuse"));
        if !share || !self.offers_once("connect at every start") {
            return reply;
        }
        reply.choice(
            t!("bookmarks.at_every_start"),
            "connect the shared folder at every start",
        )
    }

    /// "Connect the shared folder", now or at every start.
    ///
    /// It always asks before it runs anything. `always` adds a line to
    /// /etc/fstab, and undo takes that line out.
    pub(super) fn connect_the_share(&mut self, session: &mut Session, always: bool) -> Reply {
        let connected = (self.parts.drives)().iter().any(|p| p.ends_with("hgfs"));
        if always {
            let kept = std::fs::read_to_string("/etc/fstab").unwrap_or_default();
            if kept.lines().any(|l| l.contains("fuse.vmhgfs-fuse")) {
                return Reply::say(t!("bookmarks.connects_already"));
            }
            if !connected && !self.has_a_share() {
                return Reply::sorry(t!("bookmarks.no_share_here"));
            }
            // It goes in the list of what the computer connects, at the end,
            // and the copy beside it is as it was.
            let mut commands = vec![
                format!("sudo mkdir -p {SHARES}"),
                "sudo cp -a /etc/fstab /etc/fstab.before-talkos".to_string(),
                format!("echo {} | sudo tee -a /etc/fstab", quote(AT_EVERY_START)),
            ];
            if !connected {
                commands.push(format!("sudo mount {SHARES}"));
            }
            let mut plan = Plan::new(t!("bookmarks.connect_it_always"), commands);
            plan.undo = Some(Undo {
                done: t!("bookmarks.connects_at_every_start").into(),
                commands: vec!["sudo sed -i '/fuse[.]vmhgfs-fuse/d' /etc/fstab".into()],
            });
            let reply = ask_permission(
                t!("bookmarks.connect_it_always_question"),
                &plan,
                &self.here(session),
            )
            .details(plan.commands.join("\n"));
            session.pending = Some(Pending::Plan(plan));
            return reply;
        }
        if connected {
            return Reply::say(t!("bookmarks.is_connected_already"));
        }
        if !self.has_a_share() {
            return Reply::sorry(t!("bookmarks.no_share_here"));
        }
        let plan = Self::connect_plan();
        let reply = ask_permission(t!("bookmarks.connect_it"), &plan, &self.here(session))
            .details(plan.commands.join("\n"));
        session.pending = Some(Pending::First(plan, "open the shared folder".into()));
        reply
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares a list of examples with what is read. Each line has the
    /// sentence, the kind, the folder and the name, with tabs between. Returns
    /// how many there were and which ones were wrong.
    fn right_of(cases: &str) -> (usize, Vec<String>) {
        let cases: Vec<&str> = cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        let mut wrong = Vec::new();
        for case in &cases {
            let mut parts = case.split('\t');
            let mut next = || parts.next().unwrap_or("").trim().to_string();
            let (said, kind, what, name) = (next(), next(), next(), next());
            let got = match understand(&said) {
                Some(Wish::List) => ("LIST", String::new(), String::new()),
                Some(Wish::Add { folder, name }) => ("ADD", folder, name.unwrap_or_default()),
                Some(Wish::Remove(what)) => ("REMOVE", what, String::new()),
                Some(Wish::Rename { what, to }) => ("RENAME", what, to),
                None => ("NONE", String::new(), String::new()),
            };
            if got != (kind.as_str(), what, name) {
                wrong.push(format!("{said}: {got:?}"));
            }
        }
        (cases.len(), wrong)
    }

    /// Checks all known examples, and that at least three of four are right in
    /// a list that nobody worked towards.
    #[test]
    fn bookmarks_are_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/bookmarks.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!("../../../tests/people/bookmarks_unseen.tsv"));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }

    /// Checks that a path with spaces, accents and a # survives being written
    /// and read.
    #[test]
    fn a_line_is_written_as_files_writes_it() {
        let place = encoded(Path::new("/home/sam/Old letters/été #1"));
        assert_eq!(place, "file:///home/sam/Old%20letters/%C3%A9t%C3%A9%20%231");
        assert_eq!(decoded(&place), "file:///home/sam/Old letters/été #1");
        let one = Bookmark::read(&format!("{place} Letters of old")).unwrap();
        assert_eq!(one.called(), "Letters of old");
        assert_eq!(one.line(), format!("{place} Letters of old"));
        assert_eq!(Bookmark::read(&place).unwrap().called(), "été #1");
    }

    /// Checks when the shared folder is to be connected, and when at every
    /// start.
    #[test]
    fn a_share_is_connected_when_asked() {
        assert_eq!(connects_the_share("connect my shared folder"), Some(false));
        assert_eq!(
            connects_the_share("always connect the shared folder"),
            Some(true)
        );
        assert_eq!(
            connects_the_share("mount the share at every start please"),
            Some(true)
        );
        assert_eq!(connects_the_share("is my shared folder connected"), None);
        assert_eq!(connects_the_share("connect to the wifi"), None);
    }
}

// END OF FILE
