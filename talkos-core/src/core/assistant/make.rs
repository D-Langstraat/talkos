//! Making things from one sentence: a named blank document in a folder, or a
//! whole tree of folders.
//!
//! The request is read here into a small description. Code, not a model, turns
//! that into commands, so four hundred folders come out as right as one. What
//! could mean two things is asked, and big jobs are shown before they run.

use super::brain::{Carries, Question, Task};
use super::engine::{Assistant, Pending, Session};
use super::office;
use super::reply::{Progress, Reply};
use crate::core::ai_router::LlmChatMessage;
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::{Kind, Query};
use crate::core::paths;
use crate::t;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

/// "Notes with the answers to 'who is it?'" says more than a name does.
pub(super) fn is_no_name(name: &str) -> bool {
    const WORDS: usize = 8;
    const LETTERS: usize = 80;
    name.split_whitespace().count() > WORDS
        || name.chars().count() > LETTERS
        || name.contains(['?', '"', '\u{201c}', '\u{201d}', '\n', '*', '<', '>', '|'])
}

/// More than this is surely a misunderstanding.
const MOST_FOLDERS: usize = 5_000;

// ---------------------------------------------------------------------------
// What was asked
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    Document,
    Spreadsheet,
    Slides,
    Text,
    Markdown,
    /// Only a file, with the name and the ending they gave it.
    Named,
}

impl Paper {
    fn ending(self) -> &'static str {
        match self {
            Paper::Document => "docx",
            Paper::Spreadsheet => "xlsx",
            Paper::Slides => "odp",
            Paper::Text => "txt",
            Paper::Markdown => "md",
            Paper::Named => "",
        }
    }

    /// An empty file of this kind that the usual programs open.
    fn blank(self) -> &'static [u8] {
        match self {
            Paper::Document => include_bytes!("blank/document.docx"),
            Paper::Spreadsheet => include_bytes!("blank/spreadsheet.xlsx"),
            Paper::Slides => include_bytes!("blank/presentation.odp"),
            Paper::Text | Paper::Markdown | Paper::Named => b"",
        }
    }

    /// The same with something in it.
    fn with(self, text: &str) -> Vec<u8> {
        match self {
            Paper::Document => office::document(text),
            Paper::Spreadsheet => office::spreadsheet(text),
            Paper::Slides => self.blank().to_vec(),
            Paper::Text | Paper::Markdown | Paper::Named => {
                let end = if text.is_empty() || text.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                [text, end].concat().into_bytes()
            }
        }
    }

    fn in_words(self) -> &'static str {
        match self {
            Paper::Document => "document",
            Paper::Spreadsheet => "spreadsheet",
            Paper::Slides => "presentation",
            Paper::Text => "text file",
            Paper::Markdown => "markdown file",
            Paper::Named => "file",
        }
    }

    /// The kind that an ending stands for.
    fn of_ending(end: &str) -> Self {
        let all = [
            Paper::Document,
            Paper::Spreadsheet,
            Paper::Slides,
            Paper::Text,
            Paper::Markdown,
        ];
        let end = end.to_lowercase();
        let known = all.into_iter().find(|paper| paper.ending() == end);
        known.unwrap_or(Paper::Named)
    }
}

/// The ending in a name like "flush.md". "Version 2.1" has none.
fn ending_in(name: &str) -> Option<&str> {
    let (_, end) = name.rsplit_once('.')?;
    (super::moving::has_an_ending(name) && end.starts_with(char::is_alphabetic)).then_some(end)
}

/// "a blank document called rock and roll in my personal folder"
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewPaper {
    pub paper: Paper,
    pub name: Option<String>,
    pub place: Option<String>,
}

/// One layer of a folder tree. Every folder above gets all of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Layer {
    Years(i32, i32),
    /// Q1 to Q4.
    Quarters,
    /// The three months of a quarter, or all twelve.
    Months,
    Names(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    pub layers: Vec<Layer>,
    pub place: Option<String>,
    /// "The last 25 years" can count this year or not.
    pub maybe_last_year: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Making {
    Paper(NewPaper),
    Tree(Tree),
}

/// Read a request to make something. `None` when it is about anything else.
pub fn understand(text: &str, this_year: i32) -> Option<Making> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| ",.!?\"'".contains(c))
                .to_lowercase()
        })
        .collect();
    let said = Heard { words, low };
    let starts = said.low.first()?.as_str();
    // Questions, and work on what is there already, are for others.
    if [
        "how", "what", "where", "why", "when", "find", "delete", "show", "explain",
    ]
    .contains(&starts)
    {
        return None;
    }
    paper(&said)
        .or_else(|| only_a_file(&said))
        .map(Making::Paper)
        .or_else(|| tree(&said, this_year).map(Making::Tree))
}

struct Heard<'a> {
    words: Vec<&'a str>,
    low: Vec<String>,
}

impl Heard<'_> {
    fn has(&self, any: &[&str]) -> bool {
        self.low.iter().any(|w| any.contains(&w.as_str()))
    }

    fn after(&self, any: &[&str]) -> Option<usize> {
        self.low
            .iter()
            .position(|w| any.contains(&w.as_str()))
            .map(|at| at + 1)
    }

    fn text(&self, from: usize, to: usize) -> String {
        self.words[from..to.max(from)]
            .join(" ")
            .trim_matches(|c: char| ",.!?\"' ".contains(c))
            .to_string()
    }

    /// The folder at the end: "in my personal folder", "on the desktop".
    fn place(&self) -> Option<(usize, String)> {
        let at = self
            .low
            .iter()
            .rposition(|w| ["in", "into", "to", "on", "under", "inside"].contains(&w.as_str()))?;
        let mut from = at + 1;
        while from < self.low.len()
            && ["my", "the", "a", "folder"].contains(&self.low[from].as_str())
        {
            from += 1;
        }
        let mut to = self.low.len();
        while to > from
            && ["folder", "directory", "please", "thanks"].contains(&self.low[to - 1].as_str())
        {
            to -= 1;
        }
        let name = self.text(from, to);
        let vague = [
            "", "it", "them", "each", "there", "that", "this", "one", "order",
        ];
        // "starting in january for q1" says what, not where.
        let what = self.low[from..to].iter().any(|w| {
            let month = MONTHS.iter().any(|m| m[3..].eq_ignore_ascii_case(w));
            let quarter = w
                .strip_prefix('q')
                .is_some_and(|n| ["1", "2", "3", "4"].contains(&&n[..n.len().min(1)]));
            month || w == "for" || w == "each" || w.starts_with("quarter") || quarter
        });
        (!what && !vague.contains(&name.to_lowercase().as_str()) && to - from <= 4)
            .then_some((at, name))
    }
}

fn paper(said: &Heard) -> Option<NewPaper> {
    let makes = [
        "make", "create", "start", "new", "blank", "empty", "write", "save",
    ];
    if !said.has(&makes) || said.has(&["folders", "copy", "existing"]) {
        return None;
    }
    // "A markdown doc" is a markdown file, and "doc" only says document when
    // no other kind is said.
    let kinds: &[(&[&str], Paper)] = &[
        (&["md", "markdown"], Paper::Markdown),
        (&["spreadsheet", "excel", "sheet"], Paper::Spreadsheet),
        (
            &["presentation", "powerpoint", "slides", "slideshow"],
            Paper::Slides,
        ),
        (&["doc", "document", "word", "letter"], Paper::Document),
        (&["txt", "note"], Paper::Text),
    ];
    let named = said.after(&["called", "named", "titled"]);
    // Words in the name say nothing about the kind.
    let before_name = named.unwrap_or(said.low.len());
    let front = Heard {
        words: said.words[..before_name].to_vec(),
        low: said.low[..before_name].to_vec(),
    };
    let text_file = front.low.windows(2).any(|w| w == ["text", "file"]);
    let paper = kinds
        .iter()
        .find(|(words, _)| front.has(words))
        .map(|(_, paper)| *paper)
        .or(text_file.then_some(Paper::Text))?;
    // "The tool named Writer" is there already.
    if front.has(&["tool", "program", "app", "application"]) {
        return None;
    }
    let new = front.has(&["blank", "empty", "new"]) || (named.is_some() && front.has(&makes));
    if !new {
        return None;
    }
    let place = said.place();
    let name = named.map(|from| {
        // Up to "and save it in …", or up to the folder.
        let end = (from + 1..said.low.len())
            .find(|&i| {
                said.low[i - 1] == "and"
                    && ["save", "put", "store", "keep", "open"].contains(&said.low[i].as_str())
            })
            .map(|i| i - 1);
        let to = match (&place, end) {
            (Some((at, _)), end) if *at > from => end.unwrap_or(*at).min(*at),
            (_, Some(end)) => end,
            _ => said.low.len(),
        };
        super::names::only_the_name(&said.text(from, to))
    });
    Some(NewPaper {
        paper,
        name: name.filter(|n| !n.is_empty()),
        place: place
            .filter(|(at, _)| named.is_none_or(|from| *at > from) || named.is_none())
            .map(|(_, name)| name),
    })
}

/// "Make a file called run.sh on my desktop", "create ideas.md in documents".
/// With any word more it's about what is in it, or about a file that is there.
fn only_a_file(said: &Heard) -> Option<NewPaper> {
    const AROUND: &[&str] = &[
        "please", "can", "could", "would", "you", "i", "want", "need", "id", "i'd", "like", "to",
        "just", "me", "for", "a", "an", "the", "my", "one", "new", "blank", "empty", "plain",
        "hey", "paco", "make", "create", "add", "put", "start", "generate", "have",
    ];
    let here = said.low.iter().position(|w| w == "here");
    let mut words = said.words.clone();
    let mut low = said.low.clone();
    if let Some(at) = here {
        words.remove(at);
        low.remove(at);
    }
    let said = &Heard { words, low };
    let makes = [
        "make", "create", "add", "put", "start", "generate", "new", "need", "want",
    ];
    if !said.has(&makes) {
        return None;
    }
    // Where its name begins, and what stands before that.
    let named = (0..said.low.len()).find_map(|i| {
        let word = |n: usize| said.low.get(i + n).map_or("", String::as_str);
        match (word(0), word(1), word(2), word(3)) {
            ("called" | "named" | "titled", ..) => Some((i, i + 1)),
            ("and" | "to" | "then", "call" | "name", "it", _) => Some((i, i + 3)),
            ("with", "the" | "a", "name", _) => Some((i, i + 3)),
            _ => None,
        }
    });
    let place = said.place();
    let ends_the_name = |from: usize| match &place {
        Some((at, _)) if *at > from => *at,
        _ => said.low.len(),
    };
    let is_name = |word: &str| {
        let bare = word
            .trim_matches(|c: char| ",!?\"'".contains(c))
            .trim_end_matches('.');
        super::moving::has_an_ending(bare) && !bare.contains("//")
    };
    let (front_ends, name, all_used) = match named {
        Some((at, from)) => (at, said.text(from, ends_the_name(from)), true),
        None => {
            let at = said.words.iter().position(|w| is_name(w))?;
            let end = ends_the_name(at);
            (at, said.text(at, at + 1), at + 1 == end)
        }
    };
    // "Put it on the desktop called x": the place stood before the name.
    let front_ends = match &place {
        Some((at, _)) if *at < front_ends => *at,
        _ => front_ends,
    };
    let front = &said.low[..front_ends];
    let is_file = |w: &String| w == "file";
    let fits = |w: &String| is_file(w) || AROUND.contains(&w.as_str());
    let a_file = front.iter().any(is_file) || named.is_none();
    if !all_used || !a_file || !front.iter().all(fits) || name.is_empty() {
        return None;
    }
    let name = super::names::only_the_name(&name);
    let paper = match ending_in(&name).map(Paper::of_ending) {
        // Nobody said to write in it, so it's only made.
        None | Some(Paper::Text | Paper::Markdown) => Paper::Named,
        Some(paper) => paper,
    };
    Some(NewPaper {
        paper,
        name: Some(name),
        place: match here {
            Some(_) => Some(HERE.to_string()),
            None => place.map(|(_, name)| name),
        },
    })
}

/// The folder they are in.
const HERE: &str = "here";

fn tree(said: &Heard, this_year: i32) -> Option<Tree> {
    if !said.has(&[
        "folder",
        "folders",
        "subfolder",
        "subfolders",
        "directories",
    ]) {
        return None;
    }
    let mut layers = Vec::new();
    let mut maybe_last_year = false;
    let year = |w: &String| w.parse::<i32>().ok().filter(|y| (1900..2200).contains(y));
    let named_years: Vec<i32> = said.low.iter().filter_map(year).collect();
    let spans = ["to", "through", "until", "till", "-", "and"];
    let span = said.low.windows(3).find_map(|w| {
        let joined = spans.contains(&w[1].as_str());
        joined.then(|| Some((year(&w[0])?, year(&w[2])?)))?
    });
    let count = said.low.iter().enumerate().find_map(|(i, w)| {
        let about_years = said.low.get(i + 1).is_some_and(|n| n.starts_with("year"));
        about_years.then(|| number(w))?
    });
    if let Some((first, last)) = span.filter(|(a, b)| a <= b) {
        layers.push(Layer::Years(first, last));
    } else if let Some(count) = count.filter(|n| (1..=300).contains(n)) {
        let next = said.has(&["next", "coming"]);
        layers.push(if next {
            Layer::Years(this_year, this_year + count - 1)
        } else {
            maybe_last_year = true;
            Layer::Years(this_year - count + 1, this_year)
        });
    } else if named_years.len() == 1 && said.has(&["quarters", "months", "month", "quarter"]) {
        layers.push(Layer::Names(vec![named_years[0].to_string()]));
    }
    let quarters = said
        .low
        .iter()
        .any(|w| w.starts_with("q1") || w.starts_with("quarter"));
    if quarters {
        layers.push(Layer::Quarters);
    }
    if said.low.iter().any(|w| w.starts_with("month")) {
        layers.push(Layer::Months);
    }
    let useful = layers.len() > 1
        || matches!(layers.first(), Some(Layer::Years(a, b)) if a != b)
        || (layers.len() == 1 && said.has(&["each", "every", "all"]));
    if !useful {
        return None;
    }
    Some(Tree {
        layers,
        place: said.place().map(|(_, name)| name),
        maybe_last_year,
    })
}

fn number(word: &str) -> Option<i32> {
    const WORDS: &[(&str, i32)] = &[
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("fifteen", 15),
        ("twenty", 20),
        ("twenty-five", 25),
        ("thirty", 30),
        ("fifty", 50),
    ];
    word.parse()
        .ok()
        .or_else(|| WORDS.iter().find(|(w, _)| *w == word).map(|(_, n)| *n))
}

// ---------------------------------------------------------------------------
// Folder trees
// ---------------------------------------------------------------------------

const MONTHS: [&str; 12] = [
    "01 January",
    "02 February",
    "03 March",
    "04 April",
    "05 May",
    "06 June",
    "07 July",
    "08 August",
    "09 September",
    "10 October",
    "11 November",
    "12 December",
];

impl Tree {
    /// Every folder, each after the one it is in.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut all = Vec::new();
        let mut last = vec![PathBuf::new()];
        for layer in &self.layers {
            let mut next = Vec::new();
            for parent in &last {
                for name in layer.names(parent) {
                    next.push(parent.join(name));
                }
                if all.len() + next.len() > MOST_FOLDERS {
                    return Vec::new();
                }
            }
            all.extend(next.iter().cloned());
            last = next;
        }
        all.sort();
        all
    }

    fn in_words(&self) -> String {
        let parts: Vec<String> = self
            .layers
            .iter()
            .map(|layer| match layer {
                Layer::Years(first, last) => t!("make.to", first = first, last = last),
                Layer::Quarters => t!("make.q1_to_q4").to_string(),
                Layer::Months if self.layers.contains(&Layer::Quarters) => {
                    "its three months".to_string()
                }
                Layer::Months => "the twelve months".to_string(),
                Layer::Names(names) if names.len() > 4 => {
                    t!(
                        "make.and_more",
                        names = names[..3].join(", "),
                        count = names.len() - 3
                    )
                }
                Layer::Names(names) => names.join(", "),
            })
            .collect();
        parts.join(", each with ")
    }

    /// One branch from top to bottom, as a picture.
    fn sample(&self) -> String {
        let mut at = PathBuf::new();
        let mut lines = Vec::new();
        for (depth, layer) in self.layers.iter().enumerate() {
            let names = layer.names(&at);
            let pad = "    ".repeat(depth);
            let Some(first) = names.first() else { break };
            lines.push(format!("{pad}{first}"));
            if depth + 1 == self.layers.len() {
                lines.extend(names[1..].iter().take(2).map(|n| format!("{pad}{n}")));
            }
            at.push(first);
        }
        lines.push("…".to_string());
        lines.join("\n")
    }
}

impl Layer {
    fn names(&self, parent: &Path) -> Vec<String> {
        match self {
            Layer::Years(first, last) => (*first..=*last).map(|y| y.to_string()).collect(),
            Layer::Quarters => (1..=4).map(|q| format!("Q{q}")).collect(),
            Layer::Months => {
                let quarter = parent
                    .file_name()
                    .and_then(|n| n.to_str()?.strip_prefix('Q')?.parse::<usize>().ok())
                    .filter(|q| (1..=4).contains(q));
                let months = match quarter {
                    Some(q) => &MONTHS[(q - 1) * 3..q * 3],
                    None => &MONTHS[..],
                };
                months.iter().map(|m| m.to_string()).collect()
            }
            Layer::Names(names) => names.clone(),
        }
    }
}

/// `mkdir` for many folders, and the way back, which only ever removes
/// folders that are still empty.
fn mkdir_plan(summary: String, done: String, folders: &[PathBuf]) -> Plan {
    let command = |program: &str, part: &[&PathBuf]| {
        let names: Vec<String> = part.iter().map(|p| quote(&p.to_string_lossy())).collect();
        format!("{program} -- {}", names.join(" "))
    };
    let forward: Vec<&PathBuf> = folders.iter().collect();
    let back: Vec<&PathBuf> = folders.iter().rev().collect();
    let make = forward.chunks(200).map(|p| command("mkdir", p)).collect();
    let undo = back
        .chunks(200)
        .map(|p| format!("{} 2>/dev/null; true", command("rmdir", p)))
        .collect();
    Plan::new(summary, make).with_undo(done, undo)
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

/// Where something goes, or what has to be asked first.
enum Spot {
    Here(PathBuf),
    /// Not there yet. The path it would get.
    Missing(PathBuf),
    Several(Vec<PathBuf>),
}

impl Assistant {
    pub(super) fn make(&mut self, session: &mut Session, wish: Making) -> Reply {
        match wish {
            Making::Paper(wanted) => self.make_paper(session, wanted),
            Making::Tree(tree) => self.make_tree(session, tree),
        }
    }

    /// The one folder with that name, to put something in.
    pub(super) fn the_folder(&self, said: &str) -> Option<PathBuf> {
        match self.spot(said) {
            Spot::Here(folder) => Some(folder),
            _ => None,
        }
    }

    /// A folder by name. Only an exact name counts, because something is
    /// about to be put there.
    fn spot(&self, said: &str) -> Spot {
        if let Some(path) = self.known_folder(&said.to_lowercase()) {
            return Spot::Here(path);
        }
        let direct = self.parts.home.join(paths::expand_home(said));
        if direct.is_dir() {
            return Spot::Here(direct);
        }
        let query = Query {
            words: said.split_whitespace().map(str::to_string).collect(),
            kind: Some(Kind::Folder),
            ..Query::default()
        };
        let mut found: Vec<PathBuf> = self
            .files_in(&self.parts.home, &query, 50)
            .into_iter()
            .map(|hit| hit.path)
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(said))
            })
            .collect();
        match found.len() {
            0 => {
                let parent = self
                    .known_folder("documents")
                    .unwrap_or_else(|| self.parts.home.clone());
                Spot::Missing(parent.join(said))
            }
            1 => Spot::Here(found.remove(0)),
            _ => Spot::Several(found),
        }
    }

    pub(super) fn make_paper(&mut self, session: &mut Session, wanted: NewPaper) -> Reply {
        let said = wanted.paper;
        let mut wanted = wanted;
        let kind = said.in_words();
        let Some(name) = wanted.name.clone() else {
            session.pending = Some(Pending::Name(wanted));
            return Reply {
                asks: true,
                ..Reply::say(t!("make.what_should_i_call_the", kind = kind))
            };
        };
        if name.contains('/') || name.starts_with('.') {
            return Reply::sorry(t!("make.a_file_name_cant_have_a"));
        }
        // A sentence that was taken for a name.
        if is_no_name(&name) {
            return Reply::sorry(t!("make.no_name", name = name));
        }
        // The ending they gave it decides, whatever they called the file, and
        // it never gets a second one.
        let mut by_name = None;
        if let Some(end) = ending_in(&name).filter(|_| said != Paper::Named) {
            wanted.paper = Paper::of_ending(end);
            let other = wanted.paper != said && said != Paper::Text;
            by_name = other.then(|| t!("make.as_its_name_says", end = end, kind = kind));
        }
        let place = &wanted
            .place
            .clone()
            .unwrap_or_else(|| "documents".to_string());
        let spot = match place == HERE {
            true => Spot::Here(self.cwd(session)),
            false => self.spot(place),
        };
        let (folder, new_folder) = match spot {
            Spot::Here(folder) => (folder, false),
            Spot::Missing(folder) if folder.parent().is_some_and(Path::is_dir) => (folder, true),
            Spot::Missing(_) => {
                return Reply::missed(t!("make.i_cant_find_a_folder_called", place = place))
            }
            Spot::Several(folders) => {
                return which_folder(&folders, |folder| {
                    format!("make a new {kind} called {name} in {folder}")
                })
            }
        };
        if new_folder {
            session.pending = Some(Pending::PaperIn(wanted, folder.clone()));
            return Reply::ask(
                t!(
                    "make.theres_no_folder_called_yet_should",
                    place = place,
                    friendly = folder.parent().map(paths::friendly).unwrap_or_default()
                ),
                "yes",
            );
        }
        let mut reply = self.put_paper(&wanted, &name, &folder);
        if let Some(says) = by_name.filter(|_| reply.ok) {
            reply.text = format!("{} {says}", reply.text);
        }
        reply
    }

    pub(super) fn put_paper(&mut self, wanted: &NewPaper, name: &str, folder: &Path) -> Reply {
        if let Some(no) = self.shut_out(folder, false) {
            return no;
        }
        let mut undo = Vec::new();
        if !folder.exists() {
            if let Err(e) = std::fs::create_dir(folder) {
                return Reply::sorry(t!("make.i_couldnt_make_the_folder", e = e));
            }
            undo.push(format!(
                "rmdir -- {} 2>/dev/null; true",
                quote(&folder.to_string_lossy())
            ));
        }
        let inside = self.to_write_in.take();
        let plain = matches!(wanted.paper, Paper::Named | Paper::Markdown) || inside.is_some();
        let bytes = inside.map_or(wanted.paper.blank().to_vec(), |text| {
            wanted.paper.with(&text)
        });
        let (stem, ending) = match wanted.paper.ending() {
            "" => match name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
                Some((stem, end)) => (stem, format!(".{end}")),
                None => (name, String::new()),
            },
            end => {
                let end = format!(".{end}");
                let at = name.len().saturating_sub(end.len());
                let has = name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(&end);
                (if has { &name[..at] } else { name }, end)
            }
        };
        // Never on top of something that is there.
        let made = (1..100).find_map(|n| {
            let file = match n {
                1 => format!("{stem}{ending}"),
                n => format!("{stem} ({n}){ending}"),
            };
            let path = folder.join(file);
            let new = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path);
            match new {
                Ok(mut file) => {
                    Some(std::io::Write::write_all(&mut file, &bytes).map(|()| (path, n > 1)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e)),
            }
        });
        let (path, renamed) = match made {
            Some(Ok(made)) => made,
            Some(Err(e)) => return Reply::sorry(t!("make.i_couldnt_make_it", e = e)),
            None => return Reply::sorry(t!("make.there_are_a_hundred_of_those")),
        };
        let shown = paths::friendly(&path);
        undo.insert(
            0,
            format!("gio trash -- {}", quote(&path.to_string_lossy())),
        );
        // Made is one thing, open another. Say which of the two is true. Who
        // asks for a file by its name wants it there, and not on the screen.
        let opened = !plain && self.launch_target(&shown, &path.to_string_lossy()).ok;
        let mut says = if plain {
            t!("make.made_it", shown = shown)
        } else if opened {
            t!("make.made_and_its_opening_now", shown = shown)
        } else {
            t!(
                "make.made_theres_no_app_here_that",
                shown = shown,
                in_words = wanted.paper.in_words()
            )
        };
        if renamed {
            says += &t!("make.there_was_already_a_so_this", stem = stem);
        }
        let mut reply = self.remember_change(&says, format!("made {shown}"), Vec::new(), undo);
        if plain {
            reply = reply.choice(t!("engine.open_it"), format!("open {shown}"));
        } else if !opened && wanted.paper != Paper::Text {
            reply = reply.choice(t!("make.install_libreoffice"), "install libreoffice");
        }
        reply.step_aside = opened;
        reply
    }

    fn make_tree(&mut self, session: &mut Session, tree: Tree) -> Reply {
        let folders = tree.folders();
        if folders.is_empty() {
            return Reply::sorry(t!(
                "make.that_comes_to_more_than_folders",
                most = MOST_FOLDERS
            ));
        }
        let Some(place) = tree.place.clone() else {
            session.pending = Some(Pending::Tree(tree));
            return Reply {
                asks: true,
                ..Reply::say(t!(
                    "make.folders_sure_where_should_they_go",
                    folders = folders.len()
                ))
            }
            .choice(t!("make.documents"), "documents")
            .choice(t!("make.desktop"), "desktop");
        };
        let (root, new_root) = match self.spot(&place) {
            Spot::Here(root) => (root, false),
            Spot::Missing(root) => (root, true),
            Spot::Several(roots) => {
                session.pending = Some(Pending::Tree(Tree {
                    place: None,
                    ..tree
                }));
                return which_folder(&roots, str::to_string);
            }
        };
        let mut paths: Vec<PathBuf> = folders.iter().map(|f| root.join(f)).collect();
        paths.retain(|p| !p.exists());
        if paths.is_empty() {
            return Reply::say(t!(
                "make.theyre_all_in_already",
                root = paths::friendly(&root)
            ));
        }
        if new_root {
            paths.insert(0, root.clone());
        }
        let shown = paths::friendly(&root);
        let already = folders.len() + usize::from(new_root) - paths.len();
        let mut says = t!(
            "make.folders_in",
            paths = paths.len(),
            shown = shown,
            in_words = tree.in_words()
        );
        if already > 0 {
            says += &t!("make.are_there_already_and_stay_as", already = already);
        }
        let done = t!("make.made_folders_in", paths = paths.len(), shown = shown);
        let plan = mkdir_plan(says.clone(), done, &paths);
        let mut reply = Reply::ask(t!("make.make_them", says = says), "yes").details(tree.sample());
        if let (true, Some(Layer::Years(first, last))) = (tree.maybe_last_year, tree.layers.first())
        {
            // The other way to count. It goes straight to a new preview.
            let (first, last) = (first - 1, last - 1);
            let rest: Vec<&str> = tree
                .layers
                .iter()
                .skip(1)
                .map(|l| match l {
                    Layer::Quarters => "quarters",
                    _ => "months",
                })
                .collect();
            let inside = match rest.as_slice() {
                [] => String::new(),
                some => format!(" with {} in each", some.join(" and ")),
            };
            reply = reply.choice(
                t!("make.to", first = first, last = last),
                format!("make folders for {first} to {last}{inside} in {shown}"),
            );
        }
        session.pending = Some(Pending::Plan(plan));
        reply
    }

    /// Folders someone describes in their own words: the model reads out the
    /// names, layer by layer, and the rest works as above.
    pub(super) fn read_tree(
        &mut self,
        text: &str,
        progress: &mut dyn FnMut(Progress),
    ) -> Option<Tree> {
        progress(Progress::Doing(t!("make.working_out_the_folders").into()));
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new(
                    "system",
                    "Someone wants a set of folders. Read out the folder names, layer by layer. \
                     Each folder of one layer gets all folders of the next. Use only names that \
                     follow from what they say. \"place\" is the folder it should all go in, or \
                     empty if they don't say.\n\
                     Example: \"folders for Ann and Bob, each with letters and photos, in work\" is \
                     {\"layers\":[[\"Ann\",\"Bob\"],[\"Letters\",\"Photos\"]],\"place\":\"work\"}",
                ),
                LlmChatMessage::new("user", text),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": {
                    "layers": {
                        "type": "array",
                        "items": { "type": "array", "items": { "type": "string" } }
                    },
                    "place": { "type": "string" }
                },
                "required": ["layers", "place"]
            })),
            max_tokens: Some(400),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        tree_from(&super::brain::json_in(&answer.text), text)
    }
}

/// Only names that make sense as folders, and only a place that was said.
fn tree_from(answer: &serde_json::Value, text: &str) -> Option<Tree> {
    let mut layers = Vec::new();
    for layer in answer["layers"].as_array()? {
        let names: Vec<String> = layer
            .as_array()?
            .iter()
            .filter_map(|n| n.as_str())
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        let bad = |n: &String| n.contains('/') || n.starts_with('.') || n.len() > 100;
        if names.iter().any(bad) {
            return None;
        }
        if !names.is_empty() {
            layers.push(Layer::Names(names));
        }
    }
    let place = answer["place"].as_str().unwrap_or_default().trim();
    let said = !place.is_empty() && text.to_lowercase().contains(&place.to_lowercase());
    (!layers.is_empty()).then(|| Tree {
        layers,
        place: said.then(|| place.to_string()),
        maybe_last_year: false,
    })
}

/// Whether a sentence describes several folders, for the model to read.
pub(super) fn describes_folders(text: &str) -> bool {
    let low = text.to_lowercase();
    let has = |any: &[&str]| {
        low.split(|c: char| !c.is_alphanumeric())
            .any(|w| any.contains(&w))
    };
    has(&["folders", "subfolders", "subfolder"])
        && has(&["make", "create", "need", "want", "set", "add", "build"])
        && !has(&["delete", "remove", "rename", "find", "move", "why", "how"])
}

fn which_folder(folders: &[PathBuf], say: impl Fn(&str) -> String) -> Reply {
    folders
        .iter()
        .take(6)
        .fold(Reply::say(t!("make.which_one")), |reply, folder| {
            let shown = paths::friendly(folder);
            reply.choice(shown.clone(), say(&shown))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<Making> {
        understand(text, 2026)
    }

    fn doc(paper: Paper, name: Option<&str>, place: Option<&str>) -> Option<Making> {
        Some(Making::Paper(NewPaper {
            paper,
            name: name.map(str::to_string),
            place: place.map(str::to_string),
        }))
    }

    #[test]
    fn a_blank_document_in_one_sentence() {
        assert_eq!(
            read(
                "open word save a blank doc called rock and roll and save it in my personal folder"
            ),
            doc(Paper::Document, Some("rock and roll"), Some("personal"))
        );
        assert_eq!(
            read("make a new spreadsheet called Budget 2027 in documents"),
            doc(Paper::Spreadsheet, Some("Budget 2027"), Some("documents"))
        );
        assert_eq!(
            read("create a text file named todo on my desktop"),
            doc(Paper::Text, Some("todo"), Some("desktop"))
        );
        assert_eq!(read("new document"), doc(Paper::Document, None, None));
        assert_eq!(
            read("make a markdown doc called recipes on the desktop"),
            doc(Paper::Markdown, Some("recipes"), Some("desktop"))
        );
        assert_eq!(ending_in("recipes.md"), Some("md"));
        assert_eq!(ending_in("budget 2.1"), None);
    }

    /// Written before anything read them. Says how many are right, and which
    /// aren't isn't looked at.
    #[test]
    fn files_that_nobody_looked_at() {
        let (mut all, mut right, mut wrong) = (0, 0, 0);
        for line in include_str!("../../../tests/files_unseen.tsv").lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [said, name, place] = parts[..] else {
                continue;
            };
            let made = match read(said) {
                Some(Making::Paper(new)) => Some(new),
                _ => None,
            };
            all += 1;
            if name == "!" {
                right += i32::from(made.is_none());
                wrong += i32::from(made.is_some());
                continue;
            }
            right += i32::from(made.is_some_and(|new| {
                let ending = match new.paper.ending() {
                    "txt" => ".txt",
                    _ => "",
                };
                let there = new.place.as_deref().unwrap_or("-");
                new.name.map(|n| format!("{n}{ending}")).as_deref() == Some(name) && there == place
            }));
        }
        println!("files: {right} of {all}, {wrong} made that nobody asked for");
        assert_eq!(wrong, 0);
    }

    #[test]
    fn other_requests_are_left_alone() {
        for text in [
            "open the word document about taxes",
            "find my documents from last week",
            "make a new folder called Taxes 2026 in documents",
            "delete the folder with months",
            "how do i make a new document",
            "write a poem",
            "open my documents folder",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn twenty_five_years_of_folders() {
        let text =
            "i need 25 folders for last 25 years and each one should have a q1-q4 subfolder \
                    and each one of those should have the months in them like for that quarter \
                    starting in january for q1";
        let Some(Making::Tree(tree)) = read(text) else {
            panic!("not read");
        };
        assert_eq!(tree.place, None);
        assert!(tree.maybe_last_year);
        let folders = tree.folders();
        assert_eq!(folders.len(), 425);
        assert!(folders.contains(&"2002/Q1/01 January".into()));
        assert!(folders.contains(&"2026/Q4/12 December".into()));
        assert!(!folders.contains(&"2026/Q1/04 April".into()));
        // Each one after the one it is in.
        assert_eq!(folders[0], PathBuf::from("2002"));
        assert_eq!(folders[1], PathBuf::from("2002/Q1"));
    }

    #[test]
    fn other_trees() {
        let Some(Making::Tree(tree)) =
            read("make folders for 2001 to 2025 with quarters and months in each in ~/Documents")
        else {
            panic!("not read");
        };
        assert_eq!(tree.layers[0], Layer::Years(2001, 2025));
        assert_eq!(tree.place.as_deref(), Some("~/Documents"));
        assert_eq!(tree.folders().len(), 425);
        assert!(!tree.maybe_last_year);
        let Some(Making::Tree(tree)) = read("create a folder for every month in taxes") else {
            panic!("not read");
        };
        assert_eq!(tree.folders().len(), 12);
        assert_eq!(tree.place.as_deref(), Some("taxes"));
    }

    #[test]
    fn a_model_only_gets_to_name_folders() {
        let answer = json!({"layers": [["Ann", "Bob"], ["Letters"]], "place": "work"});
        let tree = tree_from(&answer, "ann and bob, in Work").unwrap();
        assert_eq!(tree.folders().len(), 4);
        assert_eq!(tree.place.as_deref(), Some("work"));
        assert_eq!(tree_from(&answer, "ann and bob").unwrap().place, None);
        let escape = json!({"layers": [["../../etc"]], "place": ""});
        assert_eq!(tree_from(&escape, ""), None);
    }
}
